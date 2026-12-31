//! Black-box tests of the binary: --version, exit codes, SIGTERM.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn bin() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_arec"));
    c.env_clear().stdout(Stdio::null()).stderr(Stdio::piped());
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
