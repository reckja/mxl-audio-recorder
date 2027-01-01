//! The whole recorder against the real libmxl, as a black box: the binary runs with a
//! temporary MXL domain that carries an 8-channel sine flow. An input is created over the
//! REST API, connected with an IS-05 staged PATCH, armed, recorded, and the WAV files are
//! compared sample by sample. Then SIGTERM during a take (files must be complete, exit 143)
//! and a restart (the connection and the armed state come back).
//!
//! Runs only when `MXL_LIB_PATH` names the directory of `libmxl.so.1`; otherwise it is
//! skipped with a note (CI has no libmxl). Run it with `LD_LIBRARY_PATH` set to the same
//! directory, for example
//! `MXL_LIB_PATH=/path/to/mxl/lib LD_LIBRARY_PATH=/path/to/mxl/lib cargo test -p arec --test e2e_mxl`.
//! The flow writer follows `tests/engine_mxl.rs` of `arec-core`.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use arec_core::engine::libmxl;
use arec_core::engine::source::{index_at, time_of, Clock, TaiClock};
use mxl::MxlInstance;
use serde_json::{json, Value};
use uuid::Uuid;

const CHANNELS: usize = 8;
const BLOCK: u64 = 480;

/// Channel c: 1 kHz sine with amplitude 0.1 x (c + 1); depends on the index only.
fn sample(channel: usize, index: u64) -> f32 {
    let phase = (index % 48) as f64 / 48_000.0;
    (0.1 * (channel as f64 + 1.0) * (2.0 * std::f64::consts::PI * 1_000.0 * phase).sin()) as f32
}

fn lib_dir() -> Option<PathBuf> {
    match std::env::var_os("MXL_LIB_PATH") {
        Some(p) if !p.is_empty() => Some(PathBuf::from(p)),
        _ => {
            eprintln!("e2e_mxl: MXL_LIB_PATH not set, skipping the libmxl test");
            None
        }
    }
}

struct Flow {
    root: tempfile::TempDir,
    domain_id: Uuid,
    stop: Arc<AtomicBool>,
    producer: Option<std::thread::JoinHandle<()>>,
    flow_id: Uuid,
}

impl Flow {
    fn finish(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(p) = self.producer.take() {
            p.join().unwrap();
        }
    }
}

fn start_flow(lib: &Path) -> Flow {
    let api = libmxl::load(Some(lib)).expect("load libmxl");
    let root = tempfile::tempdir().unwrap();
    let domain_dir = root.path().join("domain");
    std::fs::create_dir_all(&domain_dir).unwrap();
    let domain_id = Uuid::new_v4();
    std::fs::write(
        domain_dir.join("domain_def.json"),
        json!({"id": domain_id.to_string(), "label": "test", "description": "arec e2e", "tags": {}})
            .to_string(),
    )
    .unwrap();
    std::fs::write(
        domain_dir.join("options.json"),
        json!({"urn:x-mxl:option:history_duration/v1.0": 200_000_000u64}).to_string(),
    )
    .unwrap();
    let flow_id = Uuid::new_v4();
    let def = json!({
        "id": flow_id.to_string(),
        "source_id": Uuid::new_v4().to_string(),
        "device_id": Uuid::new_v4().to_string(),
        "label": "Test sine",
        "description": "arec e2e test",
        "format": "urn:x-nmos:format:audio",
        "tags": {"urn:x-nmos:tag:grouphint/v1.0": ["Test sine:Audio"]},
        "version": "0:0",
        "parents": [],
        "media_type": "audio/float32",
        "sample_rate": {"numerator": 48000, "denominator": 1},
        "channel_count": CHANNELS,
        "bit_depth": 32
    });
    let instance = MxlInstance::new(api.clone(), &domain_dir.display().to_string(), "").unwrap();
    let (flow_writer, _info, _created) = instance
        .create_flow_writer(&def.to_string(), None)
        .expect("create flow writer");
    let writer = flow_writer.to_samples_writer().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let producer = std::thread::spawn(move || {
        // Keep the instance (and the api) alive as long as the writer runs.
        let _keep = (&instance, &api);
        let clock = TaiClock;
        let mut n = index_at(clock.now_ns()) / BLOCK + 1;
        while !stop2.load(Ordering::Relaxed) {
            let head = n * BLOCK;
            clock.sleep_until_ns(time_of(head));
            let mut access = writer.open_samples(head - 1, BLOCK as usize).expect("open");
            for c in 0..CHANNELS {
                let (a, b) = access.channel_data_mut(c).unwrap();
                for (i, dst) in (head - BLOCK..).zip(
                    a.as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .chain(b.as_chunks_mut::<4>().0.iter_mut()),
                ) {
                    *dst = sample(c, i).to_le_bytes();
                }
            }
            access.commit().expect("commit");
            n += 1;
        }
    });
    Flow {
        root,
        domain_id,
        stop,
        producer: Some(producer),
        flow_id,
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn http(port: u16, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let body = body.map(Value::to_string).unwrap_or_default();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let code = out.split_whitespace().nth(1).unwrap().parse().unwrap();
    let text = out.split_once("\r\n\r\n").map_or("", |(_, b)| b);
    (code, serde_json::from_str(text).unwrap_or(Value::Null))
}

fn http_text(port: u16, path: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

fn wait_for(what: &str, mut check: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while Instant::now() < end {
        if check() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("timeout waiting for {what}");
}

struct Recorder {
    child: Child,
    web: u16,
    nmos: u16,
}

struct Dirs {
    state: tempfile::TempDir,
    library: tempfile::TempDir,
}

fn start(lib: &Path, scan: &Path, dirs: &Dirs) -> Recorder {
    let (web, nmos) = (free_port(), free_port());
    let mut child = Command::new(env!("CARGO_BIN_EXE_arec"))
        .env_clear()
        .env("MXL_LIB_PATH", lib)
        .env("LD_LIBRARY_PATH", lib)
        .env("MXL_DOMAIN_SCAN_PATH", scan)
        .env("STATE_DIR", dirs.state.path())
        .env("LIBRARY_DIR", dirs.library.path())
        .env("WEB_PORT", web.to_string())
        .env("NMOS_PORT", nmos.to_string())
        .env("NMOS_HOST_ADDRESS", "192.0.2.10")
        .env("NMOS_SEED", "e2e-seed")
        .env("SHUTDOWN_TIMEOUT_S", "8")
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    wait_for("ready", || {
        assert!(child.try_wait().unwrap().is_none(), "process exited early");
        TcpStream::connect(("127.0.0.1", web)).is_ok()
            && http_text(web, "/readyz").starts_with("HTTP/1.1 200")
    });
    Recorder { child, web, nmos }
}

impl Recorder {
    fn stop(&mut self) -> Option<i32> {
        Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .unwrap();
        let end = Instant::now() + Duration::from_secs(12);
        loop {
            if let Some(s) = self.child.try_wait().unwrap() {
                return s.code();
            }
            if Instant::now() > end {
                let _ = self.child.kill();
                panic!("did not stop after SIGTERM");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn input(&self) -> Value {
        http(self.web, "GET", "/api/v1/inputs/in-1", None).1
    }
}

fn check_take(dir: &Path, take: &Value, min_frames: u64) {
    assert_eq!(take["complete"], true, "{take}");
    let start = take["startIndex"].as_u64().unwrap();
    let files = take["files"].as_array().unwrap();
    assert_eq!(files.len(), CHANNELS, "{take}");
    for f in files {
        let ch = f["channel"].as_u64().unwrap() as usize - 1;
        let path = dir
            .join(take["id"].as_str().unwrap())
            .join(f["file"].as_str().unwrap());
        let reader = hound::WavReader::open(&path).unwrap();
        let data: Vec<f32> = reader.into_samples::<f32>().map(|s| s.unwrap()).collect();
        assert!(data.len() as u64 >= min_frames, "{} frames", data.len());
        assert_eq!(data.len() as u64, f["frames"].as_u64().unwrap());
        // Sample-exact on the platform timeline, no gaps.
        for (k, v) in data.iter().enumerate() {
            assert_eq!(*v, sample(ch, start + k as u64), "channel {ch} frame {k}");
        }
    }
}

#[test]
fn record_over_the_api_sigterm_closes_the_take_and_a_restart_restores_everything() {
    let Some(lib) = lib_dir() else { return };
    let mut flow = start_flow(&lib);
    let dirs = Dirs {
        state: tempfile::tempdir().unwrap(),
        library: tempfile::tempdir().unwrap(),
    };
    let scan = flow.root.path().to_path_buf();
    let mut rec = start(&lib, &scan, &dirs);

    // Create an input and connect it with IS-05 (staged, activate immediately).
    let (st, input) = http(rec.web, "POST", "/api/v1/inputs", None);
    assert_eq!(st, 201, "{input}");
    assert_eq!(input["id"], "in-1");
    let receiver = input["nmosId"].as_str().unwrap().to_string();
    let (st, v) = http(
        rec.nmos,
        "PATCH",
        &format!("/x-nmos/connection/v1.2/single/receivers/{receiver}/staged"),
        Some(&json!({
            "master_enable": true,
            "activation": {"mode": "activate_immediate"},
            "transport_params": [{
                "mxl_domain_id": flow.domain_id.to_string(),
                "mxl_flow_id": flow.flow_id.to_string()
            }]
        })),
    );
    assert_eq!(st, 200, "{v}");
    wait_for("connected with signal", || {
        rec.input()["connection"]["state"] == "connected"
    });
    let v = rec.input();
    assert_eq!(
        (v["channels"].as_u64(), v["format"].as_str()),
        (Some(8), Some("7.1"))
    );
    assert_eq!(v["name"], "Test sine");
    wait_for("a level", || {
        rec.input()["level"]["peakDb"]
            .as_f64()
            .is_some_and(|p| p > -30.0)
    });

    // Arm, record about 1.5 s, stop, compare.
    assert_eq!(
        http(
            rec.web,
            "PATCH",
            "/api/v1/inputs/in-1",
            Some(&json!({"armed": true}))
        )
        .0,
        200
    );
    let (st, v) = http(
        rec.web,
        "POST",
        "/api/v1/transport/record",
        Some(&json!({"id": "e2e-1", "name": "E2E"})),
    );
    assert_eq!(st, 201, "{v}");
    std::thread::sleep(Duration::from_millis(1500));
    let (st, v) = http(rec.web, "POST", "/api/v1/transport/stop", Some(&json!({})));
    assert_eq!(st, 200, "{v}");
    check_take(dirs.library.path(), &v["take"], 48_000);
    let (_, l) = http(rec.web, "GET", "/api/v1/takes", None);
    assert_eq!(l["takes"].as_array().unwrap().len(), 1);
    let metrics = http_text(rec.web, "/metrics");
    assert!(
        metrics.contains("mxl_recorder_connected_channels 8"),
        "{metrics}"
    );
    assert!(
        metrics.contains("mxl_recorder_gap_frames_total{input=\"in-1\"} 0"),
        "{metrics}"
    );
    // The connection is locked while armed: changing it over IS-05 is refused.
    let (st, v) = http(
        rec.nmos,
        "PATCH",
        &format!("/x-nmos/connection/v1.2/single/receivers/{receiver}/staged"),
        Some(&json!({"master_enable": false, "activation": {"mode": "activate_immediate"}})),
    );
    assert_eq!(st, 500, "{v}");
    assert!(
        v["debug"].as_str().unwrap_or_default().contains("armed"),
        "{v}"
    );

    // SIGTERM in the middle of a take: files complete, exit 143.
    let (st, _) = http(
        rec.web,
        "POST",
        "/api/v1/transport/record",
        Some(&json!({"id": "e2e-2"})),
    );
    assert_eq!(st, 201);
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(rec.stop(), Some(143));
    let manifest: Value = serde_json::from_slice(
        &std::fs::read(dirs.library.path().join("e2e-2").join("take.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["complete"], true);
    let wav =
        hound::WavReader::open(dirs.library.path().join("e2e-2").join("in-1_01.wav")).unwrap();
    assert!(wav.len() > 20_000, "{} frames", wav.len());

    // Restart: input, name, armed state and the connection are back.
    let mut rec = start(&lib, &scan, &dirs);
    wait_for("connection restored", || {
        rec.input()["connection"]["state"] == "connected"
    });
    let v = rec.input();
    assert_eq!(v["armed"], true);
    assert_eq!(v["channels"], 8);
    assert_eq!(v["connection"]["flowId"], flow.flow_id.to_string());
    let (_, l) = http(rec.web, "GET", "/api/v1/takes", None);
    assert_eq!(l["takes"].as_array().unwrap().len(), 2);
    // ... and it records again.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        http(
            rec.web,
            "POST",
            "/api/v1/transport/record",
            Some(&json!({"id": "e2e-3"}))
        )
        .0,
        201
    );
    std::thread::sleep(Duration::from_millis(800));
    let (st, v) = http(rec.web, "POST", "/api/v1/transport/stop", Some(&json!({})));
    assert_eq!(st, 200, "{v}");
    check_take(dirs.library.path(), &v["take"], 20_000);
    assert_eq!(rec.stop(), Some(143));
    flow.finish();
}
