//! The built-in MediaMTX (SPECIFICATION.md 8.1.2): without `PREVIEW_PUBLISH_URL` the recorder
//! runs its own MediaMTX as a supervised child process on its own port block (RTSP on
//! 127.0.0.1, WHEP on 127.0.0.1, ICE UDP; API off), restarted with backoff.
//!
//! Origin: adapted from aPlay (`src/preview/mediamtx.rs` of `reckja/mxl-audio-player`, MIT),
//! which took it from the MXL Audio Mixer (MIT, Copyright (c) 2026 Adrian Hilber). Changes:
//! `Settings` instead of aPlay's `Config`, WHEP bound to loopback (the recorder proxies it on
//! its web port), the reader counts of the API left out, a missing binary is a state and not
//! an error, and the tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

use crate::config::Settings;

/// The MediaMTX configuration of the built-in instance: only the recorder's paths
/// (`<PREVIEW_PATH_PREFIX>/...`); publishing only from this host (the encoders over RTSP on
/// 127.0.0.1), reading (WHEP) only through the recorder's proxy on loopback.
pub fn render(settings: &Settings) -> String {
    let paths = settings.preview_path_prefix.replace('.', "\\.");
    let hosts = settings
        .nmos_host_address
        .as_ref()
        .map(|a| format!("[\"{a}\"]"))
        .unwrap_or_else(|| "[]".into());
    format!(
        "logLevel: warn\n\
         api: false\n\
         metrics: false\n\
         pprof: false\n\
         playback: false\n\
         rtsp: true\n\
         rtspAddress: 127.0.0.1:{rtsp}\n\
         rtspTransports: [tcp]\n\
         rtmp: false\n\
         hls: false\n\
         srt: false\n\
         moq: false\n\
         webrtc: true\n\
         webrtcAddress: 127.0.0.1:{whep}\n\
         webrtcAllowOrigins: [\"*\"]\n\
         webrtcLocalUDPAddress: :{ice}\n\
         webrtcLocalTCPAddress: \"\"\n\
         webrtcAdditionalHosts: {hosts}\n\
         webrtcICEServers2: []\n\
         authMethod: internal\n\
         authInternalUsers:\n\
         - user: any\n  ips: [\"127.0.0.1\", \"::1\"]\n  permissions:\n  - action: publish\n  - action: read\n\
         - user: any\n  permissions:\n  - action: read\n\
         pathDefaults:\n  source: publisher\n\
         paths:\n  '~^{paths}/':\n",
        rtsp = settings.mediamtx_rtsp_port,
        whep = settings.mediamtx_whep_port,
        ice = settings.mediamtx_ice_udp_port,
    )
}

/// The child's state, for the status and the metrics.
#[derive(Default)]
pub struct Child {
    pub running: AtomicBool,
    pub pid: AtomicU32,
    pub restarts: AtomicU64,
    last_exit: Mutex<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChildStatus {
    pub running: bool,
    pub restarts: u64,
    /// How the process ended last, or why it did not start; empty before that.
    pub last_exit: String,
}

impl Child {
    pub fn status(&self) -> ChildStatus {
        ChildStatus {
            running: self.running.load(Ordering::Relaxed),
            restarts: self.restarts.load(Ordering::Relaxed),
            last_exit: self.last_exit.lock().map(|s| s.clone()).unwrap_or_default(),
        }
    }

    fn set_exit(&self, text: String) {
        if let Ok(mut s) = self.last_exit.lock() {
            *s = text;
        }
    }
}

/// `bin` as a path of an executable file: a name is looked up in `PATH`.
pub fn find_binary(bin: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let is_exec = |p: &Path| {
        p.metadata()
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    };
    if bin.contains('/') {
        let p = PathBuf::from(bin);
        return is_exec(&p).then_some(p);
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(bin))
        .find(|p| is_exec(p))
}

/// Check that the built-in MediaMTX's ports are free (a bind failure exits 75). Returns the
/// message of the first port that is taken.
pub fn check_ports(settings: &Settings) -> Result<(), String> {
    let tcp = [
        ("MEDIAMTX_RTSP_PORT", settings.mediamtx_rtsp_port),
        ("MEDIAMTX_WHEP_PORT", settings.mediamtx_whep_port),
    ];
    for (name, port) in tcp {
        std::net::TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| format!("cannot bind {name} {port}: {e}"))?;
    }
    std::net::UdpSocket::bind(("0.0.0.0", settings.mediamtx_ice_udp_port)).map_err(|e| {
        format!(
            "cannot bind MEDIAMTX_ICE_UDP_PORT {}: {e}",
            settings.mediamtx_ice_udp_port
        )
    })?;
    Ok(())
}

fn write_if_changed(path: &Path, text: &str) -> Result<(), String> {
    if std::fs::read_to_string(path).is_ok_and(|t| t == text) {
        return Ok(());
    }
    crate::state::write_atomic(path, text.as_bytes())
}

/// Backoff after an exit: 1 s, then doubling up to 30 s.
pub fn next_backoff(current: Duration) -> Duration {
    (current * 2).min(Duration::from_secs(30))
}

/// Run the built-in MediaMTX until `stop` turns true: restart it when it exits, after 1 s,
/// then 2, 4 ... 30 s (back to 1 s after a minute of running). The process is killed when
/// `stop` fires and when this future is dropped.
pub async fn supervise(
    settings: Arc<Settings>,
    child: Arc<Child>,
    mut stop: tokio::sync::watch::Receiver<bool>,
) {
    let path: PathBuf = settings.state_dir.join("mediamtx.yml");
    if let Err(e) = write_if_changed(&path, &render(&settings)) {
        tracing::error!("MediaMTX configuration: {e}");
        child.set_exit(format!("configuration not written: {e}"));
        return;
    }
    let Some(bin) = find_binary(&settings.mediamtx_bin) else {
        let why = format!("{} not found or not executable", settings.mediamtx_bin);
        tracing::warn!("MediaMTX not started: {why}; monitoring is not available");
        child.set_exit(why);
        return;
    };
    let mut backoff = Duration::from_secs(1);
    loop {
        let started = std::time::Instant::now();
        let spawned = tokio::process::Command::new(&bin)
            .arg(&path)
            .current_dir(&settings.state_dir)
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null())
            .spawn();
        match spawned {
            Ok(mut process) => {
                child
                    .pid
                    .store(process.id().unwrap_or(0), Ordering::Relaxed);
                child.running.store(true, Ordering::Relaxed);
                tracing::info!(pid = process.id(), "MediaMTX started");
                let exit = tokio::select! {
                    r = process.wait() => r.map(|s| s.to_string()).unwrap_or_else(|e| e.to_string()),
                    _ = async { let _ = stop.wait_for(|s| *s).await; } => {
                        let _ = process.kill().await;
                        child.running.store(false, Ordering::Relaxed);
                        child.pid.store(0, Ordering::Relaxed);
                        return;
                    }
                };
                child.running.store(false, Ordering::Relaxed);
                child.pid.store(0, Ordering::Relaxed);
                tracing::warn!("MediaMTX exited: {exit}");
                child.set_exit(exit);
            }
            Err(e) => {
                tracing::error!("cannot start MediaMTX ({}): {e}", bin.display());
                child.set_exit(format!("cannot start {}: {e}", bin.display()));
            }
        }
        child.restarts.fetch_add(1, Ordering::Relaxed);
        if started.elapsed() > Duration::from_secs(60) {
            backoff = Duration::from_secs(1);
        }
        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            _ = async { let _ = stop.wait_for(|s| *s).await; } => return,
        }
        backoff = next_backoff(backoff);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn settings(pairs: &[(&str, &str)]) -> Settings {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Settings::from_sources(move |k| m.get(k).cloned(), None).unwrap()
    }

    #[test]
    fn the_configuration_has_the_recorders_ports_prefix_and_ice_host() {
        let yml = render(&settings(&[("NMOS_HOST_ADDRESS", "192.0.2.7")]));
        assert!(yml.contains("rtspAddress: 127.0.0.1:8974\n"));
        assert!(yml.contains("webrtcAddress: 127.0.0.1:8619\n"));
        assert!(yml.contains("webrtcLocalUDPAddress: :8219\n"));
        assert!(yml.contains("webrtcAdditionalHosts: [\"192.0.2.7\"]\n"));
        assert!(yml.contains("api: false\n") && yml.contains("hls: false\n"));
        // every other protocol of MediaMTX is off: no port beyond the three of the recorder
        for off in ["metrics", "pprof", "playback", "rtmp", "srt", "moq"] {
            assert!(yml.contains(&format!("{off}: false\n")), "{off}");
        }
        assert!(yml.contains("paths:\n  '~^stack/audio-recorder/':\n"));
        // publishing only from loopback, reading from anywhere
        assert!(yml.contains("ips: [\"127.0.0.1\", \"::1\"]"));
        // without a host address: no additional hosts
        let yml = render(&settings(&[("MEDIAMTX_RTSP_PORT", "9001")]));
        assert!(yml.contains("webrtcAdditionalHosts: []\n"));
        assert!(yml.contains("rtspAddress: 127.0.0.1:9001\n"));
    }

    #[test]
    fn a_dot_in_the_prefix_is_escaped_in_the_path_pattern() {
        let yml = render(&settings(&[("PREVIEW_PATH_PREFIX", "a.b/c")]));
        assert!(yml.contains("'~^a\\.b/c/':"));
    }

    #[test]
    fn the_backoff_doubles_up_to_30_seconds() {
        let mut b = Duration::from_secs(1);
        let mut seen = vec![];
        for _ in 0..7 {
            seen.push(b.as_secs());
            b = next_backoff(b);
        }
        assert_eq!(seen, [1, 2, 4, 8, 16, 30, 30]);
    }

    #[test]
    fn a_binary_is_found_by_path_or_by_name() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("fake-mediamtx");
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        assert!(find_binary(p.to_str().unwrap()).is_none(), "not executable");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(find_binary(p.to_str().unwrap()), Some(p));
        assert!(find_binary("/nonexistent/mediamtx").is_none());
        assert!(find_binary("definitely-not-a-program-xyz").is_none());
    }

    #[test]
    fn taken_ports_are_named() {
        let held = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        let s = settings(&[("MEDIAMTX_RTSP_PORT", &port.to_string())]);
        let e = check_ports(&s).unwrap_err();
        assert!(
            e.contains("MEDIAMTX_RTSP_PORT") && e.contains(&port.to_string()),
            "{e}"
        );
    }

    #[cfg(unix)]
    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[tokio::test]
    async fn the_child_is_started_restarted_and_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("starts");
        // Appends a line per start, exits at once on the first two starts, then lives.
        let bin = script(
            dir.path(),
            "fake-mediamtx",
            &format!(
                "echo x >> {m}\nif [ \"$(wc -l < {m})\" -lt 2 ]; then exit 3; fi\nexec sleep 30",
                m = marker.display()
            ),
        );
        let state = dir.path().join("state");
        let s = Arc::new(settings(&[
            ("STATE_DIR", state.to_str().unwrap()),
            ("MEDIAMTX_BIN", bin.to_str().unwrap()),
        ]));
        let child = Arc::new(Child::default());
        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(supervise(s, child.clone(), stop_rx));
        // first start exits with 3, restart after 1 s stays up
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !(child.status().restarts >= 1 && child.status().running) {
            assert!(std::time::Instant::now() < deadline, "{:?}", child.status());
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let st = child.status();
        assert!(st.last_exit.contains('3'), "{st:?}");
        assert!(
            state.join("mediamtx.yml").is_file(),
            "configuration written"
        );
        let pid = child.pid.load(Ordering::Relaxed);
        assert!(pid > 0);
        stop_tx.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("stops in time")
            .unwrap();
        assert!(!child.status().running);
        // the process is gone
        std::thread::sleep(Duration::from_millis(200));
        // SAFETY: signal 0 only checks that the process exists.
        let alive = unsafe { libc::kill(pid as i32, 0) } == 0;
        assert!(!alive, "child {pid} was killed");
    }

    #[tokio::test]
    async fn a_missing_binary_is_reported_not_fatal() {
        let dir = tempfile::tempdir().unwrap();
        let s = Arc::new(settings(&[
            ("STATE_DIR", dir.path().to_str().unwrap()),
            ("MEDIAMTX_BIN", "/nonexistent/mediamtx"),
        ]));
        let child = Arc::new(Child::default());
        let (_tx, rx) = tokio::sync::watch::channel(false);
        supervise(s, child.clone(), rx).await;
        let st = child.status();
        assert!(!st.running);
        assert!(st.last_exit.contains("not found"), "{st:?}");
    }
}
