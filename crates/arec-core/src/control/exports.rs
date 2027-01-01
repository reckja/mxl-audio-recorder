//! The export jobs of the recorder (SPECIFICATION.md 9.3, 9.4).

use std::path::PathBuf;

use axum::http::StatusCode;

use super::{ApiError, Recorder};
use crate::engine::Engine;
use crate::export::jobs::{CreateError, JobError};
use crate::export::{live, ExportRequest, JobJson, LoadProbe};
use crate::http::Mode;
use std::sync::Arc;

/// What the export asks of the engine: is a take running, how full is the write buffer.
pub struct EngineProbe(pub Arc<Engine>);

impl LoadProbe for EngineProbe {
    fn recording(&self) -> bool {
        self.0.is_recording()
    }

    fn write_buffer_fill(&self) -> f32 {
        self.0.status().write_buffer_fill
    }
}

impl From<CreateError> for ApiError {
    fn from(e: CreateError) -> Self {
        match e {
            CreateError::Invalid(m) => ApiError::invalid(m),
            CreateError::NothingToExport(m) => {
                ApiError::new(StatusCode::BAD_REQUEST, "nothing_to_export", m)
            }
            CreateError::QueueFull => ApiError::conflict(
                "export_queue_full",
                "too many exports are waiting; try again later",
            ),
            CreateError::ShuttingDown => ApiError::shutting_down(),
        }
    }
}

impl From<JobError> for ApiError {
    fn from(e: JobError) -> Self {
        match e {
            JobError::NotFound => ApiError::not_found("there is no such export job or file"),
            JobError::Finished => {
                ApiError::conflict("export_finished", "the export job has already ended")
            }
            JobError::NotDone => {
                ApiError::conflict("export_not_done", "the export job is not done")
            }
        }
    }
}

impl Recorder {
    /// `POST /exports`: plan and queue a job. Edit mode only (SPECIFICATION.md 9.2).
    pub fn export_create(&self, body: &[u8]) -> Result<JobJson, ApiError> {
        self.check_live()?;
        if self.app.mode() == Mode::Show {
            return Err(ApiError::conflict(
                "show_mode",
                "this is not allowed in show mode",
            ));
        }
        let req: ExportRequest = serde_json::from_slice(body)
            .map_err(|e| ApiError::invalid(format!("invalid body: {e}")))?;
        let mut project = super::lock(&self.project).project.clone();
        let mut takes = Vec::new();
        if req.include_running {
            if let Some(rec) = self.recording() {
                let scanned =
                    live::scan_running(&self.library_dir, &rec.take_id, &rec.name, rec.start_index);
                for mut c in self.live_clips() {
                    if project.track(&c.track_id).is_none() {
                        continue;
                    }
                    let (Some(first), frames) = (
                        live::slot_start(&scanned, &c.track_id),
                        live::slot_frames(&scanned, &c.track_id) as i64,
                    ) else {
                        continue;
                    };
                    c.start = first as i64;
                    c.src_offset = first as i64 - rec.start_index as i64;
                    c.dur = c.dur.min(frames);
                    if c.dur >= 1 {
                        project.clips.insert(c.id.clone(), c);
                    }
                }
                takes.push(scanned);
            }
        }
        Ok(self
            .exports
            .create(req, project, self.library_dir.clone(), takes)?)
    }

    pub fn export_list(&self) -> Vec<JobJson> {
        self.exports.list()
    }

    pub fn export_get(&self, id: &str) -> Result<JobJson, ApiError> {
        self.exports
            .get(id)
            .ok_or_else(|| JobError::NotFound.into())
    }

    pub fn export_cancel(&self, id: &str) -> Result<JobJson, ApiError> {
        Ok(self.exports.cancel(id)?)
    }

    pub fn export_delete(&self, id: &str) -> Result<(), ApiError> {
        Ok(self.exports.delete(id)?)
    }

    pub fn export_file(&self, id: &str, name: &str) -> Result<(PathBuf, u64), ApiError> {
        Ok(self.exports.file_path(id, name)?)
    }

    pub fn export_zip(&self, id: &str) -> Result<Vec<crate::export::zip::ZipEntry>, ApiError> {
        Ok(self.exports.zip_entries(id)?)
    }
}
