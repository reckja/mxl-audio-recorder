//! The control layer (milestone 3): connects the recording engine (milestone 1) with the
//! input registry and NMOS node (milestone 2) and offers what the REST API and the
//! WebSocket need (SPECIFICATION.md 12).
//!
//! - [`EngineAttach`] puts the engine behind [`FlowAttach`];
//! - [`RecorderPolicy`] is the real [`ConnectionPolicy`] (show mode, armed, recording);
//! - [`Recorder`] holds engine, registry and node, runs the commands of the API and keeps a
//!   sampler thread that reads levels and status from the engine (about 20 Hz and 4 Hz)
//!   and puts them into a bounded broadcast buffer. The engine never waits for a client:
//!   the sampler only `send`s, slow clients are cut off by the WebSocket handler.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use futures::future::BoxFuture;
use mxl_nmos::ResourceType;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::{broadcast, watch};
use uuid::Uuid;

use crate::config::{MxlLib, Settings};
use crate::engine::{
    self, libmxl, Engine, EngineConfig, OpenError, Status as EngineStatus, TaiClock, TakeId,
};
use crate::http::AppState;
use crate::http::Mode;
use crate::inputs::{
    AttachError, Connection, ConnectionPolicy, FlowAttach, FlowInfo, InputError, InputEvent,
    Inputs, LockReason, SlotView,
};
use crate::monitor::Monitor;
use crate::nmos::{self, Deps, InputNode, RemoveError};
use crate::project::peaks::PeakCache;
use crate::project::{Store as ProjectStore, PROJECT_FILE};
use crate::ring::{self, RingJson, RingPatch, RingSettings};
use crate::takes::{self, TakeJson};
use crate::{AppError, VERSION};

/// Size of the broadcast buffer (messages). A client that falls further behind is cut off.
pub const EVENT_BUFFER: usize = 256;
/// Lowest level shown in dBFS (SPECIFICATION.md 12.2).
pub const DB_FLOOR: f32 = -120.0;
/// Longest accepted track name (characters, after trimming).
pub const MAX_NAME_CHARS: usize = 128;
/// A WebSocket write that takes longer than this cuts the client off (SPECIFICATION.md 12.3).
pub const DEFAULT_WS_SEND_TIMEOUT: Duration = Duration::from_secs(5);
const SAMPLE_INTERVAL: Duration = Duration::from_millis(50);
/// Status is read every 5th sampler tick (250 ms) and sent every 20th (1 s).
const STATUS_EVERY: u64 = 5;
const STATUS_SEND_EVERY: u64 = 20;
const DIR_CHECK_EVERY: Duration = Duration::from_secs(5);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

mod exports;
mod monitoring;
mod project;

// ---- errors ---------------------------------------------------------------------------

/// An error of an API command: HTTP status, machine-readable code, English message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request", message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    pub fn conflict(code: &'static str, message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, code, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
    }

    fn shutting_down() -> Self {
        Self::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "shutting_down",
            "the recorder is shutting down",
        )
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ApiError {}

impl From<LockReason> for ApiError {
    fn from(r: LockReason) -> Self {
        let code = match r {
            LockReason::ShowMode => "show_mode",
            LockReason::Armed => "armed",
            LockReason::Recording => "recording",
        };
        ApiError::conflict(code, r.to_string())
    }
}

impl From<InputError> for ApiError {
    fn from(e: InputError) -> Self {
        match e {
            InputError::UnknownSlot(_) => ApiError::not_found(e.to_string()),
            InputError::Locked(r) => r.into(),
            other => ApiError::invalid(other.to_string()),
        }
    }
}

fn engine_error(e: engine::Error) -> ApiError {
    use engine::Error as E;
    match &e {
        E::InvalidKey(_) => ApiError::invalid(e.to_string()),
        E::AlreadyRecording => ApiError::conflict("already_recording", e.to_string()),
        E::NotRecording => ApiError::conflict("not_recording", e.to_string()),
        E::NothingArmed => ApiError::conflict(
            "nothing_armed",
            "no armed input is connected (arm at least one connected input)",
        ),
        E::TakeExists(_) => ApiError::conflict("take_exists", e.to_string()),
        E::Busy(_) => ApiError::conflict("recording", e.to_string()),
        E::TooManyChannels { .. } | E::Open(_) | E::Io(_) | E::WriterGone => {
            ApiError::internal(e.to_string())
        }
    }
}

// ---- engine behind the registry -------------------------------------------------------

/// The engine behind [`FlowAttach`]. Opening a flow and stopping a reader thread block
/// briefly, so both run on the blocking pool.
pub struct EngineAttach(pub Arc<Engine>);

fn attach_error(e: engine::Error) -> AttachError {
    match e {
        engine::Error::Open(OpenError::FlowNotFound(_) | OpenError::DomainNotFound(_)) => {
            AttachError::FlowNotFound
        }
        engine::Error::Open(OpenError::Unsupported(m)) => AttachError::Unsupported(m),
        other => AttachError::Failed(other.to_string()),
    }
}

impl FlowAttach for EngineAttach {
    fn attach(
        &self,
        slot_key: &str,
        domain_id: Uuid,
        flow_id: Uuid,
    ) -> BoxFuture<'_, Result<FlowInfo, AttachError>> {
        let engine = self.0.clone();
        let key = slot_key.to_string();
        Box::pin(async move {
            let joined =
                tokio::task::spawn_blocking(move || engine.attach(&key, domain_id, flow_id)).await;
            match joined {
                Ok(Ok(info)) => Ok(FlowInfo {
                    channels: u16::try_from(info.channels).unwrap_or(u16::MAX),
                    sample_rate: info.sample_rate,
                    label: info.label,
                }),
                Ok(Err(e)) => Err(attach_error(e)),
                Err(e) => Err(AttachError::Failed(format!("attach task failed: {e}"))),
            }
        })
    }

    fn detach(&self, slot_key: &str) {
        // Refused while the slot records; the registry has already asked the policy.
        if let Err(e) = self.0.detach(slot_key) {
            tracing::warn!("{slot_key}: detach refused: {e}");
        }
    }
}

/// The lock rules for connection changes (SPECIFICATION.md 3.6, 10): show mode, a slot that
/// is armed, a slot that records.
pub struct RecorderPolicy {
    engine: Arc<Engine>,
    app: Arc<AppState>,
}

impl RecorderPolicy {
    pub fn new(engine: Arc<Engine>, app: Arc<AppState>) -> Self {
        Self { engine, app }
    }
}

impl ConnectionPolicy for RecorderPolicy {
    fn check_change(&self, slot_key: &str) -> Result<(), LockReason> {
        if self.app.mode() == Mode::Show {
            return Err(LockReason::ShowMode);
        }
        if self.engine.slot_armed(slot_key) {
            return Err(if self.engine.is_recording() {
                LockReason::Recording
            } else {
                LockReason::Armed
            });
        }
        Ok(())
    }
}

// ---- libmxl ---------------------------------------------------------------------------

/// Whether libmxl is loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MxlState {
    /// Readiness needs libmxl (false for `MXL_LIB_PATH=off`).
    pub required: bool,
    pub loaded: bool,
    pub error: Option<String>,
}

/// The engine of the process: on libmxl when it can be loaded. Without libmxl the engine
/// is still there (arming, naming and the rest of the service work), but opening a flow
/// fails with the reason.
pub fn engine_from_settings(cfg: &Settings) -> (Arc<Engine>, MxlState) {
    let ecfg = EngineConfig::from_settings(cfg);
    let loaded = match &cfg.mxl_lib {
        MxlLib::Off => Err((
            false,
            "libmxl loading is switched off (MXL_LIB_PATH=off)".to_string(),
        )),
        MxlLib::Linker => libmxl::load(None).map_err(|e| (true, e)),
        MxlLib::Dir(d) => libmxl::load(Some(d)).map_err(|e| (true, e)),
    };
    match loaded {
        Ok(api) => {
            let engine = Engine::with_mxl(ecfg, api.clone(), cfg.mxl_domain_scan_path.clone());
            // Pass-through needs the own output domain (SPECIFICATION.md 3.4); without
            // `MXL_OUTPUT_DOMAIN_DIR` it stays off and the status says why.
            if let Some(dir) = &cfg.mxl_output_domain_dir {
                let id = cfg
                    .mxl_output_domain_id
                    .as_deref()
                    .and_then(|t| t.trim().parse::<Uuid>().ok());
                engine.set_sink_factory(Some(Arc::new(libmxl::MxlSinkFactory::new(
                    api,
                    dir.clone(),
                    id,
                    cfg.nmos_label.clone().unwrap_or_else(|| "aRec".into()),
                    cfg.mxl_history_duration_ns,
                ))));
            }
            (
                Arc::new(engine),
                MxlState {
                    required: true,
                    loaded: true,
                    error: None,
                },
            )
        }
        Err((required, reason)) => {
            if required {
                tracing::error!("{reason}; the recorder cannot connect or record");
            }
            let engine = Engine::new(
                ecfg,
                Arc::new(libmxl::UnavailableFactory::new(reason.clone())),
                Arc::new(TaiClock),
            );
            (
                Arc::new(engine),
                MxlState {
                    required,
                    loaded: false,
                    error: Some(reason),
                },
            )
        }
    }
}

// ---- JSON views -----------------------------------------------------------------------

/// `mono`, `stereo`, `3.0`, `4.0`, `5.1`, `7.1`, `5.1.4`, `7.1.4`, else `n<N>`
/// (SPECIFICATION.md 3.6; the ids of the prototype).
pub fn format_id(channels: u16) -> String {
    match channels {
        1 => "mono".into(),
        2 => "stereo".into(),
        3 => "3.0".into(),
        4 => "4.0".into(),
        6 => "5.1".into(),
        8 => "7.1".into(),
        10 => "5.1.4".into(),
        12 => "7.1.4".into(),
        n => format!("n{n}"),
    }
}

/// dBFS of a linear level, rounded to 0.1, at least [`DB_FLOOR`].
pub fn level_db(linear: f32) -> f32 {
    let db = 20.0 * linear.log10();
    if db.is_nan() || db < DB_FLOOR {
        DB_FLOOR
    } else {
        (db * 10.0).round() / 10.0
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionJson {
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domain_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sender_id: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LevelJson {
    pub peak_db: f32,
    pub rms_db: f32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LiveJson {
    pub gap_events: u64,
    pub gap_frames: u64,
    pub overrun_frames: u64,
    pub read_errors: u64,
    pub write_errors: u64,
    pub recorded_frames: u64,
    pub buffer_fill: f32,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThruLiveJson {
    /// The output is being written now: the slot is armed, the switch is on, the flow is open.
    pub active: bool,
    pub domain_id: Option<String>,
    pub flow_id: Option<String>,
    pub frames: u64,
    pub errors: u64,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InputJson {
    pub id: String,
    pub number: u32,
    pub nmos_id: String,
    pub label: String,
    pub name: Option<String>,
    pub name_user: bool,
    pub format: Option<String>,
    pub channels: u16,
    pub armed: bool,
    pub armed_unconnected: bool,
    /// Pass-through switch (SPECIFICATION.md 3.4), on by default.
    pub thru: bool,
    /// The output flow of the pass-through (`null` without a connection).
    pub thru_live: Option<ThruLiveJson>,
    pub connection: ConnectionJson,
    pub level: Option<LevelJson>,
    pub live: Option<LiveJson>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecordingJson {
    pub take_id: String,
    pub name: String,
    pub start_index: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StatusJson {
    pub connected_channels: u16,
    pub armed_unconnected: usize,
    pub write_buffer_fill: f32,
    pub free_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EngineJson {
    pub available: bool,
    pub error: Option<String>,
    pub realtime: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StateJson {
    pub version: &'static str,
    pub mode: &'static str,
    pub engine: EngineJson,
    pub recording: Option<RecordingJson>,
    pub inputs: Vec<InputJson>,
    pub status: StatusJson,
    pub ring: RingJson,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HealthJson {
    pub ready: bool,
    pub reasons: Vec<String>,
    pub nmos: Value,
    pub state_dir: Value,
    pub library_dir: Value,
    pub libmxl: Value,
}

/// The latest levels of one slot (dBFS per channel).
#[derive(Debug, Clone, Default)]
struct Levels {
    peak_db: Vec<f32>,
    rms_db: Vec<f32>,
}

#[derive(Debug, Clone, Copy)]
struct DirHealth {
    state_ok: bool,
    library_ok: bool,
}

/// What `POST /transport/record` may carry.
#[derive(Debug, Clone, Default)]
pub struct RecordRequest {
    pub name: Option<String>,
    pub id: Option<String>,
}

/// Result of "arm all" / "disarm all".
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct ArmAllResult {
    pub changed: usize,
    pub unconnected: usize,
}

// ---- the recorder ---------------------------------------------------------------------

pub struct Recorder {
    settings: Arc<Settings>,
    monitor: Arc<Monitor>,
    mediamtx_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
    engine: Arc<Engine>,
    node: InputNode,
    inputs: Arc<Inputs>,
    app: Arc<AppState>,
    mxl: MxlState,
    state_dir: PathBuf,
    library_dir: PathBuf,
    project: Mutex<ProjectStore>,
    exports: crate::export::ExportManager,
    peaks: PeakCache,
    recording: Mutex<Option<RecordingJson>>,
    takes_total: AtomicU64,
    shutting_down: AtomicBool,
    closing: watch::Sender<bool>,
    status: Mutex<Arc<EngineStatus>>,
    levels: Mutex<Arc<HashMap<String, Levels>>>,
    derived: Mutex<HashMap<String, &'static str>>,
    events: broadcast::Sender<Arc<str>>,
    ws_clients: AtomicUsize,
    ws_send_timeout_ms: AtomicU64,
    dirs: Mutex<DirHealth>,
    ring_cfg: Mutex<RingSettings>,
    /// `Engine::ring_changes` as the sampler saw it last.
    ring_seen: AtomicU64,
}

impl Recorder {
    /// Build the NMOS node and registry on `engine`, give the engine the saved armed state.
    /// `Err` is a configuration error (exit 78), see [`InputNode::build`].
    pub fn build(
        cfg: &Settings,
        engine: Arc<Engine>,
        mxl: MxlState,
        app: Arc<AppState>,
    ) -> Result<Arc<Self>, AppError> {
        let node = InputNode::build(
            cfg,
            Deps {
                attach: Arc::new(EngineAttach(engine.clone())),
                policy: Arc::new(RecorderPolicy::new(engine.clone(), app.clone())),
                labels: None,
                thru: Some(Arc::new(EngineThru::new(cfg, engine.clone(), mxl.loaded))),
            },
        )?;
        let inputs = node.inputs().clone();
        // The saved armed state goes to the engine before the connections are restored.
        for v in inputs.snapshot() {
            if v.armed {
                let _ = engine.set_armed(&v.key, true);
            }
            let _ = engine.set_thru(&v.key, v.thru);
        }
        // Ring takes a crash left without an end are completed first, so that their
        // segments count for the window again (SPECIFICATION.md 3.1).
        for id in engine::window::recover_ring_takes(&cfg.library_dir) {
            tracing::warn!("ring take {id} was not finished and has been completed");
        }
        let ring_cfg = ring::load(&cfg.state_dir.join(ring::RING_FILE)).unwrap_or_else(|e| {
            tracing::error!("{e}; ring recording starts with its defaults");
            RingSettings::default()
        });
        let exports = crate::export::ExportManager::new(
            crate::export::ExportConfig::new(cfg.export_dir()),
            Arc::new(exports::EngineProbe(engine.clone())),
        );
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        let (closing, _) = watch::channel(false);
        let status = Arc::new(engine.status());
        let monitor = Monitor::new(cfg, engine.clone());
        let (project, project_warning) = ProjectStore::load(&cfg.state_dir.join(PROJECT_FILE));
        if let Some(w) = project_warning {
            tracing::warn!("{w}");
        }
        let recorder = Arc::new(Self {
            settings: Arc::new(cfg.clone()),
            monitor,
            mediamtx_task: Mutex::new(None),
            engine,
            node,
            inputs,
            app,
            mxl,
            state_dir: cfg.state_dir.clone(),
            library_dir: cfg.library_dir.clone(),
            project: Mutex::new(project),
            exports,
            peaks: PeakCache::new(cfg.state_dir.join("peaks")),
            recording: Mutex::new(None),
            takes_total: AtomicU64::new(0),
            shutting_down: AtomicBool::new(false),
            closing,
            status: Mutex::new(status),
            levels: Mutex::new(Arc::new(HashMap::new())),
            derived: Mutex::new(HashMap::new()),
            events,
            ws_clients: AtomicUsize::new(0),
            ws_send_timeout_ms: AtomicU64::new(DEFAULT_WS_SEND_TIMEOUT.as_millis() as u64),
            dirs: Mutex::new(DirHealth {
                state_ok: true,
                library_ok: true,
            }),
            ring_cfg: Mutex::new(ring_cfg),
            ring_seen: AtomicU64::new(0),
        });
        recorder.check_dirs();
        recorder.project_sync();
        let weak = Arc::downgrade(&recorder);
        recorder.exports.set_sink(Arc::new(move |v| {
            if let Some(r) = weak.upgrade() {
                r.publish(v);
            }
        }));
        let weak = Arc::downgrade(&recorder);
        recorder.app.set_metrics_provider(Arc::new(move || {
            weak.upgrade()
                .map(|r| r.render_metrics())
                .unwrap_or_default()
        }));
        Ok(recorder)
    }

    pub fn node(&self) -> &InputNode {
        &self.node
    }

    pub fn inputs(&self) -> &Arc<Inputs> {
        &self.inputs
    }

    pub fn engine(&self) -> &Arc<Engine> {
        &self.engine
    }

    pub fn app(&self) -> &Arc<AppState> {
        &self.app
    }

    /// Start the sampler thread and the task that turns registry events into messages.
    /// Call once, inside the runtime, after the node's connections were restored.
    pub fn start_background(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        std::thread::Builder::new()
            .name("arec-sampler".into())
            .spawn(move || sampler(weak))
            .expect("spawn sampler thread");
        let weak = Arc::downgrade(self);
        let rx = self.inputs.subscribe();
        tokio::spawn(input_events(weak, rx));
        // NMOS senders of the pass-through (3.4): after the connections were restored.
        self.node.spawn_sender_sync();
        self.spawn_autosave();
    }

    /// `/readyz` follows this loop: registry, directories, libmxl (SPECIFICATION.md 12.1).
    pub fn spawn_readiness(self: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        let weak = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut last_dirs = Instant::now();
            loop {
                let Some(r) = weak.upgrade() else { return };
                if last_dirs.elapsed() >= DIR_CHECK_EVERY {
                    last_dirs = Instant::now();
                    let probe = r.clone();
                    let _ = tokio::task::spawn_blocking(move || probe.check_dirs()).await;
                }
                let reasons = r.ready_reasons();
                r.app.set_ready(reasons.is_empty());
                r.app
                    .set_not_ready_reason((!reasons.is_empty()).then(|| reasons.join("; ")));
                drop(r);
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
    }

    // ---- health -----------------------------------------------------------------------

    fn check_dirs(&self) {
        let state_ok = crate::state::check_state_dir(&self.state_dir).is_ok();
        let library_ok = probe_dir(&self.library_dir);
        *lock(&self.dirs) = DirHealth {
            state_ok,
            library_ok,
        };
    }

    /// Why the recorder is not ready; empty when it is.
    pub fn ready_reasons(&self) -> Vec<String> {
        let mut reasons = Vec::new();
        if !self.node.is_ready() {
            reasons.push("the NMOS registry has not accepted the node yet".to_string());
        }
        let d = *lock(&self.dirs);
        if !d.state_ok {
            reasons.push("STATE_DIR is not writable".to_string());
        }
        if !d.library_ok {
            reasons.push("LIBRARY_DIR is not writable".to_string());
        }
        if self.mxl.required && !self.mxl.loaded {
            reasons.push(
                self.mxl
                    .error
                    .clone()
                    .unwrap_or_else(|| "libmxl is not loaded".into()),
            );
        }
        reasons
    }

    pub fn health(&self) -> HealthJson {
        let reasons = self.ready_reasons();
        let d = *lock(&self.dirs);
        let n = self.node.node();
        HealthJson {
            ready: reasons.is_empty(),
            reasons,
            nmos: json!({"required": n.registration_required(), "registered": n.is_registered()}),
            state_dir: json!({"writable": d.state_ok}),
            library_dir: json!({"writable": d.library_ok}),
            libmxl: json!({
                "required": self.mxl.required,
                "loaded": self.mxl.loaded,
                "error": self.mxl.error,
            }),
        }
    }

    // ---- views ------------------------------------------------------------------------

    fn input_json(&self, v: &SlotView) -> InputJson {
        let status = lock(&self.status).clone();
        let levels = lock(&self.levels).clone();
        self.input_json_with(v, &status, &levels)
    }

    fn input_json_with(
        &self,
        v: &SlotView,
        status: &EngineStatus,
        levels: &HashMap<String, Levels>,
    ) -> InputJson {
        let live_slot = status.slots.iter().find(|s| s.slot == v.key && s.connected);
        let (state, domain, flow, sender, channels) = match &v.connection {
            Connection::Disconnected => ("disconnected", None, None, None, 0),
            Connection::Pending(t) => (
                "pending",
                Some(t.domain_id),
                Some(t.flow_id),
                t.sender_id,
                0,
            ),
            Connection::Connected { target: t, info } => {
                // No engine entry yet counts as connected; "no signal" needs evidence.
                let s = match live_slot {
                    Some(l) if !l.signal => "no_signal",
                    _ => "connected",
                };
                (
                    s,
                    Some(t.domain_id),
                    Some(t.flow_id),
                    t.sender_id,
                    info.channels,
                )
            }
        };
        let connected = channels > 0;
        let level = connected
            .then(|| levels.get(&v.key))
            .flatten()
            .map(|l| LevelJson {
                peak_db: l.peak_db.iter().copied().fold(DB_FLOOR, f32::max),
                rms_db: l.rms_db.iter().copied().fold(DB_FLOOR, f32::max),
            });
        let live = live_slot.filter(|_| connected).map(|l| LiveJson {
            gap_events: l.gap_events,
            gap_frames: l.gap_frames,
            overrun_frames: l.overrun_frames,
            read_errors: l.read_errors,
            write_errors: l.write_errors,
            recorded_frames: l.recorded_frames,
            buffer_fill: l.buffer_fill,
            last_error: l.last_error.clone(),
        });
        InputJson {
            id: v.key.clone(),
            number: v.number,
            nmos_id: self
                .node
                .node()
                .resource_id(ResourceType::Receiver, &v.key)
                .to_string(),
            label: nmos::receiver_label(&self.node.node().settings().label, v.number),
            name: v.name.clone(),
            name_user: v.name_user_set,
            format: connected.then(|| format_id(channels)),
            channels,
            armed: v.armed,
            armed_unconnected: v.armed && !connected,
            thru: v.thru,
            thru_live: live_slot.filter(|_| connected).map(|l| ThruLiveJson {
                active: l.thru_active,
                domain_id: l.thru_flow.map(|f| f.0.to_string()),
                flow_id: l.thru_flow.map(|f| f.1.to_string()),
                frames: l.thru_frames,
                errors: l.thru_errors,
                last_error: l.thru_error.clone(),
            }),
            connection: ConnectionJson {
                state,
                domain_id: domain.map(|d| d.to_string()),
                flow_id: flow.map(|d| d.to_string()),
                sender_id: sender.map(|d| d.to_string()),
            },
            level,
            live,
        }
    }

    pub fn input(&self, key: &str) -> Option<InputJson> {
        self.inputs.get(key).map(|v| self.input_json(&v))
    }

    pub fn inputs_json(&self) -> Vec<InputJson> {
        let status = lock(&self.status).clone();
        let levels = lock(&self.levels).clone();
        self.inputs
            .snapshot()
            .iter()
            .map(|v| self.input_json_with(v, &status, &levels))
            .collect()
    }

    pub fn status_json(&self) -> StatusJson {
        let status = lock(&self.status).clone();
        let views = self.inputs.snapshot();
        StatusJson {
            connected_channels: self.inputs.connected_channels(),
            armed_unconnected: views
                .iter()
                .filter(|v| v.armed && !matches!(v.connection, Connection::Connected { .. }))
                .count(),
            write_buffer_fill: status.write_buffer_fill,
            free_bytes: status.free_bytes,
        }
    }

    pub fn state_json(&self) -> StateJson {
        // Every lock is taken and released on its own: a guard that lives to the end of
        // the struct literal would deadlock with the locks inside `inputs_json`.
        let realtime = lock(&self.status).realtime.is_realtime();
        let recording = lock(&self.recording).clone();
        let inputs = self.inputs_json();
        let status = self.status_json();
        StateJson {
            version: VERSION,
            mode: self.app.mode().as_str(),
            engine: EngineJson {
                available: self.mxl.loaded,
                error: self.mxl.error.clone(),
                realtime,
            },
            recording,
            inputs,
            status,
            ring: self.ring_json(),
        }
    }

    /// The ring recording setting and the state of the window (SPECIFICATION.md 3.1).
    pub fn ring_json(&self) -> RingJson {
        let cfg = *lock(&self.ring_cfg);
        let status = lock(&self.status).clone();
        let armed_channels: usize = status
            .slots
            .iter()
            .filter(|s| s.armed && s.connected)
            .map(|s| s.channels)
            .sum();
        ring::view(
            &cfg,
            &self.engine.ring_status(),
            armed_channels as u64,
            status.free_bytes,
        )
    }

    /// Change the ring recording setting. Refused in show mode and while a take runs.
    pub async fn put_ring(&self, patch: RingPatch) -> Result<RingJson, ApiError> {
        self.check_live()?;
        if self.app.mode() == Mode::Show {
            return Err(ApiError::conflict(
                "show_mode",
                "ring recording is locked in show mode",
            ));
        }
        if self.engine.is_recording() {
            return Err(ApiError::conflict(
                "recording",
                "ring recording cannot be changed while a take is recording",
            ));
        }
        let path = self.state_dir.join(ring::RING_FILE);
        let changed = {
            let mut cfg = lock(&self.ring_cfg);
            let next = cfg.apply(&patch).map_err(ApiError::invalid)?;
            if next != *cfg {
                ring::save(&path, &next).map_err(ApiError::internal)?;
                *cfg = next;
                true
            } else {
                false
            }
        };
        let view = self.ring_json();
        if changed {
            self.publish(json!({"type": "ring", "event": "config", "ring": view}));
        }
        Ok(view)
    }

    /// Set the take status "good" (take level, SPECIFICATION.md 5.1).
    pub async fn patch_take(&self, id: &str, good: bool) -> Result<TakeJson, ApiError> {
        self.check_live()?;
        if lock(&self.recording)
            .as_ref()
            .is_some_and(|r| r.take_id == id)
        {
            return Err(ApiError::conflict(
                "take_running",
                "the take is being recorded; stop it first",
            ));
        }
        let (dir, id2) = (self.library_dir.clone(), id.to_string());
        let found = tokio::task::spawn_blocking(move || takes::set_good(&dir, &id2, good))
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(|e| ApiError::internal(format!("changing the take failed: {e}")))?;
        if !found {
            return Err(ApiError::not_found(format!("there is no take {id}")));
        }
        self.take(id).await
    }

    pub fn recording(&self) -> Option<RecordingJson> {
        lock(&self.recording).clone()
    }

    pub fn mode(&self) -> Mode {
        self.app.mode()
    }

    // ---- events -----------------------------------------------------------------------

    /// Messages for WebSocket clients. Subscribe before reading the state, so no change
    /// falls between the two.
    pub fn subscribe(&self) -> broadcast::Receiver<Arc<str>> {
        self.events.subscribe()
    }

    pub(crate) fn publish(&self, v: Value) {
        self.publish_raw(Arc::from(v.to_string()));
    }

    /// `send` never waits; without receivers it only drops the message.
    pub(crate) fn publish_raw(&self, message: Arc<str>) {
        let _ = self.events.send(message);
    }

    /// Counts a WebSocket client until the guard is dropped.
    pub fn ws_guard(self: &Arc<Self>) -> WsGuard {
        self.ws_clients.fetch_add(1, Ordering::Relaxed);
        WsGuard(self.clone())
    }

    pub fn ws_clients(&self) -> usize {
        self.ws_clients.load(Ordering::Relaxed)
    }

    /// How long a write to a WebSocket client may take before the client is cut off.
    pub fn ws_send_timeout(&self) -> Duration {
        Duration::from_millis(self.ws_send_timeout_ms.load(Ordering::Relaxed))
    }

    pub fn set_ws_send_timeout(&self, t: Duration) {
        self.ws_send_timeout_ms
            .store(t.as_millis() as u64, Ordering::Relaxed);
    }

    /// Resolves to `true` once the shutdown has begun (the WebSocket handlers close).
    pub fn closing(&self) -> watch::Receiver<bool> {
        self.closing.subscribe()
    }

    fn input_event(&self, event: &str, key: &str) {
        let input = self.input(key);
        self.publish(json!({"type": "input", "event": event, "id": key, "input": input}));
    }

    fn on_input_event(&self, ev: InputEvent) {
        self.on_input_event_inner(ev);
        self.project_sync();
    }

    fn on_input_event_inner(&self, ev: InputEvent) {
        match ev {
            InputEvent::SlotCreated { key } => self.input_event("created", &key),
            InputEvent::SlotRemoved { key } => {
                lock(&self.derived).remove(&key);
                self.publish(
                    json!({"type": "input", "event": "removed", "id": key, "input": null}),
                );
            }
            InputEvent::Connected { key, .. } => {
                self.sync_name(&key);
                self.input_event("connected", &key);
            }
            InputEvent::Pending { key } => self.input_event("pending", &key),
            InputEvent::Disconnected { key } => self.input_event("disconnected", &key),
            InputEvent::NameChanged { key, .. } => {
                self.sync_name(&key);
                self.input_event("renamed", &key);
            }
            InputEvent::ArmedChanged { key, .. } => self.input_event("armed", &key),
            InputEvent::ThruChanged { key, .. } => self.input_event("thru", &key),
        }
    }

    /// The engine writes the track name into the files (iXML): keep it the same.
    fn sync_name(&self, key: &str) {
        if let Some(name) = self.inputs.get(key).and_then(|v| v.name) {
            self.engine.set_slot_name(key, &name);
        }
    }

    // ---- commands ---------------------------------------------------------------------

    fn check_live(&self) -> Result<(), ApiError> {
        if self.shutting_down.load(Ordering::SeqCst) {
            Err(ApiError::shutting_down())
        } else {
            Ok(())
        }
    }

    fn check_engine(&self) -> Result<(), ApiError> {
        if self.mxl.loaded {
            return Ok(());
        }
        Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "engine_unavailable",
            self.mxl
                .error
                .clone()
                .unwrap_or_else(|| "libmxl is not loaded".into()),
        ))
    }

    pub async fn create_input(&self) -> Result<InputJson, ApiError> {
        self.check_live()?;
        let node = self.node.clone();
        let view = tokio::task::spawn_blocking(move || node.create_slot())
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(|e| ApiError::internal(e.to_string()))?;
        Ok(self.input_json(&view))
    }

    pub async fn remove_input(&self, key: &str) -> Result<(), ApiError> {
        self.check_live()?;
        if self.inputs.get(key).is_none() {
            return Err(ApiError::not_found(format!("there is no input {key}")));
        }
        let node = self.node.clone();
        let k = key.to_string();
        tokio::task::spawn_blocking(move || node.remove_slot(&k))
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(|RemoveError::Refused(e)| ApiError::from(e))?;
        let (engine, k) = (self.engine.clone(), key.to_string());
        let _ = tokio::task::spawn_blocking(move || engine.forget_slot(&k)).await;
        Ok(())
    }

    /// Change name and/or armed state. `name`: `Some(Some(text))` sets the user name,
    /// `Some(None)` releases it. Nothing is changed when an argument is invalid.
    pub async fn patch_input(
        &self,
        key: &str,
        name: Option<Option<String>>,
        armed: Option<bool>,
        thru: Option<bool>,
    ) -> Result<InputJson, ApiError> {
        self.check_live()?;
        if self.inputs.get(key).is_none() {
            return Err(ApiError::not_found(format!("there is no input {key}")));
        }
        let name = match name {
            Some(Some(n)) => Some(Some(validate_name(&n)?)),
            other => other,
        };
        match name {
            Some(Some(n)) => {
                self.inputs.set_user_name(key, Some(n.clone()))?;
                self.engine.set_slot_name(key, &n);
            }
            Some(None) => self.inputs.set_user_name(key, None)?,
            None => {}
        }
        if let Some(a) = armed {
            self.set_armed(key, a)?;
        }
        // Pass-through can be switched in show mode and during a take (SPECIFICATION.md 3.4).
        if let Some(t) = thru {
            self.engine.set_thru(key, t).map_err(engine_error)?;
            self.inputs.set_thru(key, t)?;
        }
        self.input(key)
            .ok_or_else(|| ApiError::not_found(format!("there is no input {key}")))
    }

    fn set_armed(&self, key: &str, armed: bool) -> Result<bool, ApiError> {
        self.engine.set_armed(key, armed).map_err(engine_error)?;
        Ok(self.inputs.set_armed(key, armed)?)
    }

    /// "Arm all" / "Disarm all". Refused while recording (SPECIFICATION.md 6.5). Never
    /// blocked by missing connections: their number is reported.
    pub async fn arm_all(&self, armed: bool) -> Result<ArmAllResult, ApiError> {
        self.check_live()?;
        if self.engine.is_recording() {
            return Err(LockReason::Recording.into());
        }
        let mut changed = 0;
        for key in self.inputs.keys() {
            if self.set_armed(&key, armed)? {
                changed += 1;
            }
        }
        Ok(ArmAllResult {
            changed,
            unconnected: self.status_json().armed_unconnected,
        })
    }

    pub fn set_mode(&self, mode: Mode) -> Result<(), ApiError> {
        self.check_live()?;
        if self.app.mode() != mode {
            self.app.set_mode(mode);
            self.publish(json!({"type": "mode", "mode": mode.as_str()}));
        }
        Ok(())
    }

    pub async fn start_recording(&self, req: RecordRequest) -> Result<RecordingJson, ApiError> {
        self.check_live()?;
        self.check_engine()?;
        let id = match req.id {
            Some(id) => TakeId::new(id).map_err(|e| ApiError::invalid(e.to_string()))?,
            None => TakeId::from(Uuid::new_v4()),
        };
        let name = match req.name {
            Some(n) => validate_name(&n)?,
            None => format!("Take {}", &id.as_str()[..id.as_str().len().min(8)]),
        };
        let engine = self.engine.clone();
        let (tid, tname) = (id.clone(), name.clone());
        let spec = lock(&self.ring_cfg).spec();
        let start_index = tokio::task::spawn_blocking(move || {
            engine.start_take_with(tid, &tname, spec)?;
            Ok::<u64, engine::Error>(
                engine
                    .status()
                    .take
                    .map(|t| t.start_index)
                    .unwrap_or_default(),
            )
        })
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(engine_error)?;
        let rec = RecordingJson {
            take_id: id.as_str().to_string(),
            name,
            start_index,
        };
        *lock(&self.recording) = Some(rec.clone());
        self.publish(json!({"type": "recording", "recording": rec, "take": null}));
        Ok(rec)
    }

    pub async fn stop_recording(&self) -> Result<TakeJson, ApiError> {
        self.check_live()?;
        let engine = self.engine.clone();
        let summary = tokio::task::spawn_blocking(move || engine.stop_take())
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(engine_error)?;
        Ok(self.finish_take(summary.id.as_str()))
    }

    /// The take is closed: clear the recording state, count it and announce it.
    fn finish_take(&self, id: &str) -> TakeJson {
        *lock(&self.recording) = None;
        self.takes_total.fetch_add(1, Ordering::Relaxed);
        let take = takes::read(&self.library_dir, id).unwrap_or_else(|| TakeJson {
            id: id.to_string(),
            name: String::new(),
            created_unix: 0,
            complete: true,
            start_index: 0,
            sample_rate: 48_000,
            file_format: String::new(),
            duration_frames: None,
            ring: false,
            good: false,
            recovered: false,
            files: Vec::new(),
        });
        self.publish(json!({"type": "recording", "recording": null, "take": take}));
        self.project_place_take(&take);
        take
    }

    pub async fn takes(&self) -> Vec<TakeJson> {
        let dir = self.library_dir.clone();
        tokio::task::spawn_blocking(move || takes::list(&dir))
            .await
            .unwrap_or_default()
    }

    pub async fn take(&self, id: &str) -> Result<TakeJson, ApiError> {
        let (dir, id2) = (self.library_dir.clone(), id.to_string());
        tokio::task::spawn_blocking(move || takes::read(&dir, &id2))
            .await
            .ok()
            .flatten()
            .ok_or_else(|| ApiError::not_found(format!("there is no take {id}")))
    }

    pub async fn delete_take(&self, id: &str) -> Result<(), ApiError> {
        self.check_live()?;
        if lock(&self.recording)
            .as_ref()
            .is_some_and(|r| r.take_id == id)
        {
            return Err(ApiError::conflict(
                "take_running",
                "the take is being recorded; stop it first",
            ));
        }
        let (dir, id2) = (self.library_dir.clone(), id.to_string());
        let deleted = tokio::task::spawn_blocking(move || takes::delete(&dir, &id2))
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(|e| ApiError::internal(format!("deleting the take failed: {e}")))?;
        if deleted {
            self.project_forget_take(id);
            Ok(())
        } else {
            Err(ApiError::not_found(format!("there is no take {id}")))
        }
    }

    // ---- shutdown ---------------------------------------------------------------------

    /// The shutdown has begun: refuse changes, tell the WebSocket handlers to close.
    pub fn begin_shutdown(&self) {
        self.shutting_down.store(true, Ordering::SeqCst);
        self.monitor.stop_all();
        let _ = self.closing.send(true);
    }

    /// Close the running take (files complete) and stop the engine, within `timeout`.
    /// Call [`Recorder::begin_shutdown`] first.
    pub async fn shutdown(&self, timeout: Duration) {
        self.begin_shutdown();
        // The built-in MediaMTX stops with the closing signal (V8).
        let mediamtx = lock(&self.mediamtx_task).take();
        if let Some(task) = mediamtx {
            if tokio::time::timeout(timeout, task).await.is_err() {
                tracing::warn!("the MediaMTX child did not stop within the shutdown timeout");
            }
        }
        // A running export stops at its next block.
        self.exports.shutdown();
        let running = lock(&self.recording).as_ref().map(|r| r.take_id.clone());
        let engine = self.engine.clone();
        let job = tokio::task::spawn_blocking(move || engine.shutdown());
        if tokio::time::timeout(timeout, job).await.is_err() {
            tracing::warn!("the engine did not stop within the shutdown timeout");
        } else if let Some(id) = running {
            self.finish_take(&id);
        }
        // The project is saved last, so it holds the clips of the take that was just closed.
        if let Err(e) = self.project_flush() {
            tracing::warn!("saving the project failed: {e}");
        }
    }

    // ---- metrics ----------------------------------------------------------------------

    /// The metrics of the recorder (SPECIFICATION.md 12.1, names are a proposal).
    pub fn render_metrics(&self) -> String {
        use std::fmt::Write;
        let status = lock(&self.status).clone();
        let views = self.inputs.snapshot();
        let mut out = String::new();
        let mut gauge = |name: &str, help: &str, kind: &str, value: String| {
            let _ = writeln!(
                out,
                "# HELP mxl_recorder_{name} {help}\n# TYPE mxl_recorder_{name} {kind}\nmxl_recorder_{name} {value}"
            );
        };
        gauge(
            "realtime",
            "1 when real-time scheduling is in force for all reader threads.",
            "gauge",
            u8::from(status.realtime.is_realtime()).to_string(),
        );
        gauge(
            "engine_available",
            "1 when libmxl is loaded.",
            "gauge",
            u8::from(self.mxl.loaded).to_string(),
        );
        gauge(
            "nmos_registered",
            "1 while the NMOS registry holds the node.",
            "gauge",
            u8::from(self.node.node().is_registered()).to_string(),
        );
        gauge(
            "recording",
            "1 while a take is running.",
            "gauge",
            u8::from(lock(&self.recording).is_some()).to_string(),
        );
        gauge(
            "takes_total",
            "Takes completed since the process started.",
            "counter",
            self.takes_total.load(Ordering::Relaxed).to_string(),
        );
        gauge(
            "inputs",
            "Number of input slots.",
            "gauge",
            views.len().to_string(),
        );
        gauge(
            "inputs_armed",
            "Number of armed inputs.",
            "gauge",
            views.iter().filter(|v| v.armed).count().to_string(),
        );
        gauge(
            "connected_channels",
            "Channels of all connected inputs (at most 64).",
            "gauge",
            self.inputs.connected_channels().to_string(),
        );
        gauge(
            "write_buffer_fill",
            "Fill of the fullest ring buffer, 0 to 1.",
            "gauge",
            format!("{}", status.write_buffer_fill),
        );
        if let Some(free) = status.free_bytes {
            gauge(
                "free_bytes",
                "Free bytes on the volume of LIBRARY_DIR.",
                "gauge",
                free.to_string(),
            );
        }
        let ring = self.ring_json();
        gauge(
            "ring_enabled",
            "1 when ring recording is switched on.",
            "gauge",
            u8::from(ring.config.on).to_string(),
        );
        gauge(
            "ring_active",
            "1 while a ring take is running.",
            "gauge",
            u8::from(ring.status.active).to_string(),
        );
        gauge(
            "ring_window_seconds",
            "Audio held by the ring window (all ring takes), in seconds.",
            "gauge",
            format!("{}", ring.status.window_frames as f64 / 48_000.0),
        );
        gauge(
            "ring_window_bytes",
            "Bytes of the files of the ring window.",
            "gauge",
            ring.status.window_bytes.to_string(),
        );
        gauge(
            "ring_segments",
            "Segments in the ring window.",
            "gauge",
            ring.status.segments.to_string(),
        );
        gauge(
            "ring_pruned_segments_total",
            "Segments deleted by ring recording since the process started.",
            "counter",
            ring.status.pruned_segments.to_string(),
        );
        gauge(
            "ring_limit_exceeded",
            "1 when the window is over its limit and nothing deletable is left.",
            "gauge",
            u8::from(ring.status.limit_exceeded).to_string(),
        );
        gauge(
            "websocket_clients",
            "Connected WebSocket clients.",
            "gauge",
            self.ws_clients().to_string(),
        );
        gauge(
            "monitor_sessions",
            "Running monitoring sessions.",
            "gauge",
            self.monitor.session_count().to_string(),
        );
        gauge(
            "monitor_dropped_frames_total",
            "10 ms blocks the monitoring branch skipped because it fell behind.",
            "counter",
            self.monitor.dropped_frames().to_string(),
        );
        if self.monitor.builtin() {
            let child = self.monitor.child().status();
            gauge(
                "mediamtx_running",
                "1 while the built-in MediaMTX runs.",
                "gauge",
                u8::from(child.running).to_string(),
            );
            gauge(
                "mediamtx_restarts_total",
                "Restarts of the built-in MediaMTX.",
                "counter",
                child.restarts.to_string(),
            );
        }
        let live: Vec<_> = status.slots.iter().filter(|s| s.connected).collect();
        if !live.is_empty() {
            let mut family = |name: &str, help: &str, f: &dyn Fn(&engine::SlotStatus) -> u64| {
                let _ = writeln!(
                    out,
                    "# HELP mxl_recorder_{name} {help}\n# TYPE mxl_recorder_{name} counter"
                );
                for s in &live {
                    let _ = writeln!(out, "mxl_recorder_{name}{{input=\"{}\"}} {}", s.slot, f(s));
                }
            };
            family("gap_events_total", "Gaps of the source per input.", &|s| {
                s.gap_events
            });
            family(
                "gap_frames_total",
                "Frames in those gaps (silence).",
                &|s| s.gap_frames,
            );
            family(
                "overrun_frames_total",
                "Frames the writer thread picked up too late.",
                &|s| s.overrun_frames,
            );
            family(
                "thru_frames_total",
                "Frames written to the pass-through output flow per input.",
                &|s| s.thru_frames,
            );
            family(
                "thru_errors_total",
                "Errors of the pass-through output per input.",
                &|s| s.thru_errors,
            );
            let _ = writeln!(
                out,
                "# HELP mxl_recorder_thru_active 1 while the pass-through output is written.\n# TYPE mxl_recorder_thru_active gauge"
            );
            for s in &live {
                let _ = writeln!(
                    out,
                    "mxl_recorder_thru_active{{input=\"{}\"}} {}",
                    s.slot,
                    u8::from(s.thru_active)
                );
            }
            let _ = writeln!(
                out,
                "# HELP mxl_recorder_errors_total Errors per input and cause.\n# TYPE mxl_recorder_errors_total counter"
            );
            for s in &live {
                for (cause, n) in [("read", s.read_errors), ("write", s.write_errors)] {
                    let _ = writeln!(
                        out,
                        "mxl_recorder_errors_total{{input=\"{}\",cause=\"{cause}\"}} {n}",
                        s.slot
                    );
                }
            }
        }
        out
    }

    // ---- sampler ----------------------------------------------------------------------

    /// One step of the sampler (called every 50 ms by its thread, exposed for tests).
    pub fn sample(&self, tick: u64) {
        let meters = self.engine.meters();
        let mut levels = HashMap::new();
        for slot in &meters.slots {
            levels.insert(
                slot.slot.clone(),
                Levels {
                    peak_db: slot.channels.iter().map(|c| level_db(c.peak)).collect(),
                    rms_db: slot.channels.iter().map(|c| level_db(c.rms)).collect(),
                },
            );
        }
        if !levels.is_empty() && self.events.receiver_count() > 0 {
            let inputs: serde_json::Map<String, Value> = levels
                .iter()
                .map(|(k, l)| (k.clone(), json!({"peakDb": l.peak_db, "rmsDb": l.rms_db})))
                .collect();
            self.publish(json!({"type": "meters", "inputs": inputs}));
        }
        *lock(&self.levels) = Arc::new(levels);

        if !tick.is_multiple_of(STATUS_EVERY) {
            return;
        }
        *lock(&self.status) = Arc::new(self.engine.status());
        self.announce_state_changes();
        let changes = self.engine.ring_changes();
        if self.ring_seen.swap(changes, Ordering::Relaxed) != changes {
            self.publish(json!({"type": "ring", "event": "segment", "ring": self.ring_json()}));
        }
        if tick.is_multiple_of(STATUS_SEND_EVERY) && self.events.receiver_count() > 0 {
            let live: serde_json::Map<String, Value> = self
                .inputs
                .snapshot()
                .iter()
                .filter_map(|v| {
                    let j = self.input_json(v);
                    j.live
                        .map(|l| (v.key.clone(), json!({"live": l, "thruLive": j.thru_live})))
                })
                .collect();
            self.publish(json!({
                "type": "status", "status": self.status_json(), "inputs": live,
                "ring": self.ring_json().status,
            }));
        }
    }

    /// `connected` and `no_signal` change without a registry event: announce them.
    fn announce_state_changes(&self) {
        let now: Vec<(String, &'static str)> = self
            .inputs_json()
            .into_iter()
            .map(|i| (i.id, i.connection.state))
            .collect();
        let mut changed = Vec::new();
        {
            let mut d = lock(&self.derived);
            for (k, s) in &now {
                let s = *s;
                if d.insert(k.clone(), s).is_some_and(|old| old != s) {
                    changed.push(k.clone());
                }
            }
            d.retain(|k, _| now.iter().any(|(n, _)| n == k));
        }
        for k in changed {
            self.input_event("state", &k);
        }
    }
}

/// Keeps the number of WebSocket clients.
pub struct WsGuard(Arc<Recorder>);

impl Drop for WsGuard {
    fn drop(&mut self) {
        self.0.ws_clients.fetch_sub(1, Ordering::Relaxed);
    }
}

fn sampler(weak: Weak<Recorder>) {
    let mut tick = 0u64;
    loop {
        std::thread::sleep(SAMPLE_INTERVAL);
        let Some(r) = weak.upgrade() else { return };
        r.sample(tick);
        tick += 1;
    }
}

/// The pass-through side of the NMOS senders: the own output domain and the engine's
/// switch (SPECIFICATION.md 3.4).
struct EngineThru {
    engine: Arc<Engine>,
    /// `MXL_OUTPUT_DOMAIN_DIR` (with the id and label the sink factory uses), only when
    /// libmxl is loaded: without it nothing is written.
    domain: Option<(PathBuf, Option<Uuid>, String, u64)>,
    found: Mutex<Option<Uuid>>,
}

impl EngineThru {
    fn new(cfg: &Settings, engine: Arc<Engine>, mxl_loaded: bool) -> Self {
        let domain = cfg
            .mxl_output_domain_dir
            .clone()
            .filter(|_| mxl_loaded)
            .map(|dir| {
                (
                    dir,
                    cfg.mxl_output_domain_id
                        .as_deref()
                        .and_then(|t| t.trim().parse::<Uuid>().ok()),
                    cfg.nmos_label.clone().unwrap_or_else(|| "aRec".into()),
                    cfg.mxl_history_duration_ns,
                )
            });
        Self {
            engine,
            domain,
            found: Mutex::new(None),
        }
    }
}

impl crate::senders::ThruOutput for EngineThru {
    fn domain_id(&self) -> Option<Uuid> {
        let (dir, id, label, history) = self.domain.as_ref()?;
        let mut found = self.found.lock().unwrap_or_else(|e| e.into_inner());
        if found.is_none() {
            *found = engine::libmxl::ensure_output_domain(dir, *id, label, *history).ok();
        }
        *found
    }

    fn set_thru(&self, slot_key: &str, on: bool) -> Result<(), String> {
        self.engine
            .set_thru(slot_key, on)
            .map_err(|e| e.to_string())
    }
}

async fn input_events(weak: Weak<Recorder>, mut rx: broadcast::Receiver<InputEvent>) {
    loop {
        match rx.recv().await {
            Ok(ev) => {
                let Some(r) = weak.upgrade() else { return };
                r.on_input_event(ev);
            }
            Err(broadcast::error::RecvError::Lagged(_)) => {
                // Events were lost: clients need the whole state again.
                let Some(r) = weak.upgrade() else { return };
                r.publish(json!({"type": "state", "state": r.state_json()}));
            }
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

/// Name rules (SPECIFICATION.md 12.2): 1 to 128 characters after trimming, no control
/// characters. Returns the trimmed name.
pub fn validate_name(name: &str) -> Result<String, ApiError> {
    let n = name.trim();
    if n.is_empty() {
        return Err(ApiError::invalid("the name must not be empty"));
    }
    if n.chars().count() > MAX_NAME_CHARS {
        return Err(ApiError::invalid(format!(
            "the name is longer than {MAX_NAME_CHARS} characters"
        )));
    }
    if n.chars().any(char::is_control) {
        return Err(ApiError::invalid(
            "the name must not contain control characters",
        ));
    }
    Ok(n.to_string())
}

/// Create the directory if needed and prove it is writable.
fn probe_dir(dir: &Path) -> bool {
    let probe = dir.join(".write-probe");
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&probe, b"ok"))
        .and_then(|()| std::fs::remove_file(&probe))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_follow_the_channel_count_table() {
        let want = [
            (1, "mono"),
            (2, "stereo"),
            (3, "3.0"),
            (4, "4.0"),
            (5, "n5"),
            (6, "5.1"),
            (7, "n7"),
            (8, "7.1"),
            (9, "n9"),
            (10, "5.1.4"),
            (11, "n11"),
            (12, "7.1.4"),
            (64, "n64"),
        ];
        for (n, f) in want {
            assert_eq!(format_id(n), f, "{n}");
        }
    }

    #[test]
    fn levels_are_dbfs_with_a_floor() {
        assert_eq!(level_db(1.0), 0.0);
        assert_eq!(level_db(0.5), -6.0);
        assert_eq!(level_db(0.0), DB_FLOOR);
        assert_eq!(level_db(1e-9), DB_FLOOR);
        assert_eq!(level_db(f32::NAN), DB_FLOOR);
        assert_eq!(level_db(2.0), 6.0);
    }

    #[test]
    fn names_are_trimmed_and_checked() {
        assert_eq!(validate_name("  Kick  ").unwrap(), "Kick");
        assert_eq!(validate_name("   ").unwrap_err().code, "invalid_request");
        assert!(validate_name("a\nb").is_err());
        assert!(validate_name(&"x".repeat(128)).is_ok());
        assert!(validate_name(&"x".repeat(129)).is_err());
        // Characters, not bytes.
        assert!(validate_name(&"ä".repeat(128)).is_ok());
    }

    #[test]
    fn lock_reasons_map_to_409_codes() {
        for (r, code) in [
            (LockReason::ShowMode, "show_mode"),
            (LockReason::Armed, "armed"),
            (LockReason::Recording, "recording"),
        ] {
            let e = ApiError::from(r);
            assert_eq!((e.status, e.code), (StatusCode::CONFLICT, code));
        }
        let e = ApiError::from(InputError::UnknownSlot("in-1".into()));
        assert_eq!(e.status, StatusCode::NOT_FOUND);
    }

    fn cfg(pairs: &[(&str, &str)]) -> Settings {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Settings::from_sources(move |k| m.get(k).cloned(), None).unwrap()
    }

    #[test]
    fn without_libmxl_the_engine_exists_and_the_reason_is_kept() {
        let (_, off) = engine_from_settings(&cfg(&[("MXL_LIB_PATH", "off")]));
        assert!(!off.loaded && !off.required);
        assert!(off.error.unwrap().contains("MXL_LIB_PATH=off"));
        let (engine, missing) = engine_from_settings(&cfg(&[("MXL_LIB_PATH", "/nonexistent/lib")]));
        assert!(!missing.loaded && missing.required);
        let reason = missing.error.unwrap();
        assert!(reason.contains("libmxl.so.1"), "{reason}");
        // The engine is there: it arms, and every connection fails with the reason.
        assert!(engine.set_armed("in-1", true).is_ok());
        let e = engine
            .attach("in-1", Uuid::new_v4(), Uuid::new_v4())
            .unwrap_err();
        assert!(e.to_string().contains("libmxl.so.1"));
    }

    #[test]
    fn engine_errors_become_attach_errors_the_registry_understands() {
        let (d, f) = (Uuid::new_v4(), Uuid::new_v4());
        // A flow or domain that is not there (yet) is waited for.
        for e in [OpenError::FlowNotFound(f), OpenError::DomainNotFound(d)] {
            assert_eq!(
                attach_error(engine::Error::Open(e)),
                AttachError::FlowNotFound
            );
        }
        assert_eq!(
            attach_error(engine::Error::Open(OpenError::Unsupported("video".into()))),
            AttachError::Unsupported("video".into())
        );
        assert!(matches!(
            attach_error(engine::Error::Open(OpenError::Other("no libmxl".into()))),
            AttachError::Failed(m) if m == "no libmxl"
        ));
        assert!(matches!(
            attach_error(engine::Error::Busy("in-1".into())),
            AttachError::Failed(_)
        ));
    }

    #[tokio::test]
    async fn the_engine_behind_flow_attach_and_the_policy() {
        use crate::engine::testing::{FakeFactory, FakeFlow};
        use crate::engine::MonotonicClock;
        let dir = tempfile::tempdir().unwrap();
        let clock = Arc::new(MonotonicClock::new(1_000_000_000_000_000_000));
        let factory = Arc::new(FakeFactory::default());
        let engine = Arc::new(Engine::new(
            EngineConfig::new(dir.path().join("lib")),
            factory.clone(),
            clock.clone(),
        ));
        let (domain, flow) = (Uuid::new_v4(), Uuid::new_v4());
        let attach = EngineAttach(engine.clone());
        // Unknown flow: wait for it.
        assert_eq!(
            attach.attach("in-1", domain, flow).await,
            Err(AttachError::FlowNotFound)
        );
        factory.add(domain, flow, FakeFlow::new(clock, 6));
        let info = attach.attach("in-1", domain, flow).await.unwrap();
        assert_eq!((info.channels, info.sample_rate), (6, 48_000));
        assert_eq!(info.label.as_deref(), Some("Fake"));

        let app = AppState::new();
        let policy = RecorderPolicy::new(engine.clone(), app.clone());
        assert_eq!(policy.check_change("in-1"), Ok(()));
        engine.set_armed("in-1", true).unwrap();
        assert_eq!(policy.check_change("in-1"), Err(LockReason::Armed));
        assert_eq!(policy.check_change("in-2"), Ok(()), "other slots are free");
        engine.start_take(TakeId::new("t").unwrap(), "t").unwrap();
        assert_eq!(policy.check_change("in-1"), Err(LockReason::Recording));
        app.set_mode(Mode::Show);
        assert_eq!(policy.check_change("in-2"), Err(LockReason::ShowMode));
        engine.stop_take().unwrap();
        attach.detach("in-1"); // armed but idle: allowed
        assert!(!engine.status().slots[0].connected);
    }
}
