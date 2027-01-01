//! Black-box tests of the binary: --version, exit codes, SIGTERM.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn state_dir() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::OnceLock;
    static ROOT: OnceLock<tempfile::TempDir> = OnceLock::new();
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = ROOT
        .get_or_init(|| tempfile::tempdir().unwrap())
        .path()
        .join(N.fetch_add(1, Ordering::SeqCst).to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The binary with an empty environment, its own STATE_DIR and a free NMOS port
/// (tests run in parallel; the defaults would collide).
fn bin() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_arec"));
    c.env_clear().stdout(Stdio::null()).stderr(Stdio::piped());
    c.env("STATE_DIR", state_dir());
    // The default `/data/library` does not exist (or is not writable) on a developer or
    // CI machine, and `/readyz` needs a writable library.
    c.env("LIBRARY_DIR", state_dir());
    c.env("NMOS_PORT", free_port().to_string());
    // The tests run without libmxl (CI has none): the engine is switched off, which is
    // not a readiness condition (SPECIFICATION 12.1).
    c.env("MXL_LIB_PATH", "off");
    c
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn http_get(port: u16, path: &str) -> Option<String> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

/// One request with an optional JSON body; returns status code and body text.
fn http(port: u16, method: &str, path: &str, body: Option<&str>) -> Option<(u16, String)> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let body = body.unwrap_or("");
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    let code = out.split_whitespace().nth(1)?.parse().ok()?;
    let text = out.split_once("\r\n\r\n").map(|(_, b)| b.to_string())?;
    Some((code, text))
}

fn json(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, serde_json::Value) {
    let (code, text) = http(port, method, path, body).expect("request failed");
    (code, serde_json::from_str(&text).unwrap_or_default())
}

fn sigterm(child: &Child) {
    Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
}

fn wait_exit(child: &mut Child) -> Option<i32> {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s.code();
        }
        if Instant::now() > end {
            let _ = child.kill();
            panic!("did not stop after SIGTERM");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn wait_ready(port: u16, child: &mut Child) {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if let Some(r) = http_get(port, "/readyz") {
            if r.starts_with("HTTP/1.1 200") {
                return;
            }
        }
        assert!(child.try_wait().unwrap().is_none(), "process exited early");
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("not ready in time");
}

#[test]
fn version_matches_cargo_toml() {
    let out = bin().arg("--version").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let _ = out;
    let o = Command::new(env!("CARGO_BIN_EXE_arec"))
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(o.stdout).unwrap().trim(),
        format!("arec {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn invalid_config_exits_78() {
    let out = bin().env("WEB_PORT", "notaport").output().unwrap();
    assert_eq!(out.status.code(), Some(78));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("WEB_PORT"), "{err}");
}

#[test]
fn bind_failure_exits_75() {
    let l = TcpListener::bind("0.0.0.0:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let out = bin().env("WEB_PORT", port.to_string()).output().unwrap();
    assert_eq!(out.status.code(), Some(75));
}

#[test]
fn sigterm_exits_143_and_serves_probes() {
    let port = free_port();
    let mut child = bin().env("WEB_PORT", port.to_string()).spawn().unwrap();
    wait_ready(port, &mut child);
    let m = http_get(port, "/metrics").unwrap();
    assert!(m.contains("mxl_recorder_build_info"));
    assert!(http_get(port, "/livez")
        .unwrap()
        .starts_with("HTTP/1.1 200"));

    let st = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(st.success());
    let end = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if Instant::now() > end {
            let _ = child.kill();
            panic!("did not stop after SIGTERM");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(status.code(), Some(143));
}

#[test]
fn invalid_nmos_host_address_exits_78() {
    for v in ["node.example.com", "0.0.0.0", "127.0.0.1"] {
        let out = bin().env("NMOS_HOST_ADDRESS", v).output().unwrap();
        assert_eq!(out.status.code(), Some(78), "{v}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("NMOS_HOST_ADDRESS"), "{err}");
    }
}

#[test]
fn nmos_bind_failure_exits_75() {
    let l = TcpListener::bind("0.0.0.0:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let out = bin()
        .env("WEB_PORT", free_port().to_string())
        .env("NMOS_PORT", port.to_string())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(75));
    assert!(String::from_utf8_lossy(&out.stderr).contains(&port.to_string()));
}

#[test]
fn readyz_waits_for_the_registry_but_livez_does_not() {
    let port = free_port();
    // A registry that nobody listens on: the node never registers.
    let mut child = bin()
        .env("WEB_PORT", port.to_string())
        .env("NMOS_HOST_ADDRESS", "192.0.2.10")
        .env("NMOS_REGISTRY_ADDRESS", "127.0.0.1")
        .env("NMOS_REGISTRY_PORT", free_port().to_string())
        .env("SHUTDOWN_TIMEOUT_S", "2")
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while http_get(port, "/livez").is_none() {
        assert!(Instant::now() < end, "web port did not come up");
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(500));
    assert!(http_get(port, "/livez")
        .unwrap()
        .starts_with("HTTP/1.1 200"));
    assert!(http_get(port, "/readyz")
        .unwrap()
        .starts_with("HTTP/1.1 503"));
    Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    let t = Instant::now();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(143));
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
}

#[test]
fn a_restart_restores_inputs_names_and_armed_state() {
    let state = state_dir();
    let library = state_dir();
    let start = |port: u16| {
        bin()
            .env("STATE_DIR", &state)
            .env("LIBRARY_DIR", &library)
            .env("WEB_PORT", port.to_string())
            .spawn()
            .unwrap()
    };
    let port = free_port();
    let mut first = start(port);
    wait_ready(port, &mut first);
    assert_eq!(json(port, "POST", "/api/v1/inputs", None).0, 201);
    assert_eq!(json(port, "POST", "/api/v1/inputs", None).0, 201);
    let (st, v) = json(
        port,
        "PATCH",
        "/api/v1/inputs/in-1",
        Some(r#"{"name":"Publikum","armed":true}"#),
    );
    assert_eq!(st, 200, "{v}");
    assert_eq!(json(port, "DELETE", "/api/v1/inputs/in-2", None).0, 204);
    // Armed and not connected: the recorder says so and records nothing.
    let (_, v) = json(port, "GET", "/api/v1/state", None);
    assert_eq!(v["status"]["armedUnconnected"], 1);
    sigterm(&first);
    assert_eq!(wait_exit(&mut first), Some(143));

    let port = free_port();
    let mut second = start(port);
    wait_ready(port, &mut second);
    let (_, v) = json(port, "GET", "/api/v1/inputs", None);
    let inputs = v["inputs"].as_array().unwrap();
    assert_eq!(inputs.len(), 1, "{v}");
    assert_eq!(inputs[0]["id"], "in-1");
    assert_eq!(inputs[0]["name"], "Publikum");
    assert_eq!(inputs[0]["nameUser"], true);
    assert_eq!(inputs[0]["armed"], true);
    // The key counter went on.
    let (_, v) = json(port, "POST", "/api/v1/inputs", None);
    assert_eq!(v["id"], "in-3");
    sigterm(&second);
    assert_eq!(wait_exit(&mut second), Some(143));
}

#[test]
fn without_libmxl_the_service_runs_and_says_why() {
    let port = free_port();
    let mut child = bin()
        .env("WEB_PORT", port.to_string())
        .env("MXL_LIB_PATH", "/nonexistent/mxl/lib")
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while http_get(port, "/livez").is_none() {
        assert!(Instant::now() < end, "web port did not come up");
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(400));
    assert!(http_get(port, "/livez")
        .unwrap()
        .starts_with("HTTP/1.1 200"));
    let ready = http_get(port, "/readyz").unwrap();
    assert!(ready.starts_with("HTTP/1.1 503"), "{ready}");
    assert!(ready.contains("libmxl"), "{ready}");
    let (_, v) = json(port, "GET", "/api/v1/state", None);
    assert_eq!(v["engine"]["available"], false);
    assert!(v["engine"]["error"].as_str().unwrap().contains("libmxl"));
    // Inputs can still be managed, but nothing can be recorded.
    assert_eq!(json(port, "POST", "/api/v1/inputs", None).0, 201);
    let (st, v) = json(port, "POST", "/api/v1/transport/record", Some("{}"));
    assert_eq!(st, 503, "{v}");
    assert_eq!(v["error"]["code"], "engine_unavailable");
    let m = http_get(port, "/metrics").unwrap();
    assert!(m.contains("mxl_recorder_engine_available 0"), "{m}");
    sigterm(&child);
    assert_eq!(wait_exit(&mut child), Some(143));
}

// ---- monitoring: the built-in MediaMTX (SPECIFICATION 8.1.2) -------------------------------

fn free_udp_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// A stand-in for the MediaMTX program: writes its pid and its configuration path, then waits.
fn fake_mediamtx(dir: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("fake-mediamtx");
    std::fs::write(
        &p,
        format!(
            "#!/bin/sh\necho $$ > {d}/pid\necho \"$1\" > {d}/config-arg\nexec sleep 60\n",
            d = dir.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

#[test]
fn a_taken_port_of_the_built_in_mediamtx_exits_75() {
    let dir = state_dir();
    let bin_path = fake_mediamtx(&dir);
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let taken = l.local_addr().unwrap().port();
    let out = bin()
        .env("STATE_DIR", &dir)
        .env("WEB_PORT", free_port().to_string())
        .env("MEDIAMTX_BIN", &bin_path)
        .env("MEDIAMTX_RTSP_PORT", taken.to_string())
        .env("MEDIAMTX_WHEP_PORT", free_port().to_string())
        .env("MEDIAMTX_ICE_UDP_PORT", free_udp_port().to_string())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(75));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("MEDIAMTX_RTSP_PORT"), "{err}");
    assert!(!dir.join("pid").exists(), "the program was not started");
}

#[test]
fn the_built_in_mediamtx_runs_as_a_child_and_ends_with_sigterm() {
    let dir = state_dir();
    let bin_path = fake_mediamtx(&dir);
    let port = free_port();
    let mut child = bin()
        .env("STATE_DIR", &dir)
        .env("WEB_PORT", port.to_string())
        .env("MEDIAMTX_BIN", &bin_path)
        .env("MEDIAMTX_RTSP_PORT", free_port().to_string())
        .env("MEDIAMTX_WHEP_PORT", free_port().to_string())
        .env("MEDIAMTX_ICE_UDP_PORT", free_udp_port().to_string())
        .spawn()
        .unwrap();
    wait_ready(port, &mut child);
    let end = Instant::now() + Duration::from_secs(10);
    while !dir.join("pid").exists() || !dir.join("config-arg").exists() {
        assert!(Instant::now() < end, "the child did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    let pid: i32 = std::fs::read_to_string(dir.join("pid"))
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(alive(pid));
    let arg = std::fs::read_to_string(dir.join("config-arg")).unwrap();
    assert_eq!(arg.trim(), dir.join("mediamtx.yml").display().to_string());
    let yml = std::fs::read_to_string(dir.join("mediamtx.yml")).unwrap();
    assert!(yml.contains("'~^stack/audio-recorder/':"), "{yml}");
    let (st, v) = json(port, "GET", "/api/v1/monitor", None);
    assert_eq!(st, 200);
    assert_eq!(v["mediamtx"]["builtin"], true);
    assert_eq!(v["available"], true);
    assert!(http_get(port, "/metrics")
        .unwrap()
        .contains("mxl_recorder_mediamtx_running 1\n"));

    sigterm(&child);
    assert_eq!(wait_exit(&mut child), Some(143));
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        !alive(pid),
        "the MediaMTX child is stopped with the recorder"
    );
}

#[test]
fn without_the_program_the_recorder_starts_and_says_listening_is_not_available() {
    let port = free_port();
    let mut child = bin()
        .env("WEB_PORT", port.to_string())
        .env("MEDIAMTX_BIN", "/nonexistent/mediamtx")
        .spawn()
        .unwrap();
    wait_ready(port, &mut child);
    let (st, v) = json(port, "GET", "/api/v1/monitor", None);
    assert_eq!(st, 200);
    assert_eq!(v["available"], false);
    assert_eq!(v["mediamtx"]["running"], false);
    sigterm(&child);
    assert_eq!(wait_exit(&mut child), Some(143));
}

#[test]
fn invalid_preview_settings_exit_78() {
    for (k, v) in [
        ("PREVIEW_PUBLISH_URL", "http://192.0.2.5:8554"),
        ("PREVIEW_WHEP_URL", "rtsp://192.0.2.5"),
        ("MEDIAMTX_API_URL", "192.0.2.5:9997"),
        ("PREVIEW_PATH_PREFIX", "Stack Audio"),
    ] {
        let out = bin().env(k, v).output().unwrap();
        assert_eq!(out.status.code(), Some(78), "{k}");
        assert!(String::from_utf8_lossy(&out.stderr).contains(k));
    }
}

const TOKEN: &str = "cli-test-token-0123456789";

#[test]
fn invalid_api_token_exits_78_without_printing_it() {
    for bad in [
        "too-short",
        "has a space but is long enough",
        "ümlaut-ümlaut-ümlaut",
    ] {
        let out = bin().env("API_TOKEN", bad).output().unwrap();
        assert_eq!(out.status.code(), Some(78), "{bad}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("API_TOKEN"), "{err}");
        assert!(!err.contains(bad), "{err}");
    }
}

#[test]
fn without_api_token_the_api_is_open_and_the_start_warns() {
    let port = free_port();
    let mut child = bin().env("WEB_PORT", port.to_string()).spawn().unwrap();
    wait_ready(port, &mut child);
    assert_eq!(json(port, "GET", "/api/v1/version", None).0, 200);
    sigterm(&child);
    let out = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("API_TOKEN is not set"), "{err}");
}

#[test]
fn with_api_token_the_api_is_closed_and_the_token_is_not_logged() {
    let port = free_port();
    let mut child = bin()
        .env("WEB_PORT", port.to_string())
        .env("API_TOKEN", TOKEN)
        .spawn()
        .unwrap();
    wait_ready(port, &mut child);
    let (code, v) = json(port, "GET", "/api/v1/version", None);
    assert_eq!(code, 401);
    assert_eq!(v["error"]["code"], "unauthorized");
    assert_eq!(json(port, "POST", "/api/v1/inputs", Some("{}")).0, 401);
    // The probes stay open.
    assert!(http_get(port, "/livez")
        .unwrap()
        .starts_with("HTTP/1.1 200"));
    sigterm(&child);
    let out = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("API authentication is on"), "{err}");
    assert!(!err.contains(TOKEN), "{err}");
}
