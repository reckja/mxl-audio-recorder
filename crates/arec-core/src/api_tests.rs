//! HTTP and WebSocket tests against a real listener on port 0, with the engine on fake
//! flows (`engine::testing`) and the real input registry and NMOS node.

use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use uuid::Uuid;

use crate::config::Settings;
use crate::control::{MxlState, Recorder};
use crate::engine::testing::{FakeFactory, FakeFlow};
use crate::engine::{Engine, EngineConfig, MonotonicClock};
use crate::http::{self, AppState};
use crate::inputs::ActivationRequest;

const TOKEN: &str = "test-token-0123456789-abcdef";
const EPOCH: u64 = 1_000_000_000_000_000_000;
type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

struct Rig {
    rec: Arc<Recorder>,
    app: Arc<AppState>,
    base: String,
    http: reqwest::Client,
    clock: Arc<MonotonicClock>,
    factory: Arc<FakeFactory>,
    domain: Uuid,
    dir: tempfile::TempDir,
}

fn settings(dir: &std::path::Path) -> Settings {
    settings_with_token(dir, None)
}

fn settings_with_token(dir: &std::path::Path, token: Option<&str>) -> Settings {
    settings_full(dir, token, &[])
}

/// The settings of the tests plus `extra` environment values.
fn settings_with(dir: &std::path::Path, extra: &[(&str, &str)]) -> Settings {
    settings_full(dir, None, extra)
}

fn settings_full(dir: &std::path::Path, token: Option<&str>, extra: &[(&str, &str)]) -> Settings {
    let m: HashMap<String, String> = [
        ("STATE_DIR", dir.join("state")),
        ("LIBRARY_DIR", dir.join("library")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.display().to_string()))
    .chain([
        ("NMOS_HOST_ADDRESS".to_string(), "192.0.2.10".to_string()),
        ("NMOS_SEED".to_string(), "api-test".to_string()),
    ])
    .chain(token.map(|t| ("API_TOKEN".to_string(), t.to_string())))
    .chain(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())))
    .collect();
    Settings::from_sources(move |k| m.get(k).cloned(), None).unwrap()
}

fn loaded() -> MxlState {
    MxlState {
        required: true,
        loaded: true,
        error: None,
    }
}

impl Rig {
    async fn new() -> Rig {
        Self::with(tempfile::tempdir().unwrap(), loaded()).await
    }

    /// With extra settings (the monitoring URLs).
    async fn with_env(extra: &[(&str, &str)]) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let cfg = settings_with(dir.path(), extra);
        Self::with_cfg(dir, cfg, loaded()).await
    }

    /// A rig whose API demands `TOKEN`.
    async fn secured() -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let cfg = settings_with_token(dir.path(), Some(TOKEN));
        Self::with_cfg(dir, cfg, loaded()).await
    }

    async fn with(dir: tempfile::TempDir, mxl: MxlState) -> Rig {
        let cfg = settings(dir.path());
        Self::with_cfg(dir, cfg, mxl).await
    }

    async fn with_cfg(dir: tempfile::TempDir, cfg: Settings, mxl: MxlState) -> Rig {
        let clock = Arc::new(MonotonicClock::new(EPOCH));
        let factory = Arc::new(FakeFactory::default());
        let mut ecfg = EngineConfig::from_settings(&cfg);
        ecfg.flush_interval = Duration::from_millis(100);
        let engine = Arc::new(Engine::new(ecfg, factory.clone(), clock.clone()));
        Self::around(dir, cfg, engine, mxl, clock, factory).await
    }

    async fn around(
        dir: tempfile::TempDir,
        cfg: Settings,
        engine: Arc<Engine>,
        mxl: MxlState,
        clock: Arc<MonotonicClock>,
        factory: Arc<FakeFactory>,
    ) -> Rig {
        let app = AppState::new();
        let rec = Recorder::build(&cfg, engine, mxl, app.clone()).unwrap();
        rec.start_background();
        rec.spawn_readiness();
        let router =
            http::router(app.clone()).merge(super::router(rec.clone(), cfg.api_token.clone()));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        Rig {
            rec,
            app,
            base,
            http: reqwest::Client::new(),
            clock,
            factory,
            domain: Uuid::new_v4(),
            dir,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.base)
    }

    async fn get(&self, path: &str) -> (u16, Value) {
        let r = self.http.get(self.url(path)).send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }

    async fn send(&self, m: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut req = self.http.request(m, self.url(path));
        if let Some(b) = body {
            req = req.json(&b);
        }
        let r = req.send().await.unwrap();
        (r.status().as_u16(), r.json().await.unwrap_or(Value::Null))
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.send(reqwest::Method::POST, path, Some(body)).await
    }

    async fn patch(&self, path: &str, body: Value) -> (u16, Value) {
        self.send(reqwest::Method::PATCH, path, Some(body)).await
    }

    async fn delete(&self, path: &str) -> (u16, Value) {
        self.send(reqwest::Method::DELETE, path, None).await
    }

    async fn new_input(&self) -> String {
        let (st, v) = self.post("/api/v1/inputs", json!({})).await;
        assert_eq!(st, 201, "{v}");
        v["id"].as_str().unwrap().to_string()
    }

    /// A flow with `channels` channels, connected to `slot` through the registry.
    async fn connect(&self, slot: &str, channels: usize) -> Uuid {
        let flow = Uuid::new_v4();
        self.factory.add(
            self.domain,
            flow,
            FakeFlow::new(self.clock.clone(), channels),
        );
        self.rec
            .inputs()
            .activate(ActivationRequest {
                slot_key: slot.into(),
                master_enable: true,
                domain_id: Some(self.domain),
                flow_id: Some(flow),
                sender_id: None,
                restore: false,
            })
            .await
            .unwrap();
        flow
    }

    async fn ws(&self) -> Ws {
        let (ws, _) = tokio_tungstenite::connect_async(format!("ws://{}/api/v1/ws", self.base))
            .await
            .unwrap();
        ws
    }

    fn library(&self) -> PathBuf {
        self.dir.path().join("library")
    }
}

async fn until<F, Fut>(what: &str, mut f: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if f().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    panic!("timed out waiting for: {what}");
}

async fn input_state(r: &Rig, id: &str) -> Value {
    r.get(&format!("/api/v1/inputs/{id}")).await.1
}

/// The next message satisfying `pred`, within 10 s.
async fn next(ws: &mut Ws, pred: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let m = tokio::time::timeout(left, ws.next())
            .await
            .expect("timed out waiting for a message")
            .expect("stream ended")
            .expect("ws error");
        if let WsMessage::Text(t) = m {
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if pred(&v) {
                return v;
            }
        }
    }
}

// ---- REST -----------------------------------------------------------------------------

#[tokio::test]
async fn version_health_and_unknown_paths_are_json() {
    let r = Rig::new().await;
    let (st, v) = r.get("/api/v1/version").await;
    assert_eq!(st, 200);
    assert_eq!(v["version"], crate::VERSION);
    assert_eq!(v["apiVersion"], 1);
    let (st, v) = r.get("/api/v1/nothing").await;
    assert_eq!(st, 404);
    assert_eq!(v["error"]["code"], "not_found");
    until("ready", || async {
        r.get("/api/v1/health").await.1["ready"] == true
    })
    .await;
    let (_, h) = r.get("/api/v1/health").await;
    assert_eq!(h["libmxl"]["loaded"], true);
    assert_eq!(h["stateDir"]["writable"], true);
    assert_eq!(h["libraryDir"]["writable"], true);
    assert_eq!(h["nmos"]["required"], false);
    assert_eq!(h["reasons"], json!([]));
}

#[tokio::test]
async fn inputs_are_created_listed_and_deleted() {
    let r = Rig::new().await;
    assert_eq!(r.get("/api/v1/inputs").await.1, json!({"inputs": []}));
    let (st, a) = r.post("/api/v1/inputs", json!({})).await;
    assert_eq!(st, 201);
    assert_eq!(a["id"], "in-1");
    assert_eq!(a["number"], 1);
    assert_eq!(a["label"], "aRec Eingang 1");
    assert!(a["nmosId"].as_str().unwrap().parse::<Uuid>().is_ok());
    assert_eq!(a["name"], Value::Null);
    assert_eq!(a["nameUser"], false);
    assert_eq!(a["format"], Value::Null);
    assert_eq!(a["channels"], 0);
    assert_eq!(a["armed"], false);
    assert_eq!(a["connection"], json!({"state": "disconnected"}));
    assert_eq!(a["level"], Value::Null);
    assert_eq!(a["live"], Value::Null);
    // No body at all works too (the route needs none).
    let (st, _) = r.send(reqwest::Method::POST, "/api/v1/inputs", None).await;
    assert_eq!(st, 201);
    let (_, l) = r.get("/api/v1/inputs").await;
    assert_eq!(l["inputs"].as_array().unwrap().len(), 2);
    assert_eq!(r.get("/api/v1/inputs/in-1").await.1["id"], "in-1");

    assert_eq!(r.delete("/api/v1/inputs/in-1").await.0, 204);
    assert_eq!(r.get("/api/v1/inputs/in-1").await.0, 404);
    let (st, e) = r.delete("/api/v1/inputs/in-1").await;
    assert_eq!((st, e["error"]["code"].as_str()), (404, Some("not_found")));
    // The key is not reused.
    assert_eq!(r.new_input().await, "in-3");
    // The receivers of the node follow.
    let receivers = r
        .rec
        .node()
        .node()
        .resources()
        .iter()
        .filter(|d| d["label"].as_str().is_some_and(|l| l.contains("Eingang")))
        .count();
    assert_eq!(receivers, 2);
}

#[tokio::test]
async fn rename_sets_the_user_flag_and_null_releases_it() {
    let r = Rig::new().await;
    let id = r.new_input().await;
    let (st, v) = r
        .patch(&format!("/api/v1/inputs/{id}"), json!({"name": "  Kick "}))
        .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(
        (v["name"].as_str(), v["nameUser"].as_bool()),
        (Some("Kick"), Some(true))
    );
    // A connection does not overwrite a user name.
    r.connect(&id, 2).await;
    assert_eq!(input_state(&r, &id).await["name"], "Kick");
    let (_, v) = r
        .patch(&format!("/api/v1/inputs/{id}"), json!({"name": null}))
        .await;
    assert_eq!(v["nameUser"], false);

    for bad in [
        json!({"name": ""}),
        json!({"name": "   "}),
        json!({"name": "x".repeat(129)}),
        json!({"name": "a\u{7}b"}),
        json!({"name": 5}),
        json!({"armed": "yes"}),
        json!({"colour": "red"}),
    ] {
        let (st, e) = r.patch(&format!("/api/v1/inputs/{id}"), bad.clone()).await;
        assert_eq!(st, 400, "{bad}");
        assert_eq!(e["error"]["code"], "invalid_request");
    }
    let raw = r
        .http
        .patch(r.url(&format!("/api/v1/inputs/{id}")))
        .body("{")
        .send()
        .await
        .unwrap();
    assert_eq!(raw.status(), 400);
    assert_eq!(
        r.patch("/api/v1/inputs/in-9", json!({"name": "x"})).await.0,
        404
    );
}

#[tokio::test]
async fn a_connection_gives_format_channels_name_and_levels() {
    let r = Rig::new().await;
    let id = r.new_input().await;
    let flow = r.connect(&id, 2).await;
    let v = input_state(&r, &id).await;
    assert_eq!(
        (v["format"].as_str(), v["channels"].as_u64()),
        (Some("stereo"), Some(2))
    );
    assert_eq!(v["name"], "Fake");
    assert_eq!(v["nameUser"], false);
    assert_eq!(v["connection"]["flowId"], flow.to_string());
    assert_eq!(v["connection"]["domainId"], r.domain.to_string());
    until("signal and a level", || async {
        let v = input_state(&r, &id).await;
        v["connection"]["state"] == "connected"
            && v["level"]["peakDb"].as_f64().is_some_and(|p| p > -20.0)
            && v["live"]["gapEvents"] == 0
    })
    .await;
    let (_, s) = r.get("/api/v1/state").await;
    assert_eq!(s["status"]["connectedChannels"], 2);
    assert_eq!(s["engine"]["available"], true);
    assert_eq!(s["mode"], "edit");
    assert_eq!(s["recording"], Value::Null);
    // Other widths give the formats of the table.
    let id2 = r.new_input().await;
    r.connect(&id2, 5).await;
    assert_eq!(input_state(&r, &id2).await["format"], "n5");
}

#[tokio::test]
async fn the_connection_is_locked_when_armed_recording_or_in_show_mode() {
    let r = Rig::new().await;
    let id = r.new_input().await;
    r.connect(&id, 1).await;
    let req = |flow: Uuid| ActivationRequest {
        slot_key: id.clone(),
        master_enable: true,
        domain_id: Some(r.domain),
        flow_id: Some(flow),
        sender_id: None,
        restore: false,
    };
    let other = Uuid::new_v4();
    r.factory
        .add(r.domain, other, FakeFlow::new(r.clock.clone(), 1));

    // Show mode.
    assert_eq!(
        r.send(
            reqwest::Method::PUT,
            "/api/v1/mode",
            Some(json!({"mode": "show"}))
        )
        .await
        .0,
        200
    );
    let e = r.rec.inputs().activate(req(other)).await.unwrap_err();
    assert_eq!(e.to_string(), "the connection is locked in show mode");
    let (st, v) = r.delete(&format!("/api/v1/inputs/{id}")).await;
    assert_eq!((st, v["error"]["code"].as_str()), (409, Some("show_mode")));
    r.send(
        reqwest::Method::PUT,
        "/api/v1/mode",
        Some(json!({"mode": "edit"})),
    )
    .await;

    // Armed.
    assert_eq!(
        r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": true}))
            .await
            .0,
        200
    );
    let e = r.rec.inputs().activate(req(other)).await.unwrap_err();
    assert_eq!(
        e.to_string(),
        "the connection is locked while the track is armed"
    );
    let (st, v) = r.delete(&format!("/api/v1/inputs/{id}")).await;
    assert_eq!((st, v["error"]["code"].as_str()), (409, Some("armed")));

    // Recording.
    assert_eq!(r.post("/api/v1/transport/record", json!({})).await.0, 201);
    let e = r.rec.inputs().activate(req(other)).await.unwrap_err();
    assert_eq!(
        e.to_string(),
        "the connection is locked while the track is recording"
    );
    let (st, v) = r.delete(&format!("/api/v1/inputs/{id}")).await;
    assert_eq!((st, v["error"]["code"].as_str()), (409, Some("recording")));
    assert_eq!(r.post("/api/v1/transport/stop", json!({})).await.0, 200);

    // Disarmed: free again, and the restore at start-up never asks.
    r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": false}))
        .await;
    r.rec.inputs().activate(req(other)).await.unwrap();
    assert_eq!(r.delete(&format!("/api/v1/inputs/{id}")).await.0, 204);
}

#[tokio::test]
async fn arm_all_reports_the_unconnected_and_never_blocks() {
    let r = Rig::new().await;
    let (a, b) = (r.new_input().await, r.new_input().await);
    r.connect(&a, 1).await;
    let (st, v) = r.post("/api/v1/inputs/arm", json!({"armed": true})).await;
    assert_eq!((st, &v), (200, &json!({"changed": 2, "unconnected": 1})));
    let vb = input_state(&r, &b).await;
    assert_eq!(
        (vb["armed"].as_bool(), vb["armedUnconnected"].as_bool()),
        (Some(true), Some(true))
    );
    assert_eq!(input_state(&r, &a).await["armedUnconnected"], false);
    let (_, s) = r.get("/api/v1/state").await;
    assert_eq!(s["status"]["armedUnconnected"], 1);
    // Recording starts with the connected one only.
    assert_eq!(r.post("/api/v1/transport/record", json!({})).await.0, 201);
    let (st, v) = r.post("/api/v1/inputs/arm", json!({"armed": false})).await;
    assert_eq!((st, v["error"]["code"].as_str()), (409, Some("recording")));
    r.post("/api/v1/transport/stop", json!({})).await;
    let (_, v) = r.post("/api/v1/inputs/arm", json!({"armed": false})).await;
    assert_eq!(v, json!({"changed": 2, "unconnected": 0}));
    assert_eq!(
        r.post("/api/v1/inputs/arm", json!({"armed": 1})).await.0,
        400
    );
    assert_eq!(r.post("/api/v1/inputs/arm", json!({})).await.0, 400);
}

#[tokio::test]
async fn transport_records_a_take_with_files_and_the_library_lists_it() {
    let r = Rig::new().await;
    let id = r.new_input().await;
    // Nothing armed: no take.
    let (st, e) = r.post("/api/v1/transport/record", json!({})).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (409, Some("nothing_armed"))
    );
    let (st, e) = r.post("/api/v1/transport/stop", json!({})).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (409, Some("not_recording"))
    );
    // Armed but not connected: still no take (and arming itself was not blocked).
    let lonely = r.new_input().await;
    r.patch(&format!("/api/v1/inputs/{lonely}"), json!({"armed": true}))
        .await;
    assert_eq!(r.post("/api/v1/transport/record", json!({})).await.0, 409);
    r.delete(&format!("/api/v1/inputs/{lonely}")).await; // armed: locked
    r.patch(&format!("/api/v1/inputs/{lonely}"), json!({"armed": false}))
        .await;
    assert_eq!(r.delete(&format!("/api/v1/inputs/{lonely}")).await.0, 204);
    // A connection is locked while armed (3.6), so connect first, then arm.
    r.connect(&id, 2).await;
    r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": true}))
        .await;
    tokio::time::sleep(Duration::from_millis(250)).await;

    let (st, e) = r
        .post("/api/v1/transport/record", json!({"id": "../x"}))
        .await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (400, Some("invalid_request"))
    );
    let (st, v) = r
        .post(
            "/api/v1/transport/record",
            json!({"id": "take-1", "name": "Soundcheck"}),
        )
        .await;
    assert_eq!(st, 201, "{v}");
    assert_eq!(v["recording"]["takeId"], "take-1");
    assert_eq!(v["recording"]["name"], "Soundcheck");
    assert!(v["recording"]["startIndex"].as_u64().unwrap() > 0);
    assert_eq!(
        r.get("/api/v1/transport").await.1["recording"]["takeId"],
        "take-1"
    );
    assert_eq!(
        r.get("/api/v1/state").await.1["recording"]["name"],
        "Soundcheck"
    );
    let (st, e) = r.post("/api/v1/transport/record", json!({})).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (409, Some("already_recording"))
    );
    // The running take cannot be deleted.
    let (st, e) = r.delete("/api/v1/takes/take-1").await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (409, Some("take_running"))
    );
    tokio::time::sleep(Duration::from_millis(600)).await;

    let (st, v) = r.post("/api/v1/transport/stop", json!({})).await;
    assert_eq!(st, 200, "{v}");
    let take = &v["take"];
    assert_eq!(
        (take["id"].as_str(), take["name"].as_str()),
        (Some("take-1"), Some("Soundcheck"))
    );
    assert_eq!(take["complete"], true);
    assert_eq!(take["sampleRate"], 48000);
    assert_eq!(take["files"].as_array().unwrap().len(), 2);
    assert!(take["durationFrames"].as_u64().unwrap() > 10_000);
    assert!(r.library().join("take-1").join("in-1_01.wav").exists());
    assert_eq!(r.get("/api/v1/transport").await.1["recording"], Value::Null);

    // A take without name and id gets a generated one.
    let (_, v) = r.post("/api/v1/transport/record", json!({})).await;
    let gen = v["recording"]["takeId"].as_str().unwrap().to_string();
    assert_eq!(gen.len(), 32);
    assert_eq!(v["recording"]["name"], format!("Take {}", &gen[..8]));
    tokio::time::sleep(Duration::from_millis(300)).await;
    r.post("/api/v1/transport/stop", json!({})).await;

    let (_, l) = r.get("/api/v1/takes").await;
    let ids: Vec<&str> = l["takes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&"take-1") && ids.contains(&gen.as_str()));
    assert_eq!(r.get("/api/v1/takes/take-1").await.1["name"], "Soundcheck");
    assert_eq!(r.get("/api/v1/takes/nope").await.0, 404);
    assert_eq!(r.get("/api/v1/takes/..%2F..").await.0, 404);

    assert_eq!(r.delete("/api/v1/takes/take-1").await.0, 204);
    assert!(!r.library().join("take-1").exists());
    assert_eq!(r.delete("/api/v1/takes/take-1").await.0, 404);
    assert_eq!(
        r.get("/api/v1/takes").await.1["takes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // The counter of the metrics saw both.
    let m = r
        .http
        .get(r.url("/metrics"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(m.contains("mxl_recorder_takes_total 2"), "{m}");
}

#[tokio::test]
async fn the_engine_without_libmxl_says_why() {
    let r = Rig::with(
        tempfile::tempdir().unwrap(),
        MxlState {
            required: true,
            loaded: false,
            error: Some("cannot load libmxl.so.1: not found".into()),
        },
    )
    .await;
    let id = r.new_input().await;
    r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": true}))
        .await;
    let (st, e) = r.post("/api/v1/transport/record", json!({})).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (503, Some("engine_unavailable"))
    );
    assert!(e["error"]["message"].as_str().unwrap().contains("libmxl"));
    let (_, s) = r.get("/api/v1/state").await;
    assert_eq!(s["engine"]["available"], false);
    assert!(s["engine"]["error"].as_str().unwrap().contains("libmxl"));
    // /readyz follows: 503 with the reason, /livez stays 200.
    until("not ready with a reason", || async {
        let resp = r.http.get(r.url("/readyz")).send().await.unwrap();
        resp.status() == 503 && resp.text().await.unwrap().contains("libmxl")
    })
    .await;
    assert_eq!(
        r.http.get(r.url("/livez")).send().await.unwrap().status(),
        200
    );
    let (_, h) = r.get("/api/v1/health").await;
    assert_eq!(h["ready"], false);
    assert_eq!(h["libmxl"]["loaded"], false);
}

#[tokio::test]
async fn an_unwritable_library_keeps_the_service_not_ready() {
    let dir = tempfile::tempdir().unwrap();
    // LIBRARY_DIR below a file cannot be created.
    std::fs::write(dir.path().join("library"), "in the way").unwrap();
    let r = Rig::with(dir, loaded()).await;
    until("not ready", || async {
        let resp = r.http.get(r.url("/readyz")).send().await.unwrap();
        resp.status() == 503 && resp.text().await.unwrap().contains("LIBRARY_DIR")
    })
    .await;
    assert_eq!(
        r.get("/api/v1/health").await.1["libraryDir"]["writable"],
        false
    );
}

#[tokio::test]
async fn the_mode_is_switched_and_shown_in_the_metrics() {
    let r = Rig::new().await;
    assert_eq!(r.get("/api/v1/mode").await.1, json!({"mode": "edit"}));
    assert_eq!(
        r.send(
            reqwest::Method::PUT,
            "/api/v1/mode",
            Some(json!({"mode": "show"}))
        )
        .await
        .0,
        200
    );
    assert_eq!(r.get("/api/v1/mode").await.1, json!({"mode": "show"}));
    let m = r
        .http
        .get(r.url("/metrics"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(m.contains("mxl_recorder_mode{mode=\"show\"} 1"));
    let (st, e) = r
        .send(
            reqwest::Method::PUT,
            "/api/v1/mode",
            Some(json!({"mode": "party"})),
        )
        .await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (400, Some("invalid_request"))
    );
    assert_eq!(r.app.mode(), crate::http::Mode::Show);
}

#[tokio::test]
async fn metrics_have_the_proposed_names_and_only_the_prefix() {
    let r = Rig::new().await;
    let id = r.new_input().await;
    r.connect(&id, 2).await;
    r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": true}))
        .await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let m = r
        .http
        .get(r.url("/metrics"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    for line in [
        "mxl_recorder_realtime 0",
        "mxl_recorder_engine_available 1",
        "mxl_recorder_nmos_registered 0",
        "mxl_recorder_recording 0",
        "mxl_recorder_takes_total 0",
        "mxl_recorder_inputs 1",
        "mxl_recorder_inputs_armed 1",
        "mxl_recorder_connected_channels 2",
        "mxl_recorder_websocket_clients 0",
        "mxl_recorder_gap_events_total{input=\"in-1\"} 0",
        "mxl_recorder_gap_frames_total{input=\"in-1\"} 0",
        "mxl_recorder_overrun_frames_total{input=\"in-1\"} 0",
        "mxl_recorder_errors_total{input=\"in-1\",cause=\"read\"} 0",
        "mxl_recorder_errors_total{input=\"in-1\",cause=\"write\"} 0",
    ] {
        assert!(m.lines().any(|l| l == line), "missing {line}\n{m}");
    }
    assert!(m.contains("mxl_recorder_write_buffer_fill "));
    assert!(m.contains("mxl_recorder_free_bytes "));
    for l in m.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        assert!(l.starts_with("mxl_recorder_"), "{l}");
    }
}

#[tokio::test]
async fn a_restart_restores_inputs_names_and_the_armed_state() {
    let dir = tempfile::tempdir().unwrap();
    let first = Rig::with(dir, loaded()).await;
    let a = first.new_input().await;
    let b = first.new_input().await;
    first
        .patch(
            &format!("/api/v1/inputs/{a}"),
            json!({"name": "Publikum", "armed": true}),
        )
        .await;
    first.delete(&format!("/api/v1/inputs/{b}")).await;
    let Rig { dir, rec, .. } = first;
    drop(rec);

    // A new process on the same STATE_DIR.
    let second = Rig::with(dir, loaded()).await;
    assert!(
        second.rec.engine().slot_armed("in-1"),
        "the engine is armed again"
    );
    let (_, l) = second.get("/api/v1/inputs").await;
    let inputs = l["inputs"].as_array().unwrap();
    assert_eq!(inputs.len(), 1);
    assert_eq!(inputs[0]["id"], "in-1");
    assert_eq!(inputs[0]["name"], "Publikum");
    assert_eq!(inputs[0]["nameUser"], true);
    assert_eq!(inputs[0]["armed"], true);
    assert_eq!(inputs[0]["armedUnconnected"], true);
    // The counter goes on: in-2 was deleted, its number is not reused.
    assert_eq!(second.new_input().await, "in-3");
}

// ---- ring recording (SPECIFICATION.md 3.1) ----------------------------------------------

#[tokio::test]
async fn the_ring_setting_has_defaults_is_checked_and_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let r = Rig::with(dir, loaded()).await;
    let (st, v) = r.get("/api/v1/ring").await;
    assert_eq!(st, 200);
    assert_eq!(
        v["config"],
        json!({"on": false, "by": "time", "minutes": 240, "gb": 100, "protect": true})
    );
    assert_eq!(v["status"]["active"], false);
    // Partial changes; the rest stays.
    let (st, v) = r
        .send(
            reqwest::Method::PUT,
            "/api/v1/ring",
            Some(json!({"on": true, "by": "size", "gb": 7})),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["config"]["minutes"], 240);
    assert_eq!(v["config"]["gb"], 7);
    assert_eq!(v["status"]["limitBytes"], 7_000_000_000u64);
    for bad in [
        json!({"minutes": 0}),
        json!({"gb": 0}),
        json!({"by": "weight"}),
        json!({"nope": 1}),
    ] {
        let (st, e) = r
            .send(reqwest::Method::PUT, "/api/v1/ring", Some(bad))
            .await;
        assert_eq!(st, 400, "{e}");
        assert_eq!(e["error"]["code"], "invalid_request");
    }
    assert_eq!(r.get("/api/v1/ring").await.1["config"]["gb"], 7);
    // It is in the state and in the file.
    assert_eq!(r.get("/api/v1/state").await.1["ring"]["config"]["on"], true);
    let Rig { dir, rec, .. } = r;
    drop(rec);
    assert!(dir.path().join("state").join("ring.json").exists());
    let again = Rig::with(dir, loaded()).await;
    let (_, v) = again.get("/api/v1/ring").await;
    assert_eq!(v["config"]["on"], true);
    assert_eq!(v["config"]["by"], "size");
    assert_eq!(v["config"]["gb"], 7);
}

#[tokio::test]
async fn the_ring_setting_is_locked_in_show_mode_and_while_recording() {
    let r = Rig::new().await;
    let id = r.new_input().await;
    r.connect(&id, 1).await;
    r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": true}))
        .await;
    let put = |b: Value| r.send(reqwest::Method::PUT, "/api/v1/ring", Some(b));
    r.post("/api/v1/transport/record", json!({})).await;
    let (st, e) = put(json!({"on": true})).await;
    assert_eq!((st, e["error"]["code"].as_str()), (409, Some("recording")));
    r.post("/api/v1/transport/stop", json!({})).await;
    r.send(
        reqwest::Method::PUT,
        "/api/v1/mode",
        Some(json!({"mode": "show"})),
    )
    .await;
    let (st, e) = put(json!({"on": true})).await;
    assert_eq!((st, e["error"]["code"].as_str()), (409, Some("show_mode")));
    // Reading stays possible.
    assert_eq!(r.get("/api/v1/ring").await.0, 200);
    r.send(
        reqwest::Method::PUT,
        "/api/v1/mode",
        Some(json!({"mode": "edit"})),
    )
    .await;
    assert_eq!(put(json!({"on": true})).await.0, 200);
}

#[tokio::test]
async fn a_ring_take_is_marked_and_shows_the_window_and_can_be_marked_good() {
    let r = Rig::new().await;
    let id = r.new_input().await;
    r.connect(&id, 2).await;
    r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": true}))
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    // The other unit is derived live: 2 channels x 48000 x 4 bytes.
    let (_, v) = r.get("/api/v1/ring").await;
    assert_eq!(v["status"]["rateBytesPerSecond"], 384_000);
    assert_eq!(v["status"]["limitBytes"], 240u64 * 60 * 384_000);
    let mut ws = r.ws().await;
    next(&mut ws, |m| m["type"] == "state").await;
    r.send(
        reqwest::Method::PUT,
        "/api/v1/ring",
        Some(json!({"on": true, "minutes": 2})),
    )
    .await;
    let m = next(&mut ws, |m| m["type"] == "ring").await;
    assert_eq!(m["event"], "config");
    assert_eq!(m["ring"]["config"]["minutes"], 2);

    let (st, rec) = r
        .post("/api/v1/transport/record", json!({"id": "ring-1"}))
        .await;
    assert_eq!(st, 201, "{rec}");
    until("the window shows audio", || async {
        let s = r.get("/api/v1/ring").await.1["status"].clone();
        s["active"] == true && s["windowFrames"].as_u64().unwrap_or(0) > 4_800
    })
    .await;
    let s = r.get("/api/v1/ring").await.1["status"].clone();
    assert_eq!(s["takeId"], "ring-1");
    assert_eq!(s["segmentFrames"], 2 * 60 * 48_000 / 3);
    // The 1 Hz status message carries the ring status too.
    let m = next(&mut ws, |m| m["type"] == "status").await;
    assert_eq!(m["ring"]["active"], true);
    let (_, stopped) = r.post("/api/v1/transport/stop", json!({})).await;
    assert_eq!(stopped["take"]["ring"], true);
    assert_eq!(stopped["take"]["good"], false);
    assert_eq!(r.get("/api/v1/ring").await.1["status"]["active"], false);
    // Status "good" (proposal, 12.2).
    let (st, t) = r.patch("/api/v1/takes/ring-1", json!({"good": true})).await;
    assert_eq!(st, 200, "{t}");
    assert_eq!(t["good"], true);
    assert_eq!(t["ring"], true);
    assert_eq!(r.get("/api/v1/takes/ring-1").await.1["good"], true);
    assert_eq!(
        r.patch("/api/v1/takes/nope", json!({"good": true})).await.0,
        404
    );
    assert_eq!(
        r.patch("/api/v1/takes/ring-1", json!({"bad": 1})).await.0,
        400
    );
    // A take recorded with ring recording off is a plain take.
    r.send(
        reqwest::Method::PUT,
        "/api/v1/ring",
        Some(json!({"on": false})),
    )
    .await;
    r.post("/api/v1/transport/record", json!({"id": "plain"}))
        .await;
    let (_, p) = r.post("/api/v1/transport/stop", json!({})).await;
    assert_eq!(p["take"]["ring"], false);
    let m = std::fs::read_to_string(r.library().join("plain").join("take.json")).unwrap();
    assert!(!m.contains("segment_frames"));
}

#[tokio::test]
async fn a_restart_completes_a_ring_take_a_crash_left_behind() {
    use crate::engine::wav::{WavMeta, WavWriter, DEFAULT_MAX_FILE_BYTES};
    let dir = tempfile::tempdir().unwrap();
    let take = dir.path().join("library").join("crashed");
    std::fs::create_dir_all(&take).unwrap();
    let meta = WavMeta {
        start_index: 9_000,
        channel_name: "x".into(),
        channel_index: 1,
        take_name: "Crashed".into(),
        part: 1,
        unix_seconds: 1,
    };
    let mut w =
        WavWriter::create(&take.join("in-1_01.wav"), &meta, DEFAULT_MAX_FILE_BYTES).unwrap();
    w.write(&[0.5f32; 4_800]).unwrap();
    w.finish().unwrap();
    std::fs::write(
        take.join("take.json"),
        json!({
            "format_version": 1, "id": "crashed", "name": "Crashed", "sample_rate": 48000,
            "file_format": "wav-float32-mono", "start_index": 9_000, "created_unix": 1,
            "complete": false, "files": [], "ring": true, "segment_frames": 960_000, "good": false,
        })
        .to_string(),
    )
    .unwrap();
    let r = Rig::with(dir, loaded()).await;
    let (st, t) = r.get("/api/v1/takes/crashed").await;
    assert_eq!(st, 200);
    assert_eq!(t["complete"], true);
    assert_eq!(t["recovered"], true);
    assert_eq!(t["durationFrames"], 4_800);
    assert_eq!(t["files"][0]["file"], "in-1_01.wav");
}

#[tokio::test]
async fn the_ring_metrics_are_proposed_names() {
    let r = Rig::new().await;
    let m = r
        .http
        .get(r.url("/metrics"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    for line in [
        "mxl_recorder_ring_enabled 0",
        "mxl_recorder_ring_active 0",
        "mxl_recorder_ring_segments 0",
        "mxl_recorder_ring_pruned_segments_total 0",
        "mxl_recorder_ring_limit_exceeded 0",
    ] {
        assert!(m.lines().any(|l| l == line), "missing {line}\n{m}");
    }
}

// ---- pass-through (SPECIFICATION.md 3.4) ------------------------------------------------

#[tokio::test]
async fn pass_through_is_on_by_default_switchable_always_and_persistent() {
    let dir = tempfile::tempdir().unwrap();
    let r = Rig::with(dir, loaded()).await;
    let id = r.new_input().await;
    let a = input_state(&r, &id).await;
    assert_eq!(a["thru"], true);
    assert_eq!(a["thruLive"], Value::Null, "no connection, no output");
    r.connect(&id, 2).await;
    let mut ws = r.ws().await;
    next(&mut ws, |m| m["type"] == "state").await;
    let (st, v) = r
        .patch(&format!("/api/v1/inputs/{id}"), json!({"thru": false}))
        .await;
    assert_eq!((st, &v["thru"]), (200, &json!(false)), "{v}");
    let m = next(&mut ws, |m| m["type"] == "input" && m["event"] == "thru").await;
    assert_eq!(m["input"]["thru"], false);
    // Armed and recording, in show mode: the switch stays usable (3.4).
    r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": true}))
        .await;
    r.send(
        reqwest::Method::PUT,
        "/api/v1/mode",
        Some(json!({"mode": "show"})),
    )
    .await;
    r.post("/api/v1/transport/record", json!({})).await;
    let (st, v) = r
        .patch(&format!("/api/v1/inputs/{id}"), json!({"thru": true}))
        .await;
    assert_eq!((st, &v["thru"]), (200, &json!(true)), "{v}");
    r.post("/api/v1/transport/stop", json!({})).await;
    // Without an output domain the reason is shown, the recording is not affected.
    until("the reason is shown", || async {
        input_state(&r, &id).await["thruLive"]["lastError"] == "no output domain is configured"
    })
    .await;
    let live = input_state(&r, &id).await["thruLive"].clone();
    assert_eq!(live["active"], false);
    assert_eq!(live["flowId"], Value::Null);
    r.patch(&format!("/api/v1/inputs/{id}"), json!({"thru": false}))
        .await;
    let m = r
        .http
        .get(r.url("/metrics"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    for l in [
        "mxl_recorder_thru_active{input=\"in-1\"} 0",
        "mxl_recorder_thru_errors_total{input=\"in-1\"} 1",
    ] {
        assert!(
            m.lines().any(|x| x.starts_with(&l[..l.len() - 2])),
            "missing {l}\n{m}"
        );
    }
    let Rig { dir, rec, .. } = r;
    drop(rec);
    let again = Rig::with(dir, loaded()).await;
    assert_eq!(input_state(&again, "in-1").await["thru"], false);
    assert!(!again.rec.engine().status().slots.iter().any(|s| s.thru));
}

// ---- WebSocket ------------------------------------------------------------------------

#[tokio::test]
async fn the_websocket_starts_with_the_state_then_sends_changes() {
    let r = Rig::new().await;
    let pre = r.new_input().await;
    let mut ws = r.ws().await;
    let first = match ws.next().await.unwrap().unwrap() {
        WsMessage::Text(t) => serde_json::from_str::<Value>(t.as_str()).unwrap(),
        other => panic!("{other:?}"),
    };
    assert_eq!(first["type"], "state");
    assert_eq!(first["state"]["inputs"][0]["id"], pre);
    assert_eq!(first["state"]["mode"], "edit");
    assert_eq!(r.rec.ws_clients(), 1);

    let id = r.new_input().await;
    let m = next(&mut ws, |m| m["type"] == "input" && m["event"] == "created").await;
    assert_eq!(
        (m["id"].as_str(), m["input"]["id"].as_str()),
        (Some(id.as_str()), Some(id.as_str()))
    );

    r.patch(&format!("/api/v1/inputs/{id}"), json!({"name": "Bass"}))
        .await;
    let m = next(&mut ws, |m| m["event"] == "renamed").await;
    assert_eq!(m["input"]["name"], "Bass");

    r.connect(&id, 2).await;
    let m = next(&mut ws, |m| m["event"] == "connected").await;
    assert_eq!(m["input"]["format"], "stereo");
    r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": true}))
        .await;
    let m = next(&mut ws, |m| m["event"] == "armed").await;
    assert_eq!(m["input"]["armed"], true);

    // Levels at about 20 Hz: one value per channel.
    let m = next(&mut ws, |m| m["type"] == "meters").await;
    assert_eq!(m["inputs"][&id]["peakDb"].as_array().unwrap().len(), 2);
    assert_eq!(m["inputs"][&id]["rmsDb"].as_array().unwrap().len(), 2);
    let t0 = Instant::now();
    let mut n = 0;
    while t0.elapsed() < Duration::from_millis(1000) {
        next(&mut ws, |m| m["type"] == "meters").await;
        n += 1;
    }
    assert!((10..=30).contains(&n), "{n} meter messages in 1 s");

    // Status about once a second: counters, buffer, free space.
    let m = next(&mut ws, |m| m["type"] == "status").await;
    assert_eq!(m["status"]["connectedChannels"], 2);
    assert!(m["status"]["writeBufferFill"].is_number());
    assert_eq!(m["inputs"][&id]["live"]["gapFrames"], 0);

    r.post("/api/v1/transport/record", json!({"id": "t1"}))
        .await;
    let m = next(&mut ws, |m| m["type"] == "recording").await;
    assert_eq!(m["recording"]["takeId"], "t1");
    assert_eq!(m["take"], Value::Null);
    tokio::time::sleep(Duration::from_millis(300)).await;
    r.post("/api/v1/transport/stop", json!({})).await;
    let m = next(&mut ws, |m| {
        m["type"] == "recording" && m["recording"].is_null()
    })
    .await;
    assert_eq!(m["take"]["id"], "t1");
    assert_eq!(m["take"]["complete"], true);

    r.send(
        reqwest::Method::PUT,
        "/api/v1/mode",
        Some(json!({"mode": "show"})),
    )
    .await;
    assert_eq!(next(&mut ws, |m| m["type"] == "mode").await["mode"], "show");
    r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": false}))
        .await;
    r.send(
        reqwest::Method::PUT,
        "/api/v1/mode",
        Some(json!({"mode": "edit"})),
    )
    .await;
    r.delete(&format!("/api/v1/inputs/{id}")).await;
    let m = next(&mut ws, |m| m["event"] == "removed").await;
    assert_eq!(
        (m["id"].as_str(), m["input"].clone()),
        (Some(id.as_str()), Value::Null)
    );

    drop(ws);
    until("client counted out", || async { r.rec.ws_clients() == 0 }).await;
}

#[tokio::test]
async fn a_loss_of_signal_is_announced_as_a_state_change() {
    let r = Rig::new().await;
    let id = r.new_input().await;
    let flow = r.connect(&id, 1).await;
    let f = FakeFlow::new(r.clock.clone(), 1);
    r.factory.add(r.domain, flow, f.clone());
    until("connected", || async {
        input_state(&r, &id).await["connection"]["state"] == "connected"
    })
    .await;
    // Re-attach on the flow we control.
    let mut ws = r.ws().await;
    next(&mut ws, |m| m["type"] == "state").await;
    r.rec
        .inputs()
        .activate(ActivationRequest {
            slot_key: id.clone(),
            master_enable: false,
            domain_id: None,
            flow_id: None,
            sender_id: None,
            restore: false,
        })
        .await
        .unwrap();
    next(&mut ws, |m| m["event"] == "disconnected").await;
    r.rec
        .inputs()
        .activate(ActivationRequest {
            slot_key: id.clone(),
            master_enable: true,
            domain_id: Some(r.domain),
            flow_id: Some(flow),
            sender_id: None,
            restore: false,
        })
        .await
        .unwrap();
    next(&mut ws, |m| m["event"] == "connected").await;
    until("signal", || async {
        input_state(&r, &id).await["connection"]["state"] == "connected"
    })
    .await;
    // Messages from the start-up of the reader (a short "no signal" before the first
    // block) must not be taken for the outage.
    let until_t = Instant::now() + Duration::from_millis(600);
    while Instant::now() < until_t {
        let _ = tokio::time::timeout(Duration::from_millis(100), ws.next()).await;
    }
    f.set_outage(true);
    let m = next(&mut ws, |m| {
        m["event"] == "state" && m["input"]["connection"]["state"] == "no_signal"
    })
    .await;
    assert_eq!(m["id"], id);
    f.set_outage(false);
    next(&mut ws, |m| {
        m["event"] == "state" && m["input"]["connection"]["state"] == "connected"
    })
    .await;
    let v = input_state(&r, &id).await;
    assert!(v["live"]["gapEvents"].as_u64().unwrap() >= 1, "{v}");
}

#[tokio::test]
async fn a_stalled_client_is_dropped_and_never_holds_anything_up() {
    let r = Rig::new().await;
    r.rec.set_ws_send_timeout(Duration::from_millis(500));
    // A client that completes the handshake and then never reads.
    let mut stalled = r.ws().await;
    until("counted", || async { r.rec.ws_clients() == 1 }).await;

    // Far more data than the socket buffers and the broadcast buffer hold.
    let message: Arc<str> = Arc::from(json!({"type": "test", "pad": "x".repeat(8192)}).to_string());
    let t0 = Instant::now();
    for _ in 0..20_000 {
        r.rec.publish_raw(message.clone());
    }
    assert!(
        t0.elapsed() < Duration::from_secs(5),
        "publishing must not wait for the client: {:?}",
        t0.elapsed()
    );
    until("stalled client dropped", || async {
        r.rec.ws_clients() == 0
    })
    .await;

    // Others are not affected: a new client gets the state again.
    let mut ws = r.ws().await;
    assert_eq!(next(&mut ws, |_| true).await["type"], "state");
    // The stalled one finds its connection closed once it reads again.
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        match tokio::time::timeout(Duration::from_secs(1), stalled.next()).await {
            Ok(Some(Ok(_))) => {}
            Ok(_) => break,
            Err(_) => assert!(Instant::now() < end, "connection stays open"),
        }
    }
}

#[tokio::test]
async fn shutdown_closes_sockets_and_refuses_changes() {
    let r = Rig::new().await;
    let id = r.new_input().await;
    let mut ws = r.ws().await;
    next(&mut ws, |m| m["type"] == "state").await;
    r.rec.begin_shutdown();
    let end = Instant::now() + Duration::from_secs(5);
    let mut saw_close = false;
    while Instant::now() < end {
        match tokio::time::timeout(Duration::from_secs(1), ws.next()).await {
            Ok(Some(Ok(WsMessage::Close(Some(f))))) => {
                assert_eq!(u16::from(f.code), 1001);
                saw_close = true;
                break;
            }
            Ok(Some(Ok(_))) => {}
            _ => break,
        }
    }
    assert!(saw_close, "the socket is closed with 1001");
    let (st, e) = r.post("/api/v1/inputs", json!({})).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (503, Some("shutting_down"))
    );
    assert_eq!(
        r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": true}))
            .await
            .0,
        503
    );
    assert_eq!(r.post("/api/v1/transport/record", json!({})).await.0, 503);
    // Reading still works.
    assert_eq!(r.get("/api/v1/state").await.0, 200);
}

#[tokio::test]
async fn shutdown_closes_the_running_take() {
    let r = Rig::new().await;
    let id = r.new_input().await;
    r.connect(&id, 1).await;
    r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": true}))
        .await;
    tokio::time::sleep(Duration::from_millis(250)).await;
    r.post("/api/v1/transport/record", json!({"id": "run"}))
        .await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(r.rec.recording().unwrap().take_id, "run");
    r.rec.shutdown(Duration::from_secs(5)).await;
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(r.library().join("run").join("take.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["complete"], true);
    let wav = hound::WavReader::open(r.library().join("run").join("in-1_01.wav")).unwrap();
    assert!(wav.len() > 10_000);
    assert_eq!(r.rec.recording(), None);
}

// ---- monitoring (SPECIFICATION.md 8.1.2) ----------------------------------------------

use crate::monitor::tests::{amplitude, decode, FakeRtsp};

async fn put_monitor(r: &Rig, session: &str, body: Value) -> (u16, Value) {
    r.send(
        reqwest::Method::PUT,
        &format!("/api/v1/monitor/{session}"),
        Some(body),
    )
    .await
}

async fn wait_packets(rtsp: &FakeRtsp, n: usize) {
    until("packets", || async { rtsp.packets() >= n }).await;
}

#[tokio::test]
async fn the_monitor_streams_the_selection_and_describes_it() {
    let rtsp = FakeRtsp::start();
    let url = rtsp.url();
    let r = Rig::with_env(&[("PREVIEW_PUBLISH_URL", &url)]).await;
    let a = r.new_input().await;
    r.connect(&a, 6).await;

    let (st, v) = r.get("/api/v1/monitor").await;
    assert_eq!(st, 200);
    assert_eq!(v["available"], true, "a shared MediaMTX is not checked");
    assert_eq!(v["mediamtx"]["builtin"], false);
    assert_eq!(v["whep"], false, "no PREVIEW_WHEP_URL");
    assert_eq!(v["maxSessions"], 8);
    assert_eq!(v["sessions"], json!([]));

    // the whole 5.1 block and the LFE alone
    let (st, v) = put_monitor(
        &r,
        "s1",
        json!({"select": [{"input": a}, {"input": a, "channel": 4}]}),
    )
    .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["session"], "s1");
    assert_eq!(v["path"], "stack/audio-recorder/s1");
    assert_eq!(v["whepUrl"], "/api/v1/whep/stack/audio-recorder/s1");
    assert_eq!(v["keepaliveSeconds"], 15);
    assert_eq!(v["downmix"], true);
    assert_eq!(
        v["selection"],
        json!([
            {"input": "in-1", "channel": null, "connected": true, "channels": 6,
             "format": "5.1", "mode": "downmix"},
            {"input": "in-1", "channel": 4, "connected": true, "channels": 6,
             "format": "5.1", "mode": "channel"},
        ])
    );
    wait_packets(&rtsp, 40).await;
    until("playing", || async {
        r.get("/api/v1/monitor/s1").await.1["state"] == "playing"
    })
    .await;
    let (_, v) = r.get("/api/v1/monitor").await;
    assert_eq!(
        v["sessions"],
        json!([{"session": "s1", "state": "playing"}])
    );
    assert!(r
        .rec
        .render_metrics()
        .contains("mxl_recorder_monitor_sessions 1\n"));

    // the LFE (4 kHz, 0.125) is heard alone; the downmix leaves it out
    let pcm = decode(&rtsp, 10);
    let lfe = amplitude(&pcm, 0, 4000.0);
    assert!((lfe - 0.125).abs() < 0.03, "{lfe}");

    // keepalive and stop
    let (st, _) = r.post("/api/v1/monitor/s1/keepalive", json!({})).await;
    assert_eq!(st, 204);
    let (st, _) = r.delete("/api/v1/monitor/s1").await;
    assert_eq!(st, 204);
    for (m, path) in [
        (reqwest::Method::GET, "/api/v1/monitor/s1"),
        (reqwest::Method::DELETE, "/api/v1/monitor/s1"),
        (reqwest::Method::POST, "/api/v1/monitor/s1/keepalive"),
    ] {
        let (st, v) = r.send(m, path, None).await;
        assert_eq!(
            (st, &v["error"]["code"]),
            (404, &json!("not_found")),
            "{path}"
        );
    }
    assert_eq!(r.rec.monitor().session_count(), 0);
}

#[tokio::test]
async fn monitor_requests_are_checked() {
    let r = Rig::with_env(&[("PREVIEW_PUBLISH_URL", "rtsp://127.0.0.1:9")]).await;
    let a = r.new_input().await;
    r.connect(&a, 6).await;
    let b = r.new_input().await;
    r.connect(&b, 5).await;
    let code = |v: &Value| v["error"]["code"].as_str().unwrap_or("").to_string();

    let (st, v) = put_monitor(&r, "s1", json!({"select": [{"input": "in-99"}]})).await;
    assert_eq!((st, code(&v).as_str()), (404, "not_found"));
    let (st, v) = put_monitor(&r, "Bad_Id", json!({"select": [{"input": a}]})).await;
    assert_eq!((st, code(&v).as_str()), (400, "invalid_request"));
    let (st, v) = put_monitor(&r, "s1", json!({"select": [{"input": a, "channel": 7}]})).await;
    assert_eq!((st, code(&v).as_str()), (400, "invalid_request"));
    let (st, v) = put_monitor(&r, "s1", json!({"select": [{"input": a, "channel": 0}]})).await;
    assert_eq!((st, code(&v).as_str()), (400, "invalid_request"));
    let (st, v) = put_monitor(&r, "s1", json!({"select": [{"input": a, "extra": 1}]})).await;
    assert_eq!((st, code(&v).as_str()), (400, "invalid_request"));
    let (st, v) = put_monitor(&r, "s1", json!({"channels": []})).await;
    assert_eq!((st, code(&v).as_str()), (400, "invalid_request"));
    // five channels have no downmix layout
    let (st, v) = put_monitor(&r, "s1", json!({"select": [{"input": b}]})).await;
    assert_eq!((st, code(&v).as_str()), (400, "unsupported_format"));
    // an empty selection ends the session
    let (st, v) = put_monitor(&r, "s1", json!({"select": [{"input": a}]})).await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = put_monitor(&r, "s1", json!({"select": []})).await;
    assert_eq!((st, &v["state"]), (200, &json!("stopped")));
    assert_eq!(r.get("/api/v1/monitor/s1").await.0, 404);
    // the limit
    for i in 0..8 {
        let (st, _) = put_monitor(&r, &format!("s{i}"), json!({"select": [{"input": a}]})).await;
        assert_eq!(st, 200);
    }
    let (st, v) = put_monitor(&r, "s8", json!({"select": [{"input": a}]})).await;
    assert_eq!((st, code(&v).as_str()), (409, "monitor_limit"));
}

#[tokio::test]
async fn shutdown_stops_the_monitor_sessions_and_refuses_new_ones() {
    let rtsp = FakeRtsp::start();
    let url = rtsp.url();
    let r = Rig::with_env(&[("PREVIEW_PUBLISH_URL", &url)]).await;
    let a = r.new_input().await;
    r.connect(&a, 2).await;
    let (st, _) = put_monitor(&r, "s1", json!({"select": [{"input": a}]})).await;
    assert_eq!(st, 200);
    wait_packets(&rtsp, 5).await;
    r.rec.begin_shutdown();
    assert_eq!(r.rec.monitor().session_count(), 0);
    let (st, v) = put_monitor(&r, "s2", json!({"select": [{"input": a}]})).await;
    assert_eq!((st, &v["error"]["code"]), (503, &json!("shutting_down")));
    let (st, v) = r
        .send(reqwest::Method::PUT, "/api/v1/downmix", Some(json!({})))
        .await;
    assert_eq!((st, &v["error"]["code"]), (503, &json!("shutting_down")));
}

#[tokio::test]
async fn the_downmix_preset_is_served_saved_and_reset() {
    let r = Rig::new().await;
    let (st, reference) = r.get("/api/v1/downmix/reference").await;
    assert_eq!(st, 200);
    assert_eq!(reference["id"], "reference");
    let five_one = reference["matrices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["from"] == "5.1")
        .unwrap();
    // L row: L 0 dB, R -inf, C -3 dB, LFE -inf, Ls -3 dB, Rs -inf
    let row = five_one["gains_db"][0].as_array().unwrap();
    assert_eq!(row[0], json!(0.0));
    assert_eq!(row[1], json!("-inf"));
    assert!((row[2].as_f64().unwrap() + 3.0103).abs() < 1e-3);
    assert_eq!(row[3], json!("-inf"), "LFE left out");
    assert!((row[4].as_f64().unwrap() + 3.0103).abs() < 1e-3);
    assert_eq!(r.get("/api/v1/downmix").await.1, reference, "the default");

    // refused: wrong shape, too loud, unknown format
    for bad in [
        json!({"matrices": [{"from": "5.1", "to": "stereo", "gains_db": [[0.0], [0.0]]}]}),
        json!({"matrices": [{"from": "mono", "to": "stereo", "gains_db": [[25.0], [0.0]]}]}),
        json!({"matrices": [{"from": "9.9", "to": "stereo", "gains_db": [[0.0], [0.0]]}]}),
    ] {
        let (st, v) = r
            .send(reqwest::Method::PUT, "/api/v1/downmix", Some(bad))
            .await;
        assert_eq!((st, &v["error"]["code"]), (400, &json!("invalid_request")));
    }
    let (_, still) = r.get("/api/v1/downmix").await;
    assert_eq!(still, reference, "a refused preset changes nothing");

    let mut preset = reference.clone();
    preset["id"] = json!("mine");
    for m in preset["matrices"].as_array_mut().unwrap() {
        if m["from"] == "5.1" {
            m["gains_db"][0][2] = json!("-inf");
        }
    }
    let (st, v) = r
        .send(
            reqwest::Method::PUT,
            "/api/v1/downmix",
            Some(preset.clone()),
        )
        .await;
    assert_eq!((st, &v["id"]), (200, &json!("mine")));
    assert_eq!(r.get("/api/v1/downmix").await.1, preset);

    // the mixer's whole settings are accepted, too
    let whole = json!({"presets": [preset.clone()], "settings": {"downmix_set": "mine"}});
    let (st, _) = r
        .send(reqwest::Method::PUT, "/api/v1/downmix", Some(whole))
        .await;
    assert_eq!(st, 200);

    // a new process on the same STATE_DIR has it
    let Rig { dir, rec, .. } = r;
    drop(rec);
    let again = Rig::with(dir, loaded()).await;
    assert_eq!(again.get("/api/v1/downmix").await.1, preset);
    let (st, back) = again.delete("/api/v1/downmix").await;
    assert_eq!(st, 200);
    assert_eq!(back, reference);
    assert_eq!(again.get("/api/v1/downmix").await.1, reference);
    assert!(!again.dir.path().join("state").join("downmix.json").exists());
}

/// A stand-in for the WHEP endpoint of MediaMTX: `ok` answers 201 with the offer reversed,
/// anything else 404.
async fn fake_whep() -> String {
    use axum::body::Bytes;
    use axum::http::{header, HeaderMap, StatusCode};
    use axum::response::IntoResponse;
    let app = axum::Router::new().route(
        "/{*rest}",
        axum::routing::post(
            |axum::extract::Path(rest): axum::extract::Path<String>,
             headers: HeaderMap,
             body: Bytes| async move {
                let ct = headers
                    .get(header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                if rest == "stack/audio-recorder/ok/whep" && ct == "application/sdp" {
                    let mut answer = body.to_vec();
                    answer.reverse();
                    (
                        StatusCode::CREATED,
                        [(header::CONTENT_TYPE, "application/sdp")],
                        answer,
                    )
                        .into_response()
                } else {
                    (StatusCode::NOT_FOUND, "no stream").into_response()
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

async fn whep(r: &Rig, path: &str, body: &[u8]) -> (u16, Option<String>, Vec<u8>) {
    let resp = r
        .http
        .post(r.url(&format!("/api/v1/whep/{path}")))
        .header("content-type", "application/sdp")
        .body(body.to_vec())
        .send()
        .await
        .unwrap();
    let st = resp.status().as_u16();
    let ct = resp
        .headers()
        .get("content-type")
        .map(|v| v.to_str().unwrap().to_string());
    (st, ct, resp.bytes().await.unwrap().to_vec())
}

#[tokio::test]
async fn whep_is_passed_on_with_status_type_and_body() {
    let base = fake_whep().await;
    let r = Rig::with_env(&[
        ("PREVIEW_PUBLISH_URL", "rtsp://127.0.0.1:9"),
        ("PREVIEW_WHEP_URL", &base),
    ])
    .await;
    let (st, ct, body) = whep(&r, "stack/audio-recorder/ok", b"offer").await;
    assert_eq!(st, 201);
    assert_eq!(ct.as_deref(), Some("application/sdp"));
    assert_eq!(body, b"reffo");
    // a stream that is not there yet: MediaMTX says 404, the browser retries
    let (st, _, body) = whep(&r, "stack/audio-recorder/later", b"offer").await;
    assert_eq!((st, body.as_slice()), (404, b"no stream".as_slice()));
    // not a path of this recorder
    let (st, _, _) = whep(&r, "other/ok", b"offer").await;
    assert_eq!(st, 404);
    let (st, _, _) = whep(&r, "stack/audio-recorder", b"offer").await;
    assert_eq!(st, 404);
    // unclean paths and big bodies
    // (an HTTP client cleans `..` itself, so this goes to the command directly)
    let e = r
        .rec
        .whep(
            "stack/audio-recorder/../ok",
            "application/sdp",
            b"x".to_vec(),
        )
        .await
        .unwrap_err();
    assert_eq!(e.status.as_u16(), 400);
    let (st, _, _) = whep(&r, "stack/audio-recorder/a%20b", b"offer").await;
    assert_eq!(st, 400);
    let big = vec![b'x'; 64 * 1024 + 1];
    let (st, _, _) = whep(&r, "stack/audio-recorder/ok", &big).await;
    assert_eq!(st, 400);
    // only POST
    let (st, _) = r.get("/api/v1/whep/stack/audio-recorder/ok").await;
    assert_eq!(st, 405);
}

#[tokio::test]
async fn whep_without_mediamtx_is_503() {
    // a shared MediaMTX without a WHEP address
    let r = Rig::with_env(&[("PREVIEW_PUBLISH_URL", "rtsp://127.0.0.1:9")]).await;
    assert_eq!(whep(&r, "stack/audio-recorder/ok", b"offer").await.0, 503);
    // a WHEP address where nothing listens
    let dead = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://127.0.0.1:{}", l.local_addr().unwrap().port())
    };
    let r = Rig::with_env(&[
        ("PREVIEW_PUBLISH_URL", "rtsp://127.0.0.1:9"),
        ("PREVIEW_WHEP_URL", &dead),
    ])
    .await;
    assert_eq!(whep(&r, "stack/audio-recorder/ok", b"offer").await.0, 503);
    // the built-in MediaMTX that is not running: its WHEP port answers nothing
    let free = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port().to_string()
    };
    let r = Rig::with_env(&[("MEDIAMTX_WHEP_PORT", &free)]).await;
    assert_eq!(whep(&r, "stack/audio-recorder/ok", b"offer").await.0, 503);
    let (_, v) = r.get("/api/v1/monitor").await;
    assert_eq!(v["available"], false);
    assert_eq!(v["mediamtx"]["builtin"], true);
    assert_eq!(v["whep"], true);
}

#[tokio::test]
async fn metrics_name_the_monitor_and_the_built_in_mediamtx_only_when_it_is_used() {
    let shared = Rig::with_env(&[("PREVIEW_PUBLISH_URL", "rtsp://127.0.0.1:9")]).await;
    let m = shared.rec.render_metrics();
    assert!(m.contains("mxl_recorder_monitor_sessions 0\n"));
    assert!(m.contains("mxl_recorder_monitor_dropped_frames_total 0\n"));
    assert!(!m.contains("mediamtx"));
    let builtin = Rig::new().await;
    let m = builtin.rec.render_metrics();
    assert!(m.contains("mxl_recorder_mediamtx_running 0\n"));
    assert!(m.contains("mxl_recorder_mediamtx_restarts_total 0\n"));
    assert!(m
        .lines()
        .filter(|l| !l.is_empty())
        .all(|l| l.starts_with("# ") || l.starts_with("mxl_recorder_")));
}

/// With a real MediaMTX (only when `MEDIAMTX_BIN` names it, like the libmxl tests need
/// `MXL_LIB_PATH`): the recorder runs it as its child, a session publishes to it over RTSP, and
/// a WHEP offer through the web port is answered with an SDP that offers Opus.
#[tokio::test]
async fn a_real_mediamtx_takes_the_stream_and_answers_whep() {
    let Some(bin) = std::env::var_os("MEDIAMTX_BIN") else {
        eprintln!("MEDIAMTX_BIN is not set: skipped");
        return;
    };
    let free_tcp = || {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port().to_string()
    };
    let free_udp = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
        .to_string();
    let (rtsp_port, whep_port) = (free_tcp(), free_tcp());
    let bin = bin.to_str().unwrap().to_string();
    let r = Rig::with_env(&[
        ("MEDIAMTX_BIN", &bin),
        ("MEDIAMTX_RTSP_PORT", &rtsp_port),
        ("MEDIAMTX_WHEP_PORT", &whep_port),
        ("MEDIAMTX_ICE_UDP_PORT", &free_udp),
    ])
    .await;
    r.rec.start_mediamtx().unwrap();
    until("MediaMTX is up", || async {
        r.get("/api/v1/monitor").await.1["available"] == true
            && std::net::TcpStream::connect(format!("127.0.0.1:{rtsp_port}")).is_ok()
            && std::net::TcpStream::connect(format!("127.0.0.1:{whep_port}")).is_ok()
    })
    .await;

    let offer = "v=0\r\no=- 4611731400430051336 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\n\
        a=group:BUNDLE 0\r\na=msid-semantic: WMS\r\n\
        m=audio 9 UDP/TLS/RTP/SAVPF 111\r\nc=IN IP4 0.0.0.0\r\na=rtcp:9 IN IP4 0.0.0.0\r\n\
        a=ice-ufrag:abcd\r\na=ice-pwd:0123456789012345678901\r\na=ice-options:trickle\r\n\
        a=fingerprint:sha-256 00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF\r\n\
        a=setup:actpass\r\na=mid:0\r\na=recvonly\r\na=rtcp-mux\r\n\
        a=rtpmap:111 opus/48000/2\r\na=fmtp:111 minptime=10;useinbandfec=1\r\n";
    // no stream yet: MediaMTX answers 404 through our proxy
    let (st, _, _) = whep(&r, "stack/audio-recorder/s1", offer.as_bytes()).await;
    assert_eq!(st, 404);

    let a = r.new_input().await;
    r.connect(&a, 2).await;
    let (st, v) = put_monitor(&r, "s1", json!({"select": [{"input": a}]})).await;
    assert_eq!(st, 200, "{v}");
    until("published", || async {
        r.get("/api/v1/monitor/s1").await.1["state"] == "playing"
    })
    .await;
    let mut answer = (0, None, Vec::new());
    for _ in 0..50 {
        answer = whep(&r, "stack/audio-recorder/s1", offer.as_bytes()).await;
        if answer.0 != 404 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let text = String::from_utf8_lossy(&answer.2).to_string();
    assert_eq!(answer.0, 201, "{text}");
    assert_eq!(answer.1.as_deref(), Some("application/sdp"));
    assert!(
        text.starts_with("v=0") && text.contains("opus/48000/2"),
        "{text}"
    );

    r.rec.begin_shutdown();
    let child = r.rec.monitor().child().clone();
    r.rec.shutdown(Duration::from_secs(5)).await;
    assert!(
        !child.status().running,
        "MediaMTX stopped with the recorder"
    );
}

// ---- Authentication (SPECIFICATION.md 14.1) -----------------------------------------------

mod auth {
    use super::*;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::http::HeaderValue;

    async fn req(
        rig: &Rig,
        m: reqwest::Method,
        path: &str,
        authorization: Option<&str>,
    ) -> reqwest::Response {
        let mut r = rig.http.request(m, rig.url(path));
        if let Some(a) = authorization {
            r = r.header("authorization", a);
        }
        r.send().await.unwrap()
    }

    async fn assert_401(r: reqwest::Response) {
        assert_eq!(r.status().as_u16(), 401);
        assert_eq!(r.headers()["www-authenticate"], "Bearer");
        let body = r.text().await.unwrap();
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["error"]["code"], "unauthorized", "{body}");
        assert!(!body.contains(TOKEN));
    }

    #[tokio::test]
    async fn without_a_token_setting_the_api_is_open() {
        let rig = Rig::new().await;
        assert_eq!(rig.get("/api/v1/version").await.0, 200);
        assert_eq!(rig.post("/api/v1/inputs", json!({})).await.0, 201);
    }

    #[tokio::test]
    async fn rest_without_a_token_is_401() {
        let rig = Rig::secured().await;
        assert_401(req(&rig, reqwest::Method::GET, "/api/v1/state", None).await).await;
    }

    #[tokio::test]
    async fn rest_with_a_wrong_token_is_401() {
        let rig = Rig::secured().await;
        for bad in [
            "Bearer wrong",
            "Bearer ",
            "Bearer",
            &format!("Bearer {TOKEN}x"),
            &format!("Bearer {}", &TOKEN[..TOKEN.len() - 1]),
            &format!("Basic {TOKEN}"),
            TOKEN,
        ] {
            assert_401(req(&rig, reqwest::Method::GET, "/api/v1/state", Some(bad)).await).await;
        }
    }

    #[tokio::test]
    async fn rest_with_the_right_token_works() {
        let rig = Rig::secured().await;
        for scheme in ["Bearer", "bearer", "BEARER"] {
            let r = req(
                &rig,
                reqwest::Method::GET,
                "/api/v1/state",
                Some(&format!("{scheme} {TOKEN}")),
            )
            .await;
            assert_eq!(r.status().as_u16(), 200);
        }
    }

    #[tokio::test]
    async fn every_method_and_unknown_paths_are_protected() {
        let rig = Rig::secured().await;
        for (m, p) in [
            (reqwest::Method::POST, "/api/v1/inputs"),
            (reqwest::Method::PATCH, "/api/v1/inputs/in-1"),
            (reqwest::Method::DELETE, "/api/v1/inputs/in-1"),
            (reqwest::Method::PUT, "/api/v1/mode"),
            (reqwest::Method::POST, "/api/v1/transport/record"),
            (reqwest::Method::DELETE, "/api/v1/takes/x"),
            (reqwest::Method::GET, "/api/v1/nope"),
            (reqwest::Method::OPTIONS, "/api/v1/state"),
        ] {
            assert_401(req(&rig, m, p, None).await).await;
        }
        // Nothing was changed by the refused requests.
        let ok = format!("Bearer {TOKEN}");
        let r = req(&rig, reqwest::Method::GET, "/api/v1/inputs", Some(&ok)).await;
        let v: Value = r.json().await.unwrap();
        assert_eq!(v["inputs"].as_array().unwrap().len(), 0);
        let r = req(&rig, reqwest::Method::GET, "/api/v1/nope", Some(&ok)).await;
        assert_eq!(r.status().as_u16(), 404);
    }

    #[tokio::test]
    async fn probes_and_metrics_stay_open() {
        let rig = Rig::secured().await;
        for p in ["/livez", "/metrics"] {
            assert_eq!(
                req(&rig, reqwest::Method::GET, p, None).await.status(),
                200,
                "{p}"
            );
        }
        // /readyz is 200 or 503 depending on readiness, never 401.
        let st = req(&rig, reqwest::Method::GET, "/readyz", None)
            .await
            .status();
        assert_ne!(st.as_u16(), 401);
    }

    fn ws_request(
        rig: &Rig,
        auth: Option<&str>,
        protocols: Option<&str>,
    ) -> tokio_tungstenite::tungstenite::handshake::client::Request {
        let mut r = format!("ws://{}/api/v1/ws", rig.base)
            .into_client_request()
            .unwrap();
        if let Some(a) = auth {
            r.headers_mut()
                .insert("authorization", HeaderValue::from_str(a).unwrap());
        }
        if let Some(p) = protocols {
            r.headers_mut()
                .insert("sec-websocket-protocol", HeaderValue::from_str(p).unwrap());
        }
        r
    }

    fn refused_with_401(e: tokio_tungstenite::tungstenite::Error) -> bool {
        matches!(e, tokio_tungstenite::tungstenite::Error::Http(r) if r.status().as_u16() == 401)
    }

    #[tokio::test]
    async fn websocket_without_or_with_a_wrong_token_is_401() {
        let rig = Rig::secured().await;
        for (a, p) in [
            (None, None),
            (Some("Bearer wrong"), None),
            (None, Some("arec.v1")),
            (None, Some("arec.v1, arec.token.wrong")),
            // An invalid header is not rescued by a valid protocol.
            (
                Some("Bearer wrong"),
                Some("arec.v1, arec.token.test-token-0123456789-abcdef"),
            ),
        ] {
            let e = tokio_tungstenite::connect_async(ws_request(&rig, a, p))
                .await
                .unwrap_err();
            assert!(refused_with_401(e), "{a:?} {p:?}");
        }
    }

    #[tokio::test]
    async fn websocket_with_the_bearer_header_works() {
        let rig = Rig::secured().await;
        let (mut ws, _) = tokio_tungstenite::connect_async(ws_request(
            &rig,
            Some(&format!("Bearer {TOKEN}")),
            None,
        ))
        .await
        .unwrap();
        let first = ws.next().await.unwrap().unwrap();
        let v: Value = serde_json::from_str(first.to_text().unwrap()).unwrap();
        assert_eq!(v["type"], "state");
    }

    #[tokio::test]
    async fn websocket_with_the_protocol_token_works_and_does_not_echo_it() {
        let rig = Rig::secured().await;
        let p = format!("arec.v1, arec.token.{TOKEN}");
        let (mut ws, resp) = tokio_tungstenite::connect_async(ws_request(&rig, None, Some(&p)))
            .await
            .unwrap();
        // The server selects arec.v1 only; the token is never sent back.
        assert_eq!(resp.headers()["sec-websocket-protocol"], "arec.v1");
        let first = ws.next().await.unwrap().unwrap();
        let v: Value = serde_json::from_str(first.to_text().unwrap()).unwrap();
        assert_eq!(v["type"], "state");
    }

    #[tokio::test]
    async fn a_token_in_the_query_is_not_accepted() {
        let rig = Rig::secured().await;
        let r = rig
            .http
            .get(rig.url(&format!("/api/v1/state?token={TOKEN}&access_token={TOKEN}")))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 401);
    }

    #[tokio::test]
    async fn the_ui_is_reachable_without_a_token() {
        let rig = Rig::secured().await;
        let web = tempfile::tempdir().unwrap();
        std::fs::write(web.path().join("index.html"), "<html>ui</html>").unwrap();
        std::fs::write(web.path().join("app.js"), "1").unwrap();
        let root = crate::webui::WebRoot::open(web.path());
        let app = http::router(rig.app.clone())
            .merge(super::super::router(
                rig.rec.clone(),
                Some(crate::config::Secret::new(TOKEN)),
            ))
            .merge(crate::webui::router(root));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        let c = reqwest::Client::new();
        for (p, want) in [
            ("/", 200),
            ("/app.js", 200),
            ("/api/v1/state", 401),
            ("/livez", 200),
        ] {
            let r = c.get(format!("http://{addr}{p}")).send().await.unwrap();
            assert_eq!(r.status().as_u16(), want, "{p}");
        }
    }

    #[tokio::test]
    async fn the_token_does_not_appear_in_metrics() {
        let rig = Rig::secured().await;
        let body = rig
            .http
            .get(rig.url("/metrics"))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        assert!(!body.contains(TOKEN));
    }
}

#[path = "project_api_tests.rs"]
mod project;

#[path = "export_api_tests.rs"]
mod export;
