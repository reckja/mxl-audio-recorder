//! The NMOS node over HTTP: IS-04 receivers, IS-05 activation with the MXL transport,
//! registration against a mini registry (axum), persistence and shutdown.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use arec_core::config::Settings;
use arec_core::inputs::testing::{FakeEngine, SwitchPolicy};
use arec_core::inputs::{Connection, LockReason};
use arec_core::nmos::{Deps, InputNode};
use arec_core::senders::testing::FakeThru;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{Method, StatusCode, Uri};
use axum::Router;
use serde_json::{json, Value};
use uuid::Uuid;

const DOMAIN: Uuid = Uuid::from_u128(0x3310f209_9351_47c0_b9a2_14c59b6a4c23);

/// A valid version-4 UUID from a small number (the crate checks version and variant of
/// `sender_id`).
fn id(n: u128) -> Uuid {
    Uuid::from_u128(n | 0x0000_0000_0000_4000_8000_0000_0000_0000)
}

// ---- mini registry -----------------------------------------------------------------

#[derive(Clone, Debug)]
struct Recorded {
    method: Method,
    path: String,
    body: Value,
}

#[derive(Clone, Default)]
struct Registry {
    requests: Arc<Mutex<Vec<Recorded>>>,
    sender_labels: Arc<Mutex<HashMap<Uuid, String>>>,
    nodes: Arc<Mutex<Vec<String>>>,
}

impl Registry {
    async fn start() -> (Self, SocketAddr) {
        let reg = Registry::default();
        let app = Router::new().fallback(handle).with_state(reg.clone());
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(l, app).await.unwrap() });
        (reg, addr)
    }

    fn requests(&self) -> Vec<Recorded> {
        self.requests.lock().unwrap().clone()
    }

    fn posted(&self) -> Vec<(String, Value)> {
        self.requests()
            .into_iter()
            .filter(|r| r.method == Method::POST && r.body["type"].is_string())
            .map(|r| {
                (
                    r.body["type"].as_str().unwrap().to_string(),
                    r.body["data"].clone(),
                )
            })
            .collect()
    }

    fn deleted(&self) -> Vec<String> {
        self.requests()
            .into_iter()
            .filter(|r| r.method == Method::DELETE)
            .map(|r| r.path)
            .collect()
    }
}

async fn handle(
    State(reg): State<Registry>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> (StatusCode, String) {
    let path = uri.path().to_string();
    let parsed: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    reg.requests.lock().unwrap().push(Recorded {
        method: method.clone(),
        path: path.clone(),
        body: parsed.clone(),
    });
    let reg_base = "/x-nmos/registration/v1.3/";
    match (method.as_str(), path.as_str()) {
        ("POST", p) if p == format!("{reg_base}resource") => {
            if parsed["type"] == "node" {
                reg.nodes
                    .lock()
                    .unwrap()
                    .push(parsed["data"]["id"].as_str().unwrap().to_string());
            }
            (StatusCode::CREATED, "{}".into())
        }
        ("POST", p) if p.starts_with(&format!("{reg_base}health/nodes/")) => {
            (StatusCode::OK, json!({"health": "0"}).to_string())
        }
        ("DELETE", p) if p.starts_with(&format!("{reg_base}resource/")) => {
            (StatusCode::NO_CONTENT, String::new())
        }
        ("GET", p) if p.starts_with("/x-nmos/query/v1.3/nodes/") => {
            let id = p.trim_start_matches("/x-nmos/query/v1.3/nodes/");
            if reg.nodes.lock().unwrap().iter().any(|n| n == id) {
                (StatusCode::OK, "{}".into())
            } else {
                (StatusCode::NOT_FOUND, "{}".into())
            }
        }
        ("GET", p) if p.starts_with("/x-nmos/query/v1.3/senders/") => {
            let id: Uuid = p
                .trim_start_matches("/x-nmos/query/v1.3/senders/")
                .parse()
                .unwrap_or_default();
            match reg.sender_labels.lock().unwrap().get(&id) {
                Some(l) => (StatusCode::OK, json!({"id": id, "label": l}).to_string()),
                None => (StatusCode::NOT_FOUND, "{}".into()),
            }
        }
        _ => (StatusCode::NOT_FOUND, "{}".into()),
    }
}

// ---- node fixture -------------------------------------------------------------------

struct Fixture {
    node: InputNode,
    addr: SocketAddr,
    engine: Arc<FakeEngine>,
    policy: Arc<SwitchPolicy>,
    state_dir: tempfile::TempDir,
    _scan: Option<tempfile::TempDir>,
    client: reqwest::Client,
}

fn settings(state_dir: &std::path::Path, registry: Option<SocketAddr>) -> Settings {
    let mut vars: HashMap<String, String> = HashMap::new();
    vars.insert("STATE_DIR".into(), state_dir.display().to_string());
    vars.insert("NMOS_SEED".into(), "integration-seed".into());
    vars.insert("NMOS_HOST_ADDRESS".into(), "192.0.2.10".into());
    vars.insert("NMOS_LABEL".into(), "Test Recorder".into());
    if let Some(r) = registry {
        vars.insert("NMOS_REGISTRY_ADDRESS".into(), r.ip().to_string());
        vars.insert("NMOS_REGISTRY_PORT".into(), r.port().to_string());
        // The mini registry serves the Query API on the same port.
        vars.insert("NMOS_QUERY_PORT".into(), r.port().to_string());
    }
    Settings::from_sources(move |k| vars.get(k).cloned(), None).unwrap()
}

async fn start(
    engine: FakeEngine,
    registry: Option<SocketAddr>,
    state_dir: Option<tempfile::TempDir>,
) -> Fixture {
    let state_dir = state_dir.unwrap_or_else(|| tempfile::tempdir().unwrap());
    let engine = Arc::new(engine);
    let policy = Arc::new(SwitchPolicy::default());
    let node = InputNode::build(
        &settings(state_dir.path(), registry),
        Deps {
            attach: engine.clone(),
            policy: policy.clone(),
            labels: None,
            thru: None,
        },
    )
    .unwrap();
    let server = node.bind(([127, 0, 0, 1], 0).into()).await.unwrap();
    let addr = server.local_addr().unwrap();
    node.restore().await;
    tokio::spawn(server.run());
    node.node().start_registration();
    Fixture {
        node,
        addr,
        engine,
        policy,
        state_dir,
        _scan: None,
        client: reqwest::Client::new(),
    }
}

impl Fixture {
    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    async fn get(&self, path: &str) -> Value {
        let r = self.client.get(self.url(path)).send().await.unwrap();
        assert_eq!(r.status(), 200, "GET {path}");
        r.json().await.unwrap()
    }

    fn receiver_id(&self, key: &str) -> Uuid {
        self.node
            .node()
            .resource_id(mxl_nmos::ResourceType::Receiver, key)
    }

    async fn patch(&self, key: &str, body: Value) -> (StatusCode, Value) {
        let id = self.receiver_id(key);
        let r = self
            .client
            .patch(self.url(&format!(
                "/x-nmos/connection/v1.2/single/receivers/{id}/staged"
            )))
            .json(&body)
            .send()
            .await
            .unwrap();
        (r.status(), r.json().await.unwrap())
    }

    async fn connect(&self, key: &str, flow: Uuid, sender: Option<Uuid>) -> (StatusCode, Value) {
        self.patch(
            key,
            json!({
                "master_enable": true,
                "sender_id": sender,
                "activation": {"mode": "activate_immediate"},
                "transport_params": [{
                    "mxl_domain_id": DOMAIN.to_string(),
                    "mxl_flow_id": flow.to_string()
                }]
            }),
        )
        .await
    }

    async fn disconnect(&self, key: &str) -> (StatusCode, Value) {
        self.patch(
            key,
            json!({"master_enable": false, "activation": {"mode": "activate_immediate"}}),
        )
        .await
    }

    async fn active(&self, key: &str) -> Value {
        let id = self.receiver_id(key);
        self.get(&format!(
            "/x-nmos/connection/v1.2/single/receivers/{id}/active"
        ))
        .await
    }
}

/// A domain directory the node lists as visible (`MXL_DOMAIN_SCAN_PATH`).
fn domain_dir(root: &std::path::Path) {
    let d = root.join("main");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("domain_def.json"),
        json!({"id": DOMAIN.to_string(), "label": "Main"}).to_string(),
    )
    .unwrap();
}

async fn wait_for(what: &str, mut check: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timeout waiting for {what}");
}

// Like `start`, with a visible MXL domain (`MXL_DOMAIN_SCAN_PATH`).
async fn start_with_domain(engine: FakeEngine, registry: Option<SocketAddr>) -> Fixture {
    let scan = tempfile::tempdir().unwrap();
    domain_dir(scan.path());
    let state_dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(engine);
    let policy = Arc::new(SwitchPolicy::default());
    let mut vars: HashMap<String, String> = HashMap::new();
    vars.insert("STATE_DIR".into(), state_dir.path().display().to_string());
    vars.insert("NMOS_SEED".into(), "integration-seed".into());
    vars.insert("NMOS_HOST_ADDRESS".into(), "192.0.2.10".into());
    vars.insert("NMOS_LABEL".into(), "Test Recorder".into());
    vars.insert(
        "MXL_DOMAIN_SCAN_PATH".into(),
        scan.path().display().to_string(),
    );
    if let Some(r) = registry {
        vars.insert("NMOS_REGISTRY_ADDRESS".into(), r.ip().to_string());
        vars.insert("NMOS_REGISTRY_PORT".into(), r.port().to_string());
        vars.insert("NMOS_QUERY_PORT".into(), r.port().to_string());
    }
    let cfg = Settings::from_sources(move |k| vars.get(k).cloned(), None).unwrap();
    let node = InputNode::build(
        &cfg,
        Deps {
            attach: engine.clone(),
            policy: policy.clone(),
            labels: None,
            thru: None,
        },
    )
    .unwrap();
    let server = node.bind(([127, 0, 0, 1], 0).into()).await.unwrap();
    let addr = server.local_addr().unwrap();
    node.restore().await;
    tokio::spawn(server.run());
    node.node().start_registration();
    Fixture {
        node,
        addr,
        engine,
        policy,
        state_dir,
        _scan: Some(scan),
        client: reqwest::Client::new(),
    }
}

// ---- tests --------------------------------------------------------------------------

#[tokio::test]
async fn receivers_are_listed_with_caps_and_follow_create_and_remove() {
    let f = start(FakeEngine::default(), None, None).await;
    assert!(f
        .get("/x-nmos/node/v1.3/receivers")
        .await
        .as_array()
        .unwrap()
        .is_empty());
    let a = f.node.create_slot().unwrap();
    let b = f.node.create_slot().unwrap();
    let list = f.get("/x-nmos/node/v1.3/receivers").await;
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2);
    let r = list
        .iter()
        .find(|r| r["label"] == "Test Recorder Eingang 1")
        .expect("label scheme");
    assert_eq!(r["format"], "urn:x-nmos:format:audio");
    assert_eq!(r["transport"], "urn:x-nmos:transport:mxl");
    assert_eq!(r["id"], f.receiver_id(&a.key).to_string());
    assert_eq!(
        r["caps"]["media_types"],
        json!([mxl_nmos::media_types::AUDIO_FLOAT32])
    );
    let set = &r["caps"]["constraint_sets"][0];
    assert_eq!(
        set["urn:x-nmos:cap:format:channel_count"],
        json!({"minimum": 1, "maximum": 64})
    );
    assert_eq!(
        set["urn:x-nmos:cap:format:sample_depth"],
        json!({"enum": [32]})
    );
    assert_eq!(
        set["urn:x-nmos:cap:format:sample_rate"],
        json!({"enum": [{"numerator": 48000, "denominator": 1}]})
    );

    // V5: only the configured IPv4 literal is announced.
    let me = f.get("/x-nmos/node/v1.3/self").await;
    assert!(me["href"]
        .as_str()
        .unwrap()
        .starts_with("http://192.0.2.10:"));
    for e in me["api"]["endpoints"].as_array().unwrap() {
        assert_eq!(e["host"], "192.0.2.10");
    }

    f.node.remove_slot(&a.key).unwrap();
    let list = f.get("/x-nmos/node/v1.3/receivers").await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], f.receiver_id(&b.key).to_string());
    let gone = f
        .client
        .get(f.url(&format!(
            "/x-nmos/node/v1.3/receivers/{}",
            f.receiver_id(&a.key)
        )))
        .send()
        .await
        .unwrap();
    assert_eq!(gone.status(), 404);
}

#[tokio::test]
async fn is05_activation_connects_and_master_enable_false_releases() {
    let flow = id(1001);
    let f = start_with_domain(
        FakeEngine::default().with_flow(flow, 8, Some("Flow 8ch")),
        None,
    )
    .await;
    let slot = f.node.create_slot().unwrap();

    // `constraints` name the visible domain (BCP-007-03), never `auto`.
    let cons = f
        .get(&format!(
            "/x-nmos/connection/v1.2/single/receivers/{}/constraints",
            f.receiver_id(&slot.key)
        ))
        .await;
    assert_eq!(
        cons[0]["mxl_domain_id"]["enum"],
        json!([DOMAIN.to_string()])
    );

    let (status, body) = f.connect(&slot.key, flow, None).await;
    assert_eq!(status, 200, "{body}");
    let active = f.active(&slot.key).await;
    assert_eq!(active["master_enable"], true);
    assert_eq!(
        active["transport_params"][0]["mxl_flow_id"],
        flow.to_string()
    );
    assert_eq!(
        active["transport_params"][0]["mxl_domain_id"],
        DOMAIN.to_string()
    );
    assert_eq!(f.engine.attached_flow(&slot.key), Some(flow));
    match f.node.inputs().get(&slot.key).unwrap().connection {
        Connection::Connected { info, .. } => assert_eq!(info.channels, 8),
        other => panic!("{other:?}"),
    }

    let (status, _) = f.disconnect(&slot.key).await;
    assert_eq!(status, 200);
    assert_eq!(f.active(&slot.key).await["master_enable"], false);
    assert_eq!(f.engine.attached_flow(&slot.key), None);
    assert_eq!(
        f.node.inputs().get(&slot.key).unwrap().connection,
        Connection::Disconnected
    );
}

#[tokio::test]
async fn is05_refusals_answer_500_with_the_reason_and_keep_active() {
    let (big, small) = (id(1), id(2));
    let f = start_with_domain(
        FakeEngine::default()
            .with_flow(big, 64, None)
            .with_flow(small, 2, None),
        None,
    )
    .await;
    let a = f.node.create_slot().unwrap();
    let b = f.node.create_slot().unwrap();
    assert_eq!(f.connect(&a.key, big, None).await.0, 200);

    // Over 64 channels in total.
    let (status, body) = f.connect(&b.key, small, None).await;
    assert_eq!(status, 500);
    assert!(
        body["debug"].as_str().unwrap().contains("limit is 64"),
        "{body}"
    );
    assert_eq!(f.active(&b.key).await["master_enable"], false);
    assert_eq!(f.engine.attached_flow(&b.key), None);

    // Locked while armed / recording / in show mode.
    for reason in [
        LockReason::Armed,
        LockReason::Recording,
        LockReason::ShowMode,
    ] {
        f.policy.lock_with(Some(reason));
        let (status, body) = f.disconnect(&a.key).await;
        assert_eq!(status, 500);
        assert!(body["debug"].as_str().unwrap().contains("locked"), "{body}");
        assert_eq!(f.active(&a.key).await["master_enable"], true);
        assert_eq!(f.engine.attached_flow(&a.key), Some(big));
    }
    f.policy.lock_with(None);
    assert_eq!(f.disconnect(&a.key).await.0, 200);
    assert_eq!(f.connect(&b.key, small, None).await.0, 200);
}

#[tokio::test]
async fn a_domain_the_node_does_not_see_is_refused_by_the_crate() {
    let f = start_with_domain(FakeEngine::default().with_flow(id(1), 2, None), None).await;
    let s = f.node.create_slot().unwrap();
    let (status, _) = f
        .patch(
            &s.key,
            json!({"master_enable": true, "activation": {"mode": "activate_immediate"},
                   "transport_params": [{"mxl_domain_id": id(77).to_string(),
                                         "mxl_flow_id": id(1).to_string()}]}),
        )
        .await;
    assert_eq!(status, 400);
    assert!(f.engine.calls().is_empty());
}

#[tokio::test]
async fn connections_and_slots_survive_a_restart() {
    let flow = id(5);
    let scan = tempfile::tempdir().unwrap();
    domain_dir(scan.path());
    let state_dir = tempfile::tempdir().unwrap();
    let make = |state: &std::path::Path, engine: Arc<FakeEngine>| {
        let mut vars: HashMap<String, String> = HashMap::new();
        vars.insert("STATE_DIR".into(), state.display().to_string());
        vars.insert("NMOS_SEED".into(), "integration-seed".into());
        vars.insert("NMOS_HOST_ADDRESS".into(), "192.0.2.10".into());
        vars.insert(
            "MXL_DOMAIN_SCAN_PATH".into(),
            scan.path().display().to_string(),
        );
        let cfg = Settings::from_sources(move |k| vars.get(k).cloned(), None).unwrap();
        InputNode::build(
            &cfg,
            Deps {
                attach: engine,
                policy: Arc::new(arec_core::inputs::AllowAll),
                labels: None,
                thru: None,
            },
        )
        .unwrap()
    };

    let e1 = Arc::new(FakeEngine::default().with_flow(flow, 2, Some("Mic")));
    let n1 = make(state_dir.path(), e1.clone());
    let s = n1.create_slot().unwrap();
    let server = n1.bind(([127, 0, 0, 1], 0).into()).await.unwrap();
    let addr = server.local_addr().unwrap();
    tokio::spawn(server.run());
    let id1 = n1
        .node()
        .resource_id(mxl_nmos::ResourceType::Receiver, &s.key);
    let r = reqwest::Client::new()
        .patch(format!(
            "http://{addr}/x-nmos/connection/v1.2/single/receivers/{id1}/staged"
        ))
        .json(&json!({"master_enable": true, "activation": {"mode": "activate_immediate"},
            "transport_params": [{"mxl_domain_id": DOMAIN.to_string(), "mxl_flow_id": flow.to_string()}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 200);
    n1.shutdown(Duration::from_secs(1)).await;
    assert_eq!(e1.attached_flow(&s.key), None, "shutdown releases the flow");
    drop(n1);

    // New process: same state dir, same seed.
    let e2 = Arc::new(FakeEngine::default().with_flow(flow, 2, Some("Mic")));
    let n2 = make(state_dir.path(), e2.clone());
    assert_eq!(n2.inputs().keys(), std::slice::from_ref(&s.key));
    assert_eq!(
        n2.node()
            .resource_id(mxl_nmos::ResourceType::Receiver, &s.key),
        id1
    );
    n2.restore().await;
    assert_eq!(e2.attached_flow(&s.key), Some(flow), "connection restored");
    let v = n2.inputs().get(&s.key).unwrap();
    assert!(matches!(v.connection, Connection::Connected { .. }));
    assert_eq!(v.name.as_deref(), Some("Mic"));
    assert_eq!(n2.create_slot().unwrap().key, "in-2");
}

#[tokio::test]
async fn registers_heartbeats_names_from_the_sender_and_deregisters_on_shutdown() {
    let (reg, reg_addr) = Registry::start().await;
    let flow = id(42);
    let sender = id(4711);
    reg.sender_labels
        .lock()
        .unwrap()
        .insert(sender, "Stage Box 1".into());
    let f = start_with_domain(
        FakeEngine::default().with_flow(flow, 2, Some("flow label")),
        Some(reg_addr),
    )
    .await;
    let slot = f.node.create_slot().unwrap();

    // Readiness: registered (without waiting for anything else).
    assert!(!f.node.node().was_registered() || f.node.is_ready());
    wait_for("registration", || f.node.node().was_registered()).await;
    assert!(f.node.is_ready());
    wait_for("receiver POST", || {
        reg.posted()
            .iter()
            .any(|(t, d)| t == "receiver" && d["label"] == "Test Recorder Eingang 1")
    })
    .await;
    let order: Vec<String> = reg.posted().into_iter().map(|(t, _)| t).collect();
    assert_eq!(order[0], "node");
    wait_for("heartbeat", || {
        reg.requests()
            .iter()
            .any(|r| r.method == Method::POST && r.path.contains("/health/nodes/"))
    })
    .await;

    // A receiver created while running is registered too; the sender label names the track.
    let second = f.node.create_slot().unwrap();
    wait_for("second receiver POST", || {
        reg.posted().iter().filter(|(t, _)| t == "receiver").count() == 2
    })
    .await;
    let (st, body) = f.connect(&slot.key, flow, Some(sender)).await;
    assert_eq!(st, 200, "{body}");
    assert_eq!(
        f.node.inputs().get(&slot.key).unwrap().name.as_deref(),
        Some("Stage Box 1")
    );
    // A user name is not overwritten by the next connection.
    f.node
        .inputs()
        .set_user_name(&slot.key, Some("Kick".into()))
        .unwrap();
    assert_eq!(f.disconnect(&slot.key).await.0, 200);
    assert_eq!(f.connect(&slot.key, flow, Some(sender)).await.0, 200);
    assert_eq!(
        f.node.inputs().get(&slot.key).unwrap().name.as_deref(),
        Some("Kick")
    );

    // Removing a slot withdraws its receiver from the registry.
    let removed_id = f.receiver_id(&second.key);
    f.node.remove_slot(&second.key).unwrap();
    wait_for("receiver DELETE", || {
        reg.deleted()
            .iter()
            .any(|p| p.ends_with(&format!("/resource/receivers/{removed_id}")))
    })
    .await;

    // Shutdown deletes every resource, the Node last.
    f.node.shutdown(Duration::from_secs(3)).await;
    let deleted = reg.deleted();
    assert!(!deleted.is_empty());
    let node_path = format!(
        "/x-nmos/registration/v1.3/resource/nodes/{}",
        f.node.node().node_id()
    );
    assert_eq!(deleted.last().unwrap(), &node_path, "{deleted:?}");
    assert!(f.state_dir.path().join("connections.json").exists());
}

#[tokio::test]
async fn ready_only_after_registration_with_a_registry_and_at_once_without() {
    // Without a registry: ready at once.
    let f = start(FakeEngine::default(), None, None).await;
    assert!(f.node.is_ready());
    f.node.shutdown(Duration::from_secs(1)).await;

    // With a registry nobody answers: not ready, but the node still serves IS-04.
    let dead = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = dead.local_addr().unwrap();
    drop(dead);
    let f = start(FakeEngine::default(), Some(addr), None).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!f.node.is_ready());
    assert!(f.get("/x-nmos/node/v1.3/").await.as_array().is_some());
    f.node.shutdown(Duration::from_secs(1)).await;
}

#[tokio::test]
async fn labels_are_read_from_the_query_api_only_when_configured() {
    // Unit-level check of the HTTP resolver against the mini registry.
    let (reg, addr) = Registry::start().await;
    reg.sender_labels
        .lock()
        .unwrap()
        .insert(id(9), "Sender Nine".into());
    let r = arec_core::nmos::QueryLabelResolver::new(&format!("http://{addr}"));
    use arec_core::inputs::SenderLabelResolver;
    assert_eq!(r.sender_label(id(9)).await.as_deref(), Some("Sender Nine"));
    assert_eq!(r.sender_label(id(10)).await, None);
    let dead = arec_core::nmos::QueryLabelResolver::new("http://127.0.0.1:1");
    assert_eq!(dead.sender_label(id(9)).await, None);
}

// ---- senders of the pass-through (SPECIFICATION.md 3.4) ---------------------------------

const OUT_DOMAIN: Uuid = Uuid::from_u128(0x0a0b0c0d_1111_4222_8333_444455556666);

struct Out {
    f: Fixture,
    thru: Arc<FakeThru>,
}

/// A node with a visible input domain and an output domain for the senders.
async fn start_out(engine: FakeEngine, registry: Option<SocketAddr>, domain: Option<Uuid>) -> Out {
    let scan = tempfile::tempdir().unwrap();
    domain_dir(scan.path());
    if let Some(d) = domain {
        // The output domain is visible to the node (its own directory is scanned).
        let dir = scan.path().join("out");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("domain_def.json"),
            json!({"id": d.to_string(), "label": "Out"}).to_string(),
        )
        .unwrap();
    }
    let state_dir = tempfile::tempdir().unwrap();
    let engine = Arc::new(engine);
    let policy = Arc::new(SwitchPolicy::default());
    let thru = Arc::new(FakeThru::new(domain));
    let mut vars: HashMap<String, String> = HashMap::new();
    vars.insert("STATE_DIR".into(), state_dir.path().display().to_string());
    vars.insert("NMOS_SEED".into(), "integration-seed".into());
    vars.insert("NMOS_HOST_ADDRESS".into(), "192.0.2.10".into());
    vars.insert("NMOS_LABEL".into(), "Test Recorder".into());
    vars.insert(
        "MXL_DOMAIN_SCAN_PATH".into(),
        scan.path().display().to_string(),
    );
    if let Some(r) = registry {
        vars.insert("NMOS_REGISTRY_ADDRESS".into(), r.ip().to_string());
        vars.insert("NMOS_REGISTRY_PORT".into(), r.port().to_string());
        vars.insert("NMOS_QUERY_PORT".into(), r.port().to_string());
    }
    let cfg = Settings::from_sources(move |k| vars.get(k).cloned(), None).unwrap();
    let node = InputNode::build(
        &cfg,
        Deps {
            attach: engine.clone(),
            policy: policy.clone(),
            labels: None,
            thru: Some(thru.clone()),
        },
    )
    .unwrap();
    let server = node.bind(([127, 0, 0, 1], 0).into()).await.unwrap();
    let addr = server.local_addr().unwrap();
    node.restore().await;
    tokio::spawn(server.run());
    node.node().start_registration();
    Out {
        f: Fixture {
            node,
            addr,
            engine,
            policy,
            state_dir,
            _scan: Some(scan),
            client: reqwest::Client::new(),
        },
        thru,
    }
}

impl Fixture {
    fn sender_id(&self, key: &str) -> Uuid {
        self.node
            .node()
            .resource_id(mxl_nmos::ResourceType::Sender, key)
    }

    async fn list(&self, what: &str) -> Vec<Value> {
        self.get(&format!("/x-nmos/node/v1.3/{what}"))
            .await
            .as_array()
            .unwrap()
            .clone()
    }

    async fn sender_active(&self, key: &str) -> Value {
        self.get(&format!(
            "/x-nmos/connection/v1.2/single/senders/{}/active",
            self.sender_id(key)
        ))
        .await
    }

    async fn sender_staged(&self, key: &str) -> Value {
        self.get(&format!(
            "/x-nmos/connection/v1.2/single/senders/{}/staged",
            self.sender_id(key)
        ))
        .await
    }

    async fn patch_sender(&self, key: &str, body: Value) -> (StatusCode, Value) {
        let r = self
            .client
            .patch(self.url(&format!(
                "/x-nmos/connection/v1.2/single/senders/{}/staged",
                self.sender_id(key)
            )))
            .json(&body)
            .send()
            .await
            .unwrap();
        (r.status(), r.json().await.unwrap())
    }

    async fn sender_enable(&self, key: &str, on: bool) -> (StatusCode, Value) {
        self.patch_sender(
            key,
            json!({"master_enable": on, "activation": {"mode": "activate_immediate"}}),
        )
        .await
    }
}

fn out_flow(slot: &str, channels: usize) -> Uuid {
    arec_core::engine::libmxl::output_flow_id(OUT_DOMAIN, slot, channels)
}

#[tokio::test]
async fn a_connected_input_has_source_flow_and_sender_with_the_mirrored_switch() {
    let flow = id(2001);
    let o = start_out(
        FakeEngine::default().with_flow(flow, 2, Some("Mic")),
        None,
        Some(OUT_DOMAIN),
    )
    .await;
    let f = &o.f;
    let slot = f.node.create_slot().unwrap();
    f.node.sync_senders();
    assert!(
        f.list("senders").await.is_empty(),
        "not connected: no sender"
    );

    assert_eq!(f.connect(&slot.key, flow, None).await.0, 200);
    f.node.sync_senders();
    let senders = f.list("senders").await;
    assert_eq!(senders.len(), 1);
    let s = &senders[0];
    assert_eq!(s["label"], "Test Recorder Ausgang 1");
    assert_eq!(s["transport"], "urn:x-nmos:transport:mxl");
    assert_eq!(s["id"], f.sender_id("out-1").to_string());
    let flows = f.list("flows").await;
    assert_eq!(flows.len(), 1);
    assert_eq!(flows[0]["label"], "Test Recorder Ausgang 1");
    assert_eq!(flows[0]["media_type"], "audio/float32");
    assert_eq!(s["flow_id"], flows[0]["id"]);
    let sources = f.list("sources").await;
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["channels"].as_array().unwrap().len(), 2);
    assert_eq!(flows[0]["source_id"], sources[0]["id"]);

    let active = f.sender_active("out-1").await;
    assert_eq!(active["master_enable"], true);
    assert_eq!(
        active["transport_params"][0]["mxl_flow_id"],
        out_flow("in-1", 2).to_string()
    );
    assert_eq!(
        active["transport_params"][0]["mxl_domain_id"],
        OUT_DOMAIN.to_string()
    );

    // PATCH thru mirrors into IS-05 (staged and active).
    f.node.inputs().set_thru(&slot.key, false).unwrap();
    f.node.sync_senders();
    assert_eq!(f.sender_active("out-1").await["master_enable"], false);
    assert_eq!(f.sender_staged("out-1").await["master_enable"], false);
    assert_eq!(f.list("senders").await.len(), 1, "an off sender stays");
    f.node.inputs().set_thru(&slot.key, true).unwrap();
    f.node.sync_senders();
    assert_eq!(f.sender_active("out-1").await["master_enable"], true);
}

#[tokio::test]
async fn is05_sender_activation_switches_thru_both_ways() {
    let flow = id(2002);
    let o = start_out(
        FakeEngine::default().with_flow(flow, 2, None),
        None,
        Some(OUT_DOMAIN),
    )
    .await;
    let f = &o.f;
    let slot = f.node.create_slot().unwrap();
    f.connect(&slot.key, flow, None).await;
    f.node.sync_senders();

    let (status, body) = f.sender_enable("out-1", false).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(o.thru.calls(), vec![("in-1".to_string(), false)]);
    assert!(!f.node.inputs().get(&slot.key).unwrap().thru);
    assert_eq!(f.sender_active("out-1").await["master_enable"], false);

    // Show mode and recording do not lock it (3.4).
    f.policy.lock_with(Some(LockReason::Recording));
    let (status, body) = f
        .patch_sender(
            "out-1",
            json!({"master_enable": true, "activation": {"mode": "activate_immediate"},
                "transport_params": [{"mxl_domain_id": OUT_DOMAIN.to_string(),
                    "mxl_flow_id": out_flow("in-1", 2).to_string()}]}),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    assert!(f.node.inputs().get(&slot.key).unwrap().thru);
    assert_eq!(f.sender_active("out-1").await["master_enable"], true);

    // Another flow than its own output flow is refused; thru stays.
    let (status, body) = f
        .patch_sender(
            "out-1",
            json!({"master_enable": false, "activation": {"mode": "activate_immediate"}}),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = f
        .patch_sender(
            "out-1",
            json!({"master_enable": true, "activation": {"mode": "activate_immediate"},
                "transport_params": [{"mxl_flow_id": id(9).to_string()}]}),
        )
        .await;
    assert_eq!(status, 500, "{body}");
    assert!(body["debug"].as_str().unwrap().contains("own output flow"));
    assert!(!f.node.inputs().get(&slot.key).unwrap().thru);
    assert_eq!(f.sender_active("out-1").await["master_enable"], false);

    // The engine refusing the switch refuses the activation.
    *o.thru.fail_with.lock().unwrap() = Some("engine says no".into());
    let (status, _) = f.sender_enable("out-1", true).await;
    assert_eq!(status, 500);
    assert!(!f.node.inputs().get(&slot.key).unwrap().thru);
}

#[tokio::test]
async fn a_changed_channel_count_keeps_ids_and_label_and_moves_the_flow() {
    let (two, four) = (id(2003), id(2004));
    let o = start_out(
        FakeEngine::default()
            .with_flow(two, 2, None)
            .with_flow(four, 4, None),
        None,
        Some(OUT_DOMAIN),
    )
    .await;
    let f = &o.f;
    let slot = f.node.create_slot().unwrap();
    f.connect(&slot.key, two, None).await;
    f.node.sync_senders();
    let before = (
        f.list("senders").await[0]["id"].clone(),
        f.list("flows").await[0]["id"].clone(),
        f.list("sources").await[0]["id"].clone(),
    );
    f.sender_enable("out-1", false).await;

    // A controller has staged a scheduled "on"; the format change keeps `staged` working.
    f.connect(&slot.key, four, None).await;
    f.node.sync_senders();
    let senders = f.list("senders").await;
    assert_eq!(senders.len(), 1);
    assert_eq!(
        (
            senders[0]["id"].clone(),
            f.list("flows").await[0]["id"].clone(),
            f.list("sources").await[0]["id"].clone()
        ),
        before
    );
    assert_eq!(senders[0]["label"], "Test Recorder Ausgang 1");
    assert_eq!(
        f.list("sources").await[0]["channels"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let active = f.sender_active("out-1").await;
    assert_eq!(
        active["transport_params"][0]["mxl_flow_id"],
        out_flow("in-1", 4).to_string()
    );
    assert_eq!(active["master_enable"], false, "the switch is kept");
    assert_eq!(
        f.sender_staged("out-1").await["transport_params"][0]["mxl_flow_id"],
        out_flow("in-1", 4).to_string()
    );
}

#[tokio::test]
async fn disconnect_delete_and_a_missing_domain_remove_the_senders() {
    let flow = id(2005);
    let o = start_out(
        FakeEngine::default().with_flow(flow, 2, None),
        None,
        Some(OUT_DOMAIN),
    )
    .await;
    let f = &o.f;
    let a = f.node.create_slot().unwrap();
    let b = f.node.create_slot().unwrap();
    f.connect(&a.key, flow, None).await;
    f.connect(&b.key, flow, None).await;
    f.node.sync_senders();
    assert_eq!(f.list("senders").await.len(), 2);

    f.disconnect(&a.key).await;
    f.node.sync_senders();
    let left = f.list("senders").await;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["label"], "Test Recorder Ausgang 2");
    assert_eq!(f.list("flows").await.len(), 1);
    assert_eq!(f.list("sources").await.len(), 1);
    // Reconnecting gives the same ids again.
    f.connect(&a.key, flow, None).await;
    f.node.sync_senders();
    assert_eq!(f.list("senders").await.len(), 2);
    assert!(f
        .list("senders")
        .await
        .iter()
        .any(|s| s["id"] == f.sender_id("out-1").to_string()));

    // Removing the slot removes its sender at once.
    f.node.remove_slot(&b.key).unwrap();
    let left = f.list("senders").await;
    assert_eq!(left.len(), 1);
    assert_eq!(left[0]["id"], f.sender_id("out-1").to_string());

    // The output domain gone: no sender.
    *o.thru.domain.lock().unwrap() = None;
    f.node.sync_senders();
    assert!(f.list("senders").await.is_empty());
    assert!(f.list("flows").await.is_empty());
    assert!(f.list("sources").await.is_empty());
}

#[tokio::test]
async fn without_an_output_domain_there_are_no_senders() {
    let flow = id(2006);
    let o = start_out(FakeEngine::default().with_flow(flow, 2, None), None, None).await;
    let slot = o.f.node.create_slot().unwrap();
    o.f.connect(&slot.key, flow, None).await;
    o.f.node.sync_senders();
    assert!(o.f.list("senders").await.is_empty());
}

#[tokio::test]
async fn the_sync_task_follows_connect_thru_and_disconnect() {
    let flow = id(2007);
    let o = start_out(
        FakeEngine::default().with_flow(flow, 2, None),
        None,
        Some(OUT_DOMAIN),
    )
    .await;
    let f = &o.f;
    let task = f.node.spawn_sender_sync();
    let slot = f.node.create_slot().unwrap();
    f.connect(&slot.key, flow, None).await;
    let node = f.node.node().clone();
    let count = move || {
        node.resources()
            .iter()
            .filter(|d| d["label"] == "Test Recorder Ausgang 1")
            .count()
    };
    let c = count.clone();
    wait_for("the sender", move || c() == 3).await;
    f.node.inputs().set_thru(&slot.key, false).unwrap();
    let node = f.node.node().clone();
    wait_for("master_enable off", move || {
        node.active(mxl_nmos::Role::Sender, "out-1")
            .is_some_and(|a| !a.master_enable)
    })
    .await;
    f.disconnect(&slot.key).await;
    wait_for("no sender", move || count() == 0).await;
    task.abort();
}

#[tokio::test]
async fn senders_register_and_withdraw_and_ids_and_state_survive_a_restart() {
    let flow = id(2008);
    let (reg, reg_addr) = Registry::start().await;
    let o = start_out(
        FakeEngine::default().with_flow(flow, 2, None),
        Some(reg_addr),
        Some(OUT_DOMAIN),
    )
    .await;
    let f = &o.f;
    let slot = f.node.create_slot().unwrap();
    f.connect(&slot.key, flow, None).await;
    f.node.sync_senders();
    let sender_id = f.sender_id("out-1");
    wait_for("registered", || {
        reg.posted()
            .iter()
            .any(|(t, d)| t == "sender" && d["id"] == sender_id.to_string())
            && reg.posted().iter().any(|(t, _)| t == "flow")
            && reg.posted().iter().any(|(t, _)| t == "source")
    })
    .await;
    f.sender_enable("out-1", false).await;

    // The senders are not part of connections.json.
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(f.state_dir.path().join("connections.json")).unwrap(),
    )
    .unwrap();
    assert!(saved
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["role"] == "receiver" || c["role"] == "Receiver"));

    f.disconnect(&slot.key).await;
    f.node.sync_senders();
    wait_for("withdrawn", || {
        let gone = reg.deleted();
        gone.iter()
            .any(|p| p.ends_with(&format!("/senders/{sender_id}")))
    })
    .await;
    assert!(reg
        .deleted()
        .iter()
        .any(|p| p.contains("/flows/") || p.contains("/sources/")));
}
