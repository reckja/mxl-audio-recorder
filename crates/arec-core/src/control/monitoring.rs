//! The monitoring commands of the recorder (SPECIFICATION.md 8.1.2): listening sessions, the
//! downmix preset, WHEP, and the built-in MediaMTX.

use std::sync::Arc;

use axum::http::StatusCode;

use super::{lock, ApiError, Recorder};
use crate::monitor::downmix::Downmix;
use crate::monitor::session::Selection;
use crate::monitor::{self, mediamtx, MonitorError, MonitorStatus, SessionInfo};
use crate::AppError;

impl From<MonitorError> for ApiError {
    fn from(e: MonitorError) -> Self {
        match e {
            MonitorError::Invalid(m) => ApiError::invalid(m),
            MonitorError::Unsupported(m) => {
                ApiError::new(StatusCode::BAD_REQUEST, "unsupported_format", m)
            }
            MonitorError::Limit(n) => ApiError::conflict(
                "monitor_limit",
                format!("{n} monitoring sessions are running, the limit is reached"),
            ),
            MonitorError::Internal(m) => ApiError::internal(m),
        }
    }
}

impl Recorder {
    pub fn monitor(&self) -> &Arc<monitor::Monitor> {
        &self.monitor
    }

    /// Start the built-in MediaMTX as a child process, if the recorder uses it (no
    /// `PREVIEW_PUBLISH_URL`) and the program exists. `Err` when its ports are taken (exit 75).
    /// Call once, inside the runtime.
    pub fn start_mediamtx(self: &Arc<Self>) -> Result<(), AppError> {
        if !self.monitor.builtin() {
            return Ok(());
        }
        if mediamtx::find_binary(&self.settings.mediamtx_bin).is_some() {
            mediamtx::check_ports(&self.settings).map_err(|message| AppError::Bind {
                addr: "the built-in MediaMTX".into(),
                source: std::io::Error::new(std::io::ErrorKind::AddrInUse, message),
            })?;
        }
        let task = tokio::spawn(mediamtx::supervise(
            self.settings.clone(),
            self.monitor.child().clone(),
            self.closing(),
        ));
        *lock(&self.mediamtx_task) = Some(task);
        Ok(())
    }

    pub fn monitor_status(&self) -> MonitorStatus {
        self.monitor.status()
    }

    /// Start or change the monitoring of a session; an empty selection ends it (`None`).
    pub fn monitor_put(
        &self,
        session: &str,
        selection: Vec<Selection>,
    ) -> Result<Option<SessionInfo>, ApiError> {
        self.check_live()?;
        for s in &selection {
            if self.inputs.get(&s.input).is_none() {
                return Err(ApiError::not_found(format!(
                    "there is no input {}",
                    s.input
                )));
            }
        }
        Ok(self.monitor.start(session, selection)?)
    }

    pub fn monitor_get(&self, session: &str) -> Result<SessionInfo, ApiError> {
        self.monitor
            .session(session)
            .ok_or_else(|| ApiError::not_found(format!("there is no monitoring session {session}")))
    }

    pub fn monitor_keepalive(&self, session: &str) -> Result<(), ApiError> {
        if self.monitor.keepalive(session) {
            Ok(())
        } else {
            Err(ApiError::not_found(format!(
                "there is no monitoring session {session}"
            )))
        }
    }

    pub fn monitor_delete(&self, session: &str) -> Result<(), ApiError> {
        if self.monitor.stop(session) {
            Ok(())
        } else {
            Err(ApiError::not_found(format!(
                "there is no monitoring session {session}"
            )))
        }
    }

    pub fn downmix(&self) -> Downmix {
        self.monitor.downmix()
    }

    pub fn set_downmix(&self, v: serde_json::Value) -> Result<Downmix, ApiError> {
        self.check_live()?;
        let preset = Downmix::from_json(v).map_err(ApiError::invalid)?;
        self.monitor
            .set_downmix(preset.clone())
            .map_err(|e| ApiError::internal(format!("saving the downmix preset failed: {e}")))?;
        Ok(preset)
    }

    pub fn reset_downmix(&self) -> Result<Downmix, ApiError> {
        self.check_live()?;
        self.monitor
            .reset_downmix()
            .map_err(|e| ApiError::internal(format!("resetting the downmix preset failed: {e}")))
    }

    /// Pass a WHEP offer on: (status, content type, body).
    pub async fn whep(
        &self,
        path: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> Result<(u16, Option<String>, Vec<u8>), ApiError> {
        let clean = {
            let segments: Vec<&str> = path.split('/').collect();
            (1..=8).contains(&segments.len())
                && segments.iter().all(|s| {
                    (1..=80).contains(&s.len())
                        && *s != "."
                        && *s != ".."
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                })
        };
        if !clean || body.len() > monitor::MAX_WHEP_BODY {
            return Err(ApiError::invalid("bad WHEP request"));
        }
        if !self.monitor.whep_path_allowed(path) {
            return Err(ApiError::not_found("there is no such stream"));
        }
        Ok(self.monitor.whep(path, content_type, body).await)
    }
}
