//! Monitoring over WebRTC (milestone 10, SPECIFICATION.md 8.1 and 8.1.2): the listening
//! branch. A session thread per browser session mixes the chosen channels from the engine's
//! rings (downmix from three channels after BS.775, soft limiter), encodes Opus (stereo, 10 ms,
//! 128 kbit/s) and publishes it over RTSP to MediaMTX, which serves it to the browser over WHEP.
//! The recording is never touched.
//!
//! ```text
//! reader thread (RT) --ring--> session thread: mix -> Opus -> RTSP --> MediaMTX --WHEP--> browser
//!                         \--> writer thread (take files)
//! ```

pub mod downmix;
pub mod mediamtx;
pub mod mix;
pub mod rtsp;
pub mod session;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;

use self::downmix::Downmix;
use self::session::{Ctl, GainsCell, Selection, Worker, CONNECTING, PLAYING};
use crate::config::Settings;
use crate::engine::Engine;

/// A session without a sign of life from the browser stops after this long (8.1).
pub const GRACE: Duration = Duration::from_secs(15);
/// Sessions at the same time (assumption, SPECIFICATION.md 8.1.2).
pub const MAX_SESSIONS: usize = 8;
/// Entries in one selection.
pub const MAX_SELECTION: usize = 128;
/// Largest WHEP offer accepted.
pub const MAX_WHEP_BODY: usize = 64 * 1024;
const MAX_WHEP_ANSWER: usize = 256 * 1024;
const WHEP_TIMEOUT: Duration = Duration::from_secs(5);
/// File of the downmix preset in `STATE_DIR`.
pub const DOWNMIX_FILE: &str = "downmix.json";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MonitorError {
    /// 400 `invalid_request`
    Invalid(String),
    /// 400 `unsupported_format`
    Unsupported(String),
    /// 409 `monitor_limit`
    Limit(usize),
    /// 500
    Internal(String),
}

/// A session id: `a-z 0-9 -`, 1 to 40 characters.
pub fn valid_session(id: &str) -> bool {
    (1..=40).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// What the API says about one entry of the selection.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ItemInfo {
    pub input: String,
    pub channel: Option<usize>,
    pub connected: bool,
    pub channels: usize,
    pub format: Option<String>,
    /// `mono`, `stereo`, `downmix` (a block from three channels), `channel` (one channel,
    /// mono on both ears); `None` while not connected or when the block cannot be heard.
    pub mode: Option<&'static str>,
}

/// What a session looks like to the API.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub session: String,
    pub path: String,
    pub whep_url: String,
    pub state: &'static str,
    pub error: Option<String>,
    pub keepalive_seconds: u64,
    pub selection: Vec<ItemInfo>,
    /// At least one entry is downmixed to stereo.
    pub downmix: bool,
}

/// `GET /api/v1/monitor`.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MonitorStatus {
    pub available: bool,
    pub mediamtx: MediaMtxStatus,
    pub whep: bool,
    pub max_sessions: usize,
    pub sessions: Vec<SessionBrief>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaMtxStatus {
    pub builtin: bool,
    pub running: bool,
    pub restarts: u64,
    pub last_exit: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SessionBrief {
    pub session: String,
    pub state: &'static str,
}

fn state_name(s: u8) -> &'static str {
    match s {
        PLAYING => "playing",
        CONNECTING => "connecting",
        _ => "stopped",
    }
}

pub struct Monitor {
    engine: Arc<Engine>,
    /// RTSP base the session threads publish to (`<base>/<prefix>/<session>`).
    publish_base: String,
    builtin: bool,
    prefix: String,
    whep_base: Option<String>,
    state_dir: PathBuf,
    child: Arc<mediamtx::Child>,
    preset: Mutex<Downmix>,
    gains: Arc<GainsCell>,
    sessions: Mutex<HashMap<String, Arc<Ctl>>>,
    dropped: Arc<AtomicU64>,
    grace: Mutex<Duration>,
    http: reqwest::Client,
}

impl Monitor {
    pub fn new(settings: &Settings, engine: Arc<Engine>) -> Arc<Self> {
        let builtin = settings.preview_publish_url.is_none();
        let publish_base = settings
            .preview_publish_url
            .clone()
            .unwrap_or_else(|| format!("rtsp://127.0.0.1:{}", settings.mediamtx_rtsp_port));
        let whep_base = settings.preview_whep_url.clone().or_else(|| {
            builtin.then(|| format!("http://127.0.0.1:{}", settings.mediamtx_whep_port))
        });
        let preset = load_preset(&settings.state_dir);
        let gains = Arc::new(GainsCell::new(preset.gains()));
        // Internal service: not through HTTP_PROXY.
        let http = reqwest::Client::builder()
            .no_proxy()
            // Plain HTTP to the local MediaMTX: no root store needed (the image has no CA bundle).
            .tls_certs_only(Vec::new())
            .timeout(WHEP_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Arc::new(Self {
            engine,
            publish_base,
            builtin,
            prefix: settings.preview_path_prefix.clone(),
            whep_base,
            state_dir: settings.state_dir.clone(),
            child: Arc::new(mediamtx::Child::default()),
            preset: Mutex::new(preset),
            gains,
            sessions: Mutex::new(HashMap::new()),
            dropped: Arc::new(AtomicU64::new(0)),
            grace: Mutex::new(GRACE),
            http,
        })
    }

    /// Shorter keepalive time for tests.
    #[cfg(test)]
    pub(crate) fn set_grace(&self, g: Duration) {
        *lock(&self.grace) = g;
    }

    pub fn builtin(&self) -> bool {
        self.builtin
    }

    pub fn child(&self) -> &Arc<mediamtx::Child> {
        &self.child
    }

    /// Frames (10 ms blocks) skipped because a session thread fell behind.
    pub fn dropped_frames(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Sessions that are running.
    pub fn session_count(&self) -> usize {
        lock(&self.sessions)
            .values()
            .filter(|c| c.running())
            .count()
    }

    fn path_of(&self, session: &str) -> String {
        format!("{}/{session}", self.prefix)
    }

    fn whep_url(&self, session: &str) -> String {
        format!("/api/v1/whep/{}", self.path_of(session))
    }

    // ---- status -----------------------------------------------------------------------

    pub fn status(&self) -> MonitorStatus {
        let child = self.child.status();
        let mut sessions = lock(&self.sessions);
        sessions.retain(|_, c| c.running());
        let mut list: Vec<SessionBrief> = sessions
            .iter()
            .map(|(id, c)| SessionBrief {
                session: id.clone(),
                state: state_name(c.state.load(Ordering::Relaxed)),
            })
            .collect();
        list.sort_by(|a, b| a.session.cmp(&b.session));
        MonitorStatus {
            // A shared MediaMTX is the platform's business: not checked here.
            available: !self.builtin || child.running,
            mediamtx: MediaMtxStatus {
                builtin: self.builtin,
                running: !self.builtin || child.running,
                restarts: child.restarts,
                last_exit: child.last_exit,
            },
            whep: self.whep_base.is_some(),
            max_sessions: MAX_SESSIONS,
            sessions: list,
        }
    }

    // ---- sessions ---------------------------------------------------------------------

    fn describe_item(&self, s: &Selection) -> ItemInfo {
        let gains = self.gains.get();
        match self.engine.tap(&s.input) {
            None => ItemInfo {
                input: s.input.clone(),
                channel: s.channel,
                connected: false,
                channels: 0,
                format: None,
                mode: None,
            },
            Some(t) => {
                let n = t.channels();
                let mode = match s.channel {
                    Some(c) if (1..=n).contains(&c) => Some("channel"),
                    Some(_) => None,
                    None if n == 1 => Some("mono"),
                    None if n == 2 => Some("stereo"),
                    None if mix::block_supported(n, &gains) => Some("downmix"),
                    None => None,
                };
                ItemInfo {
                    input: s.input.clone(),
                    channel: s.channel,
                    connected: true,
                    channels: n,
                    format: Some(crate::control::format_id(n as u16)),
                    mode,
                }
            }
        }
    }

    fn info(&self, id: &str, ctl: &Ctl) -> SessionInfo {
        let selection: Vec<ItemInfo> = ctl
            .selection()
            .iter()
            .map(|s| self.describe_item(s))
            .collect();
        let error = ctl.error();
        SessionInfo {
            session: id.to_string(),
            path: self.path_of(id),
            whep_url: self.whep_url(id),
            state: state_name(ctl.state.load(Ordering::Relaxed)),
            error: (!error.is_empty()).then_some(error),
            keepalive_seconds: lock(&self.grace).as_secs().max(1),
            downmix: selection.iter().any(|i| i.mode == Some("downmix")),
            selection,
        }
    }

    /// Check the selection against what is connected now. Inputs that are not connected yet
    /// are fine (silence until they are).
    fn validate(&self, selection: &[Selection]) -> Result<(), MonitorError> {
        if selection.len() > MAX_SELECTION {
            return Err(MonitorError::Invalid(format!(
                "at most {MAX_SELECTION} entries"
            )));
        }
        let gains = self.gains.get();
        for s in selection {
            if s.channel == Some(0) {
                return Err(MonitorError::Invalid(
                    "channel counts from 1 (1-based)".into(),
                ));
            }
            let Some(t) = self.engine.tap(&s.input) else {
                continue;
            };
            let n = t.channels();
            match s.channel {
                Some(c) if c > n => {
                    return Err(MonitorError::Invalid(format!(
                        "{} has {n} channels, there is no channel {c}",
                        s.input
                    )))
                }
                None if !mix::block_supported(n, &gains) => {
                    return Err(MonitorError::Unsupported(format!(
                        "{} has {n} channels: no downmix is defined for that layout, choose single channels",
                        s.input
                    )))
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Start the listening of a session, or change what it listens to (the stream goes on).
    /// An empty selection ends the session (`Ok(None)`). The inputs must exist: the caller
    /// checks that.
    pub fn start(
        &self,
        id: &str,
        selection: Vec<Selection>,
    ) -> Result<Option<SessionInfo>, MonitorError> {
        if !valid_session(id) {
            return Err(MonitorError::Invalid(
                "session: a-z 0-9 -, 1 to 40 characters".into(),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        let selection: Vec<Selection> = selection
            .into_iter()
            .filter(|s| seen.insert(s.clone()))
            .collect();
        if selection.is_empty() {
            let _ = self.stop(id);
            return Ok(None);
        }
        self.validate(&selection)?;
        let mut sessions = lock(&self.sessions);
        sessions.retain(|_, c| c.running());
        if let Some(ctl) = sessions.get(id) {
            ctl.set_selection(selection);
            ctl.touch();
            let ctl = ctl.clone();
            drop(sessions);
            return Ok(Some(self.info(id, &ctl)));
        }
        if sessions.len() >= MAX_SESSIONS {
            return Err(MonitorError::Limit(MAX_SESSIONS));
        }
        let ctl = Ctl::new(selection);
        let worker = Worker {
            url: format!("{}/{}", self.publish_base, self.path_of(id)),
            ctl: ctl.clone(),
            engine: self.engine.clone(),
            gains: self.gains.clone(),
            dropped: self.dropped.clone(),
            grace: *lock(&self.grace),
        };
        std::thread::Builder::new()
            .name(
                format!("arec-mon-{id}")
                    .chars()
                    .take(15)
                    .collect::<String>(),
            )
            .spawn(move || worker.run())
            .map_err(|e| MonitorError::Internal(format!("cannot start the session thread: {e}")))?;
        sessions.insert(id.to_string(), ctl.clone());
        drop(sessions);
        Ok(Some(self.info(id, &ctl)))
    }

    pub fn session(&self, id: &str) -> Option<SessionInfo> {
        let ctl = lock(&self.sessions).get(id).cloned()?;
        ctl.running().then(|| self.info(id, &ctl))
    }

    /// Keep a session alive; false if there is none.
    pub fn keepalive(&self, id: &str) -> bool {
        match lock(&self.sessions).get(id) {
            Some(c) if c.running() => {
                c.touch();
                true
            }
            _ => false,
        }
    }

    /// Stop a session; false if there is none.
    pub fn stop(&self, id: &str) -> bool {
        match lock(&self.sessions).remove(id) {
            Some(c) => {
                c.stop.store(true, Ordering::Relaxed);
                true
            }
            None => false,
        }
    }

    /// Stop every session (shutdown).
    pub fn stop_all(&self) {
        for (_, c) in lock(&self.sessions).drain() {
            c.stop.store(true, Ordering::Relaxed);
        }
    }

    // ---- downmix preset ---------------------------------------------------------------

    pub fn downmix(&self) -> Downmix {
        lock(&self.preset).clone()
    }

    /// Set the preset (saved in `STATE_DIR`) and hand its gains to the sessions.
    pub fn set_downmix(&self, preset: Downmix) -> Result<(), String> {
        let text = serde_json::to_vec_pretty(&preset).map_err(|e| e.to_string())?;
        crate::state::write_atomic(&self.state_dir.join(DOWNMIX_FILE), &text)?;
        self.gains.set(preset.gains());
        *lock(&self.preset) = preset;
        Ok(())
    }

    /// Back to BS.775 (removes the file).
    pub fn reset_downmix(&self) -> Result<Downmix, String> {
        match std::fs::remove_file(self.state_dir.join(DOWNMIX_FILE)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("remove {DOWNMIX_FILE}: {e}")),
        }
        let d = downmix::defaults();
        self.gains.set(d.gains());
        *lock(&self.preset) = d.clone();
        Ok(d)
    }

    // ---- WHEP -------------------------------------------------------------------------

    /// Is `path` a path this recorder serves (`<PREVIEW_PATH_PREFIX>/<session>`)?
    pub fn whep_path_allowed(&self, path: &str) -> bool {
        path.strip_prefix(&self.prefix)
            .and_then(|rest| rest.strip_prefix('/'))
            .is_some_and(|rest| !rest.is_empty())
    }

    /// Pass a WHEP offer on to MediaMTX: (status, content type, body). 503 when MediaMTX
    /// cannot be reached or no WHEP address is known.
    pub async fn whep(
        &self,
        path: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> (u16, Option<String>, Vec<u8>) {
        let Some(base) = &self.whep_base else {
            return (503, None, b"no WHEP address (PREVIEW_WHEP_URL)".to_vec());
        };
        let reply = self
            .http
            .post(format!("{base}/{path}/whep"))
            .header(reqwest::header::CONTENT_TYPE, content_type)
            .body(body)
            .send()
            .await;
        let mut reply = match reply {
            Ok(r) => r,
            Err(_) => return (503, None, b"MediaMTX is not reachable".to_vec()),
        };
        let status = reply.status().as_u16();
        let ctype = reply
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let mut out = Vec::new();
        while let Ok(Some(chunk)) = reply.chunk().await {
            out.extend_from_slice(&chunk);
            if out.len() >= MAX_WHEP_ANSWER {
                out.truncate(MAX_WHEP_ANSWER);
                break;
            }
        }
        (status, ctype, out)
    }
}

fn load_preset(state_dir: &std::path::Path) -> Downmix {
    std::fs::read_to_string(state_dir.join(DOWNMIX_FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| Downmix::from_json(v).ok())
        .unwrap_or_else(downmix::defaults)
}
