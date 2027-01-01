//! The project commands of the recorder (SPECIFICATION.md 12.7): the edit state, its undo
//! history, its file, and the waveform data.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use serde_json::{json, Value};

use super::{lock, ApiError, Recorder};
use crate::http::Mode;
use crate::project::peaks::{self, PeakError};
use crate::project::source::{Cached, DirLibrary};
use crate::project::{
    clip_sources, Clip, Delta, InputInfo, Op, Outcome, Project, ProjectError, ProjectFile, Store,
    PROJECT_FILE,
};
use crate::takes::{self, TakeJson};

/// How often the autosave looks for changes (SPECIFICATION.md 12.7: at most this late).
const AUTOSAVE_EVERY: Duration = Duration::from_millis(500);

impl From<ProjectError> for ApiError {
    fn from(e: ProjectError) -> Self {
        match e {
            ProjectError::Invalid(m) => ApiError::invalid(m),
            ProjectError::NotFound(m) => ApiError::not_found(m),
            ProjectError::Conflict { code, message } => ApiError::conflict(code, message),
        }
    }
}

impl From<PeakError> for ApiError {
    fn from(e: PeakError) -> Self {
        match e {
            PeakError::Invalid(m) => ApiError::invalid(m),
            PeakError::NotFound(m) => ApiError::not_found(m),
            PeakError::Incomplete => ApiError::conflict(
                "take_incomplete",
                "the take is running or did not finish; its files are not final",
            ),
            PeakError::Io(m) => ApiError::internal(m),
        }
    }
}

fn show_mode() -> ApiError {
    ApiError::conflict("show_mode", "this is not allowed in show mode")
}

impl Recorder {
    fn library(&self) -> DirLibrary {
        DirLibrary {
            dir: self.library_dir.clone(),
        }
    }

    fn project_path(&self) -> std::path::PathBuf {
        self.state_dir.join(PROJECT_FILE)
    }

    /// The change message for WebSocket clients and the answer of a command.
    fn project_message(
        &self,
        event: &str,
        revision: u64,
        can: (bool, bool),
        delta: Option<&Delta>,
    ) -> Value {
        let mut m = json!({
            "type": "project", "event": event, "revision": revision,
            "canUndo": can.0, "canRedo": can.1,
        });
        if let Some(d) = delta {
            m["delta"] = serde_json::to_value(d).unwrap_or(Value::Null);
        }
        m
    }

    fn publish_outcome(&self, event: &str, o: &Outcome) {
        if o.changed {
            self.publish(self.project_message(
                event,
                o.revision,
                (o.can_undo, o.can_redo),
                Some(&o.delta),
            ));
        }
    }

    fn outcome_json(o: &Outcome) -> Value {
        let mut v = json!({
            "revision": o.revision, "canUndo": o.can_undo, "canRedo": o.can_redo,
            "changed": o.changed, "created": o.out.created,
            "delta": serde_json::to_value(&o.delta).unwrap_or(Value::Null),
        });
        if !o.out.removed.is_empty() {
            v["removed"] = serde_json::to_value(&o.out.removed).unwrap_or(Value::Null);
        }
        if o.out.clamped {
            v["clamped"] = Value::Bool(true);
        }
        v
    }

    /// The virtual clips of the running take, one per recording slot (12.7).
    pub(crate) fn live_clips(&self) -> Vec<Clip> {
        let Some(rec) = self.recording() else {
            return Vec::new();
        };
        let status = lock(&self.status).clone();
        let store = lock(&self.project);
        let mut clips = Vec::new();
        for s in status.slots.iter().filter(|s| s.armed && s.connected) {
            let n = s.channels.max(1);
            let track_fmt = store.project.track(&s.slot).map(|t| t.channels());
            clips.push(Clip {
                id: format!("live-{}-{}", rec.take_id, s.slot),
                track_id: s.slot.clone(),
                take_id: rec.take_id.clone(),
                start: rec.start_index as i64,
                dur: s.recorded_frames as i64,
                src_offset: 0,
                gain_db: 0.0,
                ref_align: rec.start_index as i64,
                ch_offset: vec![0; n],
                color: None,
                muted: false,
                bad: None,
                fade_in: 0,
                fade_out: 0,
                fade_in_shape: Default::default(),
                fade_out_shape: Default::default(),
                fmt: (track_fmt != Some(n)).then(|| super::format_id(n as u16)),
                ch_taken: Vec::new(),
                src: None,
                live: true,
            });
        }
        clips
    }

    /// The whole project: the file form, the revision, and one virtual clip for every slot
    /// that is being recorded (12.7).
    pub fn project_json(&self) -> Value {
        let (revision, file, can) = {
            let s = lock(&self.project);
            let (rev, file) = s.snapshot();
            (rev, file, (s.can_undo(), s.can_redo()))
        };
        let mut v = serde_json::to_value(&file).unwrap_or(Value::Null);
        v["revision"] = revision.into();
        v["canUndo"] = can.0.into();
        v["canRedo"] = can.1.into();
        if let Some(clips) = v["clips"].as_array_mut() {
            for live in self.live_clips() {
                clips.push(serde_json::to_value(&live).unwrap_or(Value::Null));
            }
        }
        v
    }

    fn check_edit(&self, locked_in_show: bool) -> Result<(), ApiError> {
        self.check_live()?;
        if locked_in_show && self.app.mode() == Mode::Show {
            return Err(show_mode());
        }
        Ok(())
    }

    /// Run one project command (12.7): show mode and shutdown are checked, the result is
    /// published to the WebSocket clients.
    pub async fn project_apply(
        self: &Arc<Self>,
        op: Op,
        coalesce: Option<String>,
    ) -> Result<Value, ApiError> {
        self.check_edit(op.locked_in_show())?;
        if let Some(k) = &coalesce {
            if k.chars().count() > 64 {
                return Err(ApiError::invalid("coalesce is longer than 64 characters"));
            }
        }
        let me = self.clone();
        let o = tokio::task::spawn_blocking(move || {
            let dir = me.library();
            let lib = Cached::new(&dir);
            lock(&me.project).apply(&op, &lib, coalesce.as_deref(), Instant::now())
        })
        .await
        .map_err(|e| ApiError::internal(e.to_string()))??;
        self.publish_outcome("changed", &o);
        Ok(Self::outcome_json(&o))
    }

    pub fn project_undo(&self, redo: bool) -> Result<Value, ApiError> {
        self.check_edit(true)?;
        let o = {
            let mut s = lock(&self.project);
            if redo {
                s.redo()
            } else {
                s.undo()
            }
        };
        self.publish_outcome(if redo { "redo" } else { "undo" }, &o);
        Ok(Self::outcome_json(&o))
    }

    /// `PUT /project`: replace the project by an imported one (edit mode, not while recording).
    pub fn project_import(&self, body: &[u8]) -> Result<Value, ApiError> {
        self.check_edit(true)?;
        if self.recording().is_some() {
            return Err(ApiError::conflict(
                "recording",
                "the project cannot be replaced while recording",
            ));
        }
        let file: ProjectFile = serde_json::from_slice(body)
            .map_err(|e| ApiError::invalid(format!("invalid project: {e}")))?;
        let p = Project::from_file(file).map_err(ApiError::invalid)?;
        {
            let mut s = lock(&self.project);
            s.replace(p);
            s.sync_inputs(&self.input_infos());
            let (rev, can) = (s.revision(), (s.can_undo(), s.can_redo()));
            drop(s);
            self.publish(self.project_message("replaced", rev, can, None));
        }
        Ok(self.project_json())
    }

    pub fn project_clip(&self, id: &str) -> Result<Value, ApiError> {
        let s = lock(&self.project);
        let c = s
            .project
            .clips
            .get(id)
            .ok_or_else(|| ApiError::not_found(format!("there is no clip {id}")))?;
        let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
        v["sources"] = serde_json::to_value(clip_sources(&s.project, c)).unwrap_or(Value::Null);
        Ok(v)
    }

    // ---- tracks follow the inputs, takes land on the timeline ---------------------------

    fn input_infos(&self) -> Vec<InputInfo> {
        self.inputs_json()
            .into_iter()
            .map(|i| InputInfo {
                name: i.name.clone().unwrap_or_else(|| i.label.clone()),
                key: i.id,
                format: i.format,
                nmos_id: Some(i.nmos_id),
            })
            .collect()
    }

    /// Bring the tracks of the project in line with the inputs (not an undo step).
    pub(super) fn project_sync(&self) {
        let infos = self.input_infos();
        let (d, rev, can) = {
            let mut s = lock(&self.project);
            let d = s.sync_inputs(&infos);
            (d, s.revision(), (s.can_undo(), s.can_redo()))
        };
        if let Some(d) = d {
            self.publish(self.project_message("system", rev, can, Some(&d)));
        }
    }

    /// A take is complete: its clips go on the timeline (12.7).
    pub(super) fn project_place_take(&self, take: &TakeJson) {
        let (d, rev, can) = {
            let mut s = lock(&self.project);
            let d = s.place_take(take, Instant::now());
            (d, s.revision(), (s.can_undo(), s.can_redo()))
        };
        if let Some(d) = d {
            self.publish(self.project_message("system", rev, can, Some(&d)));
        }
    }

    /// A take was deleted for good: project and waveform cache forget it.
    pub(super) fn project_forget_take(&self, id: &str) {
        let (d, rev, can) = {
            let mut s = lock(&self.project);
            let d = s.forget_take(id);
            (d, s.revision(), (s.can_undo(), s.can_redo()))
        };
        self.peaks.forget(id);
        if let Some(d) = d {
            self.publish(self.project_message("system", rev, can, Some(&d)));
        }
    }

    // ---- file ---------------------------------------------------------------------------

    /// Write the project file if it changed. Returns whether a write was needed.
    pub fn project_flush(&self) -> Result<bool, String> {
        let (rev, file) = {
            let s = lock(&self.project);
            if !s.dirty() {
                return Ok(false);
            }
            s.snapshot()
        };
        Store::write(&self.project_path(), &file)?;
        lock(&self.project).mark_saved(rev);
        Ok(true)
    }

    /// Autosave: look for changes twice a second, write at most one file per look.
    pub(super) fn spawn_autosave(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(AUTOSAVE_EVERY).await;
                let Some(r) = weak.upgrade() else { return };
                let r2 = r.clone();
                let res = tokio::task::spawn_blocking(move || r2.project_flush()).await;
                if let Ok(Err(e)) = res {
                    tracing::warn!("saving the project failed: {e}");
                }
            }
        });
    }

    // ---- waveform -----------------------------------------------------------------------

    pub async fn take_peaks(
        self: &Arc<Self>,
        id: &str,
        slot: String,
        channel: u64,
        from: Option<i64>,
        to: Option<i64>,
        columns: usize,
    ) -> Result<peaks::Peaks, ApiError> {
        let me = self.clone();
        let id = id.to_string();
        tokio::task::spawn_blocking(move || {
            let take = takes::read(&me.library_dir, &id)
                .ok_or_else(|| ApiError::not_found(format!("there is no take {id}")))?;
            peaks::columns(
                &me.peaks,
                &me.library_dir,
                &take,
                &slot,
                channel,
                from,
                to,
                columns,
            )
            .map_err(ApiError::from)
        })
        .await
        .map_err(|e| ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", e.to_string()))?
    }
}
