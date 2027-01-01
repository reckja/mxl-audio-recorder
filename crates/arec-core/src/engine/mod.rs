//! Recording engine (milestone 1): reads MXL flows in real-time reader threads, stores
//! the samples in rings and lets a writer thread put one mono WAV per channel on disk.
//!
//! ```text
//! flow --(FlowSource)--> reader thread (RT) --ring--> writer thread --> <take>/<slot>_<ch>.wav
//!                              |
//!                              +--> atomic peak/RMS/gap counters (meters(), status())
//! ```
//!
//! The public surface is [`Engine`]; it is wired into the HTTP/WebSocket layer in
//! milestone 3. Raw format and file layout: see `wav.rs` and IMPLEMENTATION_PLAN.md
//! (assumptions A1 to A4).

pub mod libmxl;
pub mod reader;
pub mod ring;
pub mod source;
#[cfg(test)]
pub(crate) mod testing;
pub mod thru;
pub mod wav;
pub mod window;
mod writer;

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use uuid::Uuid;

use reader::{ReaderCore, ReaderTuning, SlotRt};
pub use source::{
    check_tai_offset, Clock, FlowInfo, FlowSource, MonotonicClock, OpenError, ReadError,
    SharedClock, SharedFactory, SourceFactory, TaiCheck, TaiClock, SAMPLE_RATE,
};
pub use thru::{FlowSink, OpenedSink, SharedSinkFactory, SinkFactory};
pub use window::{Limit, RingSpec, RingStatus};
use writer::{Command, TakeRequest, Writer, WriterConfig, WriterSlot};

/// Most channels of all connected slots together (SPECIFICATION 2).
pub const MAX_CHANNELS: usize = 64;

/// Engine errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Slot keys and take ids are limited to `[A-Za-z0-9_-]`, 1 to 64 characters (they
    /// become file and directory names).
    InvalidKey(String),
    /// The sum of the channels of all connected slots would exceed [`MAX_CHANNELS`].
    TooManyChannels {
        requested: usize,
        connected: usize,
    },
    Open(OpenError),
    /// The slot is armed and a take is running: its connection cannot change.
    Busy(String),
    AlreadyRecording,
    NotRecording,
    /// No armed slot is connected.
    NothingArmed,
    TakeExists(PathBuf),
    Io(String),
    /// The writer thread is gone.
    WriterGone,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidKey(k) => {
                write!(f, "invalid name '{k}' (allowed: A-Z a-z 0-9 _ -, 1-64)")
            }
            Error::TooManyChannels {
                requested,
                connected,
            } => write!(
                f,
                "{requested} channels requested, {connected} of {MAX_CHANNELS} already connected"
            ),
            Error::Open(e) => write!(f, "{e}"),
            Error::Busy(k) => write!(f, "slot {k} is armed and recording"),
            Error::AlreadyRecording => f.write_str("a take is already running"),
            Error::NotRecording => f.write_str("no take is running"),
            Error::NothingArmed => f.write_str("no armed slot is connected"),
            Error::TakeExists(p) => write!(f, "take directory {} exists", p.display()),
            Error::Io(s) => f.write_str(s),
            Error::WriterGone => f.write_str("writer thread is not running"),
        }
    }
}

impl std::error::Error for Error {}

fn valid_key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Identifier of a take; also its directory name below `LIBRARY_DIR`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TakeId(String);

impl TakeId {
    pub fn new(s: impl Into<String>) -> Result<Self, Error> {
        let s = s.into();
        if valid_key(&s) {
            Ok(Self(s))
        } else {
            Err(Error::InvalidKey(s))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<Uuid> for TakeId {
    fn from(u: Uuid) -> Self {
        Self(u.simple().to_string())
    }
}

/// One file of a finished take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeFile {
    pub slot: String,
    /// 1-based channel within the slot.
    pub channel: u32,
    /// 1 unless the file size limit forced a continuation.
    pub part: u32,
    /// File name inside the take directory.
    pub file: String,
    /// Sample index (platform clock x 48000) of the first frame.
    pub start_index: u64,
    pub frames: u64,
}

/// What `stop_take` returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeSummary {
    pub id: TakeId,
    pub name: String,
    pub dir: PathBuf,
    /// Common start index of the take (slots armed later start at their own index).
    pub start_index: u64,
    pub files: Vec<TakeFile>,
}

/// Levels of one channel: linear, 0.0 to 1.0 and beyond (over 1.0 is clipping).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelLevel {
    /// Peak since the previous `meters()` call.
    pub peak: f32,
    /// RMS of the last 100 ms.
    pub rms: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SlotMeters {
    pub slot: String,
    pub channels: Vec<ChannelLevel>,
}

/// Result of [`Engine::meters`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snapshot {
    pub slots: Vec<SlotMeters>,
}

/// dBFS of a linear level (`-inf` for 0).
pub fn to_dbfs(level: f32) -> f32 {
    20.0 * level.log10()
}

#[derive(Debug, Clone, PartialEq)]
pub struct SlotStatus {
    pub slot: String,
    pub armed: bool,
    pub connected: bool,
    /// Signal present: the last block was read.
    pub signal: bool,
    pub channels: usize,
    pub label: Option<String>,
    pub gap_events: u64,
    pub gap_frames: u64,
    pub read_errors: u64,
    /// Frames lost because the writer was too slow (silence in the file).
    pub overrun_frames: u64,
    pub write_errors: u64,
    pub last_error: Option<String>,
    /// Frames of this slot written to disk in the running take.
    pub recorded_frames: u64,
    /// Ring fill seen by the writer, 0.0 to 1.0.
    pub buffer_fill: f32,
    /// Pass-through switch of the slot (SPECIFICATION.md 3.4).
    pub thru: bool,
    /// The output flow is being written now (armed, switch on, flow open).
    pub thru_active: bool,
    pub thru_frames: u64,
    pub thru_errors: u64,
    /// `(domain id, flow id)` of the output flow once it is open.
    pub thru_flow: Option<(Uuid, Uuid)>,
    pub thru_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TakeStatus {
    pub id: TakeId,
    pub name: String,
    pub start_index: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RealtimeStatus {
    /// `RECORDER_RT_PRIORITY`, `None` = off.
    pub requested: Option<u8>,
    pub threads_ok: usize,
    pub threads_failed: usize,
    pub last_error: Option<String>,
}

impl RealtimeStatus {
    /// Value of the metric `mxl_recorder_realtime` (V12): real-time scheduling was
    /// requested and is in force for every reader thread.
    pub fn is_realtime(&self) -> bool {
        self.requested.is_some() && self.threads_failed == 0 && self.threads_ok > 0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub take: Option<TakeStatus>,
    pub slots: Vec<SlotStatus>,
    /// Sum of the channels of all connected slots.
    pub connected_channels: usize,
    /// Armed slots without a connection (the UI marks them; recording is never blocked).
    pub armed_unconnected: usize,
    /// Fullest ring, 0.0 to 1.0 (the "write buffer" display, SPECIFICATION 8.3).
    pub write_buffer_fill: f32,
    /// Free bytes on the volume of the library.
    pub free_bytes: Option<u64>,
    pub realtime: RealtimeStatus,
}

/// Read access to the samples of a connected slot, for the monitoring path (SPECIFICATION.md
/// 8.1.2). It reads the slot's ring like the writer thread does: the reader thread is not
/// involved (no lock, no allocation on its path), a consumer that is too slow loses the oldest
/// frames, never the reader.
#[derive(Clone)]
pub struct Tap {
    rt: Arc<SlotRt>,
    channels: usize,
}

impl Tap {
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// One past the newest complete frame (sample index on the platform clock); 0 before the
    /// first block.
    pub fn head(&self) -> u64 {
        self.rt.ring.head()
    }

    /// False once the reader thread of this connection has ended.
    pub fn alive(&self) -> bool {
        self.rt.alive.load(Ordering::Relaxed)
    }

    /// Same connection as `other`?
    pub fn same_as(&self, other: &Tap) -> bool {
        Arc::ptr_eq(&self.rt, &other.rt)
    }

    /// Copy frames `[from, from + n)` planar into `dst` (channel `c` at `dst[c * stride..]`);
    /// the range must be complete (`from + n <= head()`). Returns the frames that were
    /// overwritten before they could be read (zeroed in `dst`).
    pub fn read(&self, from: u64, n: usize, dst: &mut [f32], stride: usize) -> usize {
        self.rt.ring.read(from, n, dst, stride).lost
    }
}

/// Counters shared by the reader threads for the real-time status.
#[derive(Default)]
pub struct RealtimeReport {
    pub ok: AtomicUsize,
    pub failed: AtomicUsize,
    pub last_error: Mutex<Option<String>>,
}

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub library_dir: PathBuf,
    /// `RECORDER_RT_PRIORITY`; `None` = off.
    pub rt_priority: Option<u8>,
    /// Frames per slot ring (rounded up to a power of two). Default 131072 (2.7 s).
    pub ring_frames: usize,
    pub reader: ReaderTuning,
    /// Size limit of one file; a longer channel continues in a new part.
    pub max_file_bytes: u64,
    /// Interval of header updates (crash safety).
    pub flush_interval: Duration,
}

impl EngineConfig {
    pub fn new(library_dir: impl Into<PathBuf>) -> Self {
        Self {
            library_dir: library_dir.into(),
            rt_priority: None,
            ring_frames: 131_072,
            reader: ReaderTuning::default(),
            max_file_bytes: wav::DEFAULT_MAX_FILE_BYTES,
            flush_interval: Duration::from_secs(1),
        }
    }

    pub fn from_settings(s: &crate::config::Settings) -> Self {
        let mut c = Self::new(s.library_dir.clone());
        c.rt_priority = s.recorder_rt_priority;
        c
    }
}

struct Attached {
    info: FlowInfo,
    rt: Arc<SlotRt>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    thru_thread: Option<JoinHandle<()>>,
    thru_rt: Arc<thru::ThruRt>,
    name: Arc<Mutex<String>>,
}

struct SlotEntry {
    armed: Arc<AtomicBool>,
    /// Pass-through switch, on by default (SPECIFICATION.md 3.4).
    thru: Arc<AtomicBool>,
    attached: Option<Attached>,
}

impl SlotEntry {
    fn new() -> Self {
        Self {
            armed: Arc::new(AtomicBool::new(false)),
            thru: Arc::new(AtomicBool::new(true)),
            attached: None,
        }
    }
}

struct CurrentTake {
    status: TakeStatus,
    dir: PathBuf,
    unix_seconds: u64,
    /// Segment length in frames when the take is a ring take.
    ring_segment: Option<u64>,
}

struct Inner {
    slots: HashMap<String, SlotEntry>,
    take: Option<CurrentTake>,
}

pub struct Engine {
    cfg: EngineConfig,
    factory: SharedFactory,
    clock: SharedClock,
    inner: Mutex<Inner>,
    writer_slots: Arc<Mutex<Vec<WriterSlot>>>,
    tx: Sender<Command>,
    ring_shared: Arc<window::RingShared>,
    writer_thread: Mutex<Option<JoinHandle<()>>>,
    sinks: Mutex<Option<SharedSinkFactory>>,
    rt_report: Arc<RealtimeReport>,
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl Engine {
    /// Start the engine (and its writer thread). `factory` opens flows, `clock` is the
    /// platform clock ([`TaiClock`] in production).
    pub fn new(cfg: EngineConfig, factory: SharedFactory, clock: SharedClock) -> Self {
        let writer_slots = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = channel();
        let ring_shared = Arc::new(window::RingShared::default());
        let w = Writer::new(
            WriterConfig {
                max_file_bytes: cfg.max_file_bytes,
                flush_interval: cfg.flush_interval,
            },
            writer_slots.clone(),
            ring_shared.clone(),
        );
        let thread = std::thread::Builder::new()
            .name("arec-writer".into())
            .spawn(move || w.run(rx))
            .expect("spawn writer thread");
        Self {
            cfg,
            factory,
            clock,
            inner: Mutex::new(Inner {
                slots: HashMap::new(),
                take: None,
            }),
            writer_slots,
            tx,
            ring_shared,
            writer_thread: Mutex::new(Some(thread)),
            sinks: Mutex::new(None),
            rt_report: Arc::new(RealtimeReport::default()),
        }
    }

    /// Engine on libmxl and the TAI clock, with the settings of the process.
    pub fn with_mxl(cfg: EngineConfig, api: libmxl::Api, scan_path: PathBuf) -> Self {
        let factory = Arc::new(libmxl::MxlFactory::new(api, scan_path));
        Self::new(cfg, factory, Arc::new(TaiClock))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn sync_writer_slots(&self, inner: &Inner) {
        let mut list: Vec<WriterSlot> = inner
            .slots
            .iter()
            .filter_map(|(k, e)| {
                e.attached.as_ref().map(|a| WriterSlot {
                    key: k.clone(),
                    armed: e.armed.clone(),
                    rt: a.rt.clone(),
                    channels: a.info.channels,
                    name: a.name.clone(),
                })
            })
            .collect();
        list.sort_by(|a, b| a.key.cmp(&b.key));
        if let Ok(mut w) = self.writer_slots.lock() {
            *w = list;
        }
    }

    fn recording(inner: &Inner, e: &SlotEntry) -> bool {
        inner.take.is_some() && e.armed.load(Ordering::Relaxed)
    }

    /// Connect a slot to a flow. Replaces an earlier connection of the slot. Fails
    /// when the channel sum of all connected slots would exceed 64, and while the slot
    /// is armed and recording.
    pub fn attach(
        &self,
        slot_key: &str,
        domain_id: Uuid,
        flow_id: Uuid,
    ) -> Result<FlowInfo, Error> {
        if !valid_key(slot_key) {
            return Err(Error::InvalidKey(slot_key.into()));
        }
        let mut inner = self.lock();
        if let Some(e) = inner.slots.get(slot_key) {
            if e.attached.is_some() && Self::recording(&inner, e) {
                return Err(Error::Busy(slot_key.into()));
            }
        }
        let source = self.factory.open(domain_id, flow_id).map_err(Error::Open)?;
        let info = source.info().clone();
        if info.channels == 0 || info.channels > MAX_CHANNELS {
            return Err(Error::TooManyChannels {
                requested: info.channels,
                connected: 0,
            });
        }
        let connected: usize = inner
            .slots
            .iter()
            .filter(|(k, _)| k.as_str() != slot_key)
            .filter_map(|(_, e)| e.attached.as_ref())
            .map(|a| a.info.channels)
            .sum();
        if connected + info.channels > MAX_CHANNELS {
            return Err(Error::TooManyChannels {
                requested: info.channels,
                connected,
            });
        }
        Self::detach_locked(&mut inner, slot_key);

        let rt = Arc::new(SlotRt::new(info.channels, self.cfg.ring_frames));
        let stop = Arc::new(AtomicBool::new(false));
        let core = ReaderCore::new(source, self.clock.clone(), rt.clone(), self.cfg.reader);
        let (stop2, prio, report) = (stop.clone(), self.cfg.rt_priority, self.rt_report.clone());
        let thread = std::thread::Builder::new()
            .name(
                format!("arec-rd-{slot_key}")
                    .chars()
                    .take(15)
                    .collect::<String>(),
            )
            .spawn(move || reader::run(core, stop2, prio, report))
            .map_err(|e| Error::Io(format!("spawn reader: {e}")))?;
        let name = info
            .label
            .clone()
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| slot_key.to_string());
        let name = Arc::new(Mutex::new(name));
        let entry = inner
            .slots
            .entry(slot_key.to_string())
            .or_insert_with(SlotEntry::new);
        let thru_rt = Arc::new(thru::ThruRt::default());
        let thru_job = thru::ThruJob {
            slot: slot_key.to_string(),
            label: name.clone(),
            channels: info.channels,
            rt: rt.clone(),
            armed: entry.armed.clone(),
            thru: entry.thru.clone(),
            factory: self.sinks.lock().unwrap_or_else(|p| p.into_inner()).clone(),
            state: thru_rt.clone(),
            stop: stop.clone(),
        };
        let thru_thread = std::thread::Builder::new()
            .name(
                format!("arec-th-{slot_key}")
                    .chars()
                    .take(15)
                    .collect::<String>(),
            )
            .spawn(move || thru::run(thru_job))
            .map_err(|e| Error::Io(format!("spawn pass-through: {e}")))?;
        entry.attached = Some(Attached {
            info: info.clone(),
            rt,
            stop,
            thread: Some(thread),
            thru_thread: Some(thru_thread),
            thru_rt,
            name,
        });
        self.sync_writer_slots(&inner);
        Ok(info)
    }

    fn detach_locked(inner: &mut Inner, slot_key: &str) {
        if let Some(e) = inner.slots.get_mut(slot_key) {
            if let Some(mut a) = e.attached.take() {
                a.stop.store(true, Ordering::Relaxed);
                if let Some(t) = a.thread.take() {
                    let _ = t.join();
                }
                if let Some(t) = a.thru_thread.take() {
                    let _ = t.join();
                }
            }
        }
    }

    /// Disconnect a slot (its armed flag stays). Fails while the slot is armed and
    /// recording.
    pub fn detach(&self, slot_key: &str) -> Result<(), Error> {
        let mut inner = self.lock();
        if let Some(e) = inner.slots.get(slot_key) {
            if e.attached.is_some() && Self::recording(&inner, e) {
                return Err(Error::Busy(slot_key.into()));
            }
        }
        Self::detach_locked(&mut inner, slot_key);
        self.sync_writer_slots(&inner);
        Ok(())
    }

    /// Arm or disarm a slot. A slot can be armed before it is connected. During a take,
    /// arming starts recording that slot, disarming closes its files.
    pub fn set_armed(&self, slot_key: &str, armed: bool) -> Result<(), Error> {
        if !valid_key(slot_key) {
            return Err(Error::InvalidKey(slot_key.into()));
        }
        let mut inner = self.lock();
        let e = inner
            .slots
            .entry(slot_key.to_string())
            .or_insert_with(SlotEntry::new);
        e.armed.store(armed, Ordering::Relaxed);
        Ok(())
    }

    /// Switch pass-through of a slot (SPECIFICATION.md 3.4). It works while the slot is
    /// armed; the switch is allowed at any time, also during a take (it does not touch the
    /// recording).
    pub fn set_thru(&self, slot_key: &str, on: bool) -> Result<(), Error> {
        if !valid_key(slot_key) {
            return Err(Error::InvalidKey(slot_key.into()));
        }
        let mut inner = self.lock();
        let e = inner
            .slots
            .entry(slot_key.to_string())
            .or_insert_with(SlotEntry::new);
        e.thru.store(on, Ordering::Relaxed);
        Ok(())
    }

    /// The factory that opens output flows. Takes effect for slots connected afterwards.
    pub fn set_sink_factory(&self, f: Option<SharedSinkFactory>) {
        *self.sinks.lock().unwrap_or_else(|p| p.into_inner()) = f;
    }

    /// Is the slot armed (connected or not)? Cheap: no status is built.
    pub fn slot_armed(&self, slot_key: &str) -> bool {
        self.lock()
            .slots
            .get(slot_key)
            .is_some_and(|e| e.armed.load(Ordering::Relaxed))
    }

    /// The samples of a connected slot for the monitoring path; `None` while the slot is not
    /// connected. Cheap: it takes only the small lock of the writer's slot list, never the
    /// engine lock (which a take start or a connection change can hold for a while).
    pub fn tap(&self, slot_key: &str) -> Option<Tap> {
        let slots = self.writer_slots.lock().ok()?;
        slots.iter().find(|w| w.key == slot_key).map(|w| Tap {
            rt: w.rt.clone(),
            channels: w.channels,
        })
    }

    /// Is a take running?
    pub fn is_recording(&self) -> bool {
        self.lock().take.is_some()
    }

    /// Drop everything the engine knows about a slot (it was removed). Fails while the
    /// slot is armed and recording.
    pub fn forget_slot(&self, slot_key: &str) -> Result<(), Error> {
        let mut inner = self.lock();
        if let Some(e) = inner.slots.get(slot_key) {
            if e.attached.is_some() && Self::recording(&inner, e) {
                return Err(Error::Busy(slot_key.into()));
            }
        }
        Self::detach_locked(&mut inner, slot_key);
        inner.slots.remove(slot_key);
        self.sync_writer_slots(&inner);
        Ok(())
    }

    /// Display name used in the iXML channel names (default: flow label, else slot key).
    pub fn set_slot_name(&self, slot_key: &str, name: &str) {
        let inner = self.lock();
        if let Some(a) = inner.slots.get(slot_key).and_then(|e| e.attached.as_ref()) {
            if let Ok(mut n) = a.name.lock() {
                *n = name.to_string();
            }
        }
    }

    /// Start a take: all armed, connected slots record from a common start index into
    /// `<library>/<take-id>/`.
    pub fn start_take(&self, id: TakeId, name: &str) -> Result<(), Error> {
        self.start_take_with(id, name, None)
    }

    /// Like [`Engine::start_take`]; with `ring` the take is a ring take (SPECIFICATION.md 3.1):
    /// it is written in segments and the oldest whole segments are deleted to keep the
    /// window of all ring takes within the limit.
    pub fn start_take_with(
        &self,
        id: TakeId,
        name: &str,
        ring: Option<RingSpec>,
    ) -> Result<(), Error> {
        let mut inner = self.lock();
        if inner.take.is_some() {
            return Err(Error::AlreadyRecording);
        }
        let mut start = 0u64;
        let mut armed = 0;
        let mut armed_channels = 0;
        for e in inner.slots.values() {
            if let Some(a) = e.attached.as_ref() {
                if e.armed.load(Ordering::Relaxed) {
                    armed += 1;
                    armed_channels += a.info.channels;
                    start = start.max(a.rt.ring.head());
                }
            }
        }
        if armed == 0 {
            return Err(Error::NothingArmed);
        }
        if start == 0 {
            start = source::index_at(self.clock.now_ns());
        }
        std::fs::create_dir_all(&self.cfg.library_dir)
            .map_err(|e| Error::Io(format!("library dir: {e}")))?;
        let dir = self.cfg.library_dir.join(id.as_str());
        std::fs::create_dir(&dir).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                Error::TakeExists(dir.clone())
            } else {
                Error::Io(format!("take dir {}: {e}", dir.display()))
            }
        })?;
        let unix_seconds = unix_now();
        let ring_run = ring.map(|r| (r, r.resolve_segment_frames(armed_channels)));
        let ring_segment = ring_run.map(|(_, seg)| seg);
        let (rtx, rrx) = channel();
        self.tx
            .send(Command::Start(
                TakeRequest {
                    id: id.clone(),
                    name: name.to_string(),
                    dir: dir.clone(),
                    start_index: start,
                    unix_seconds,
                    ring: ring_run,
                },
                rtx,
            ))
            .map_err(|_| Error::WriterGone)?;
        rrx.recv_timeout(Duration::from_secs(10))
            .map_err(|_| Error::WriterGone)??;
        let status = TakeStatus {
            id,
            name: name.to_string(),
            start_index: start,
        };
        let _ = write_manifest(&dir, &status, unix_seconds, ring_segment, None);
        inner.take = Some(CurrentTake {
            status,
            dir,
            unix_seconds,
            ring_segment,
        });
        Ok(())
    }

    /// Stop the take: the files are completed and closed (headers final).
    pub fn stop_take(&self) -> Result<TakeSummary, Error> {
        let mut inner = self.lock();
        let Some(cur) = inner.take.take() else {
            return Err(Error::NotRecording);
        };
        let (rtx, rrx) = channel();
        self.tx
            .send(Command::Stop(rtx))
            .map_err(|_| Error::WriterGone)?;
        let summary = rrx
            .recv_timeout(Duration::from_secs(60))
            .map_err(|_| Error::WriterGone)??;
        let _ = write_manifest(
            &cur.dir,
            &cur.status,
            cur.unix_seconds,
            cur.ring_segment,
            Some(&summary),
        );
        Ok(summary)
    }

    /// Peak since the last call and RMS of the last 100 ms, per channel and slot.
    /// One consumer (the meter broadcaster) is expected: reading resets the peaks.
    pub fn meters(&self) -> Snapshot {
        let inner = self.lock();
        let mut slots: Vec<SlotMeters> = inner
            .slots
            .iter()
            .filter_map(|(k, e)| {
                let a = e.attached.as_ref()?;
                let channels = (0..a.info.channels)
                    .map(|c| ChannelLevel {
                        peak: f32::from_bits(a.rt.peak[c].swap(0, Ordering::Relaxed)),
                        rms: f32::from_bits(a.rt.rms[c].load(Ordering::Relaxed)),
                    })
                    .collect();
                Some(SlotMeters {
                    slot: k.clone(),
                    channels,
                })
            })
            .collect();
        slots.sort_by(|a, b| a.slot.cmp(&b.slot));
        Snapshot { slots }
    }

    pub fn status(&self) -> Status {
        let inner = self.lock();
        let mut slots = Vec::new();
        let (mut connected_channels, mut armed_unconnected) = (0, 0);
        let mut fill = 0.0f32;
        for (k, e) in &inner.slots {
            let armed = e.armed.load(Ordering::Relaxed);
            match e.attached.as_ref() {
                Some(a) => {
                    connected_channels += a.info.channels;
                    let f = a.rt.fill_permille.load(Ordering::Relaxed) as f32 / 1000.0;
                    fill = fill.max(f);
                    slots.push(SlotStatus {
                        slot: k.clone(),
                        armed,
                        connected: true,
                        signal: a.rt.signal.load(Ordering::Relaxed),
                        channels: a.info.channels,
                        label: a.info.label.clone(),
                        gap_events: a.rt.gap_events.load(Ordering::Relaxed),
                        gap_frames: a.rt.gap_frames.load(Ordering::Relaxed),
                        read_errors: a.rt.read_errors.load(Ordering::Relaxed),
                        overrun_frames: a.rt.overrun_frames.load(Ordering::Relaxed),
                        write_errors: a.rt.write_errors.load(Ordering::Relaxed),
                        last_error: a.rt.last_error.lock().ok().and_then(|l| l.clone()),
                        recorded_frames: a.rt.recorded_frames.load(Ordering::Relaxed),
                        buffer_fill: f,
                        thru: e.thru.load(Ordering::Relaxed),
                        thru_active: a.thru_rt.active.load(Ordering::Relaxed),
                        thru_frames: a.thru_rt.frames.load(Ordering::Relaxed),
                        thru_errors: a.thru_rt.errors.load(Ordering::Relaxed),
                        thru_flow: a.thru_rt.flow.lock().ok().and_then(|f| *f),
                        thru_error: a.thru_rt.last_error.lock().ok().and_then(|l| l.clone()),
                    });
                }
                None => {
                    if armed {
                        armed_unconnected += 1;
                    }
                    slots.push(SlotStatus {
                        slot: k.clone(),
                        armed,
                        connected: false,
                        signal: false,
                        channels: 0,
                        label: None,
                        gap_events: 0,
                        gap_frames: 0,
                        read_errors: 0,
                        overrun_frames: 0,
                        write_errors: 0,
                        last_error: None,
                        recorded_frames: 0,
                        buffer_fill: 0.0,
                        thru: e.thru.load(Ordering::Relaxed),
                        thru_active: false,
                        thru_frames: 0,
                        thru_errors: 0,
                        thru_flow: None,
                        thru_error: None,
                    });
                }
            }
        }
        slots.sort_by(|a, b| a.slot.cmp(&b.slot));
        Status {
            take: inner.take.as_ref().map(|t| t.status.clone()),
            slots,
            connected_channels,
            armed_unconnected,
            write_buffer_fill: fill,
            free_bytes: free_bytes(&self.cfg.library_dir),
            realtime: self.realtime_status(),
        }
    }

    /// State of the ring window (SPECIFICATION.md 3.1).
    pub fn ring_status(&self) -> RingStatus {
        self.ring_shared.get()
    }

    /// Counts every change of the ring window (new segment, deletion); cheap to poll.
    pub fn ring_changes(&self) -> u64 {
        self.ring_shared.changes()
    }

    pub fn realtime_status(&self) -> RealtimeStatus {
        RealtimeStatus {
            requested: self.cfg.rt_priority,
            threads_ok: self.rt_report.ok.load(Ordering::Relaxed),
            threads_failed: self.rt_report.failed.load(Ordering::Relaxed),
            last_error: self
                .rt_report
                .last_error
                .lock()
                .ok()
                .and_then(|l| l.clone()),
        }
    }

    /// Clean shutdown (SIGTERM, V8): complete and close the running take (headers
    /// final), stop all readers, stop the writer. Idempotent.
    pub fn shutdown(&self) {
        let _ = self.stop_take();
        {
            let mut inner = self.lock();
            let keys: Vec<String> = inner.slots.keys().cloned().collect();
            for k in keys {
                Self::detach_locked(&mut inner, &k);
            }
            self.sync_writer_slots(&inner);
        }
        let _ = self.tx.send(Command::Shutdown);
        if let Some(t) = self
            .writer_thread
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            let _ = t.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// `take.json` next to the audio: what the take is and, once stopped, its files.
fn write_manifest(
    dir: &Path,
    take: &TakeStatus,
    unix_seconds: u64,
    ring_segment: Option<u64>,
    summary: Option<&TakeSummary>,
) -> std::io::Result<()> {
    let files: Vec<serde_json::Value> = summary
        .map(|s| {
            s.files
                .iter()
                .map(|f| {
                    serde_json::json!({
                        "slot": f.slot, "channel": f.channel, "part": f.part,
                        "file": f.file, "start_index": f.start_index, "frames": f.frames,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let mut body = serde_json::json!({
        "format_version": 1,
        "id": take.id.as_str(),
        "name": take.name,
        "sample_rate": SAMPLE_RATE,
        "file_format": "wav-float32-mono",
        "start_index": take.start_index,
        "created_unix": unix_seconds,
        "complete": summary.is_some(),
        "files": files,
    });
    if let Some(seg) = ring_segment {
        body["ring"] = true.into();
        body["segment_frames"] = seg.into();
        body["good"] = false.into();
    }
    window::write_manifest_value(dir, &body)
}

/// Free bytes for unprivileged users on the volume of `path`.
pub fn free_bytes(path: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut st = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    // SAFETY: valid C string and out-pointer.
    let rc = unsafe { libc::statvfs(c.as_ptr(), st.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: initialised by statvfs on success.
    let st = unsafe { st.assume_init() };
    // The field types differ between platforms (u32 on some).
    #[allow(clippy::unnecessary_cast)]
    Some(st.f_bavail as u64 * st.f_frsize as u64)
}

#[cfg(test)]
mod tests;
