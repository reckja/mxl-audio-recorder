//! Export jobs (SPECIFICATION.md 9.4): a queue, one worker thread with low priority, progress,
//! cancelling, result files under `EXPORT_DIR/<id>/` and cleaning up.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::project::Project;
use crate::takes::{self, TakeJson};

use super::plan::{make_plan, ExportRequest, FilePlan, Plan, PlanCfg, PlanError, Skipped};
use super::render::{self, Hooks, RenderError, Snapshot, BLOCK_FRAMES};
use super::wavout::RIFF_LIMIT;
use super::zip::ZipEntry;

/// What the export asks of the recorder to stay out of its way (SPECIFICATION.md 9.2).
pub trait LoadProbe: Send + Sync {
    fn recording(&self) -> bool;
    /// Fill of the fullest write buffer, 0.0 to 1.0.
    fn write_buffer_fill(&self) -> f32;
}

/// A probe for a recorder that is not recording.
pub struct Idle;

impl LoadProbe for Idle {
    fn recording(&self) -> bool {
        false
    }
    fn write_buffer_fill(&self) -> f32 {
        0.0
    }
}

#[derive(Debug, Clone)]
pub struct ExportConfig {
    pub dir: PathBuf,
    pub block_frames: usize,
    pub rf64_threshold: u64,
    /// Output rate limit while recording, bytes per second (0 = none). Proposal, `TODO_`.
    pub recording_rate: u64,
    /// Pause while recording at this write-buffer fill, resume below `pause_lo`.
    pub pause_hi: f32,
    pub pause_lo: f32,
    pub retention: Duration,
    pub max_queued: usize,
    pub progress_interval: Duration,
    pub poll: Duration,
    pub low_priority: bool,
}

impl ExportConfig {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        ExportConfig {
            dir: dir.into(),
            block_frames: BLOCK_FRAMES,
            rf64_threshold: RIFF_LIMIT,
            recording_rate: 16 * 1024 * 1024,
            pause_hi: 0.5,
            pause_lo: 0.25,
            retention: Duration::from_secs(24 * 3600),
            max_queued: 4,
            progress_interval: Duration::from_millis(250),
            poll: Duration::from_millis(100),
            low_priority: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobState {
    fn finished(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileState {
    Pending,
    Writing,
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub frames_done: u64,
    pub frames_total: u64,
    pub fraction: f64,
    pub files_done: usize,
    pub files_total: usize,
    pub current: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileJson {
    pub name: String,
    pub track: String,
    pub section: String,
    pub channels: u16,
    pub bit_depth: u16,
    pub frames: u64,
    pub bytes: u64,
    pub rf64: bool,
    pub state: FileState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorJson {
    pub code: String,
    pub message: String,
}

/// The job as the API shows it (SPECIFICATION.md 9.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobJson {
    pub id: String,
    pub state: JobState,
    pub created_unix: u64,
    pub started_unix: Option<u64>,
    pub finished_unix: Option<u64>,
    pub options: ExportRequest,
    pub progress: Progress,
    pub throttled: bool,
    pub recording: bool,
    pub estimated_bytes: u64,
    pub files: Vec<FileJson>,
    pub skipped: Vec<Skipped>,
    pub clipped_samples: u64,
    pub error: Option<ErrorJson>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateError {
    Invalid(String),
    NothingToExport(String),
    QueueFull,
    ShuttingDown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobError {
    NotFound,
    /// Cancel of a job that has ended.
    Finished,
    /// Files of a job that is not `done`.
    NotDone,
}

struct JobInput {
    project: Project,
    library_dir: PathBuf,
    live: Vec<TakeJson>,
    plan: Plan,
}

struct Entry {
    job: JobJson,
    cancel: Arc<AtomicBool>,
    delete_after: bool,
    input: Option<JobInput>,
}

#[derive(Default)]
struct State {
    jobs: HashMap<String, Entry>,
    order: Vec<String>,
    queue: VecDeque<String>,
    shutdown: bool,
}

type Sink = Arc<dyn Fn(serde_json::Value) + Send + Sync>;

struct Inner {
    cfg: ExportConfig,
    probe: Arc<dyn LoadProbe>,
    state: Mutex<State>,
    cv: Condvar,
    sink: Mutex<Option<Sink>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub struct ExportManager {
    inner: Arc<Inner>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Drop for ExportManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl ExportManager {
    /// Start the worker thread. Jobs left by an earlier run are loaded (SPECIFICATION.md 9.4).
    pub fn new(cfg: ExportConfig, probe: Arc<dyn LoadProbe>) -> Self {
        let mut st = State::default();
        load_existing(&cfg.dir, &mut st);
        let inner = Arc::new(Inner {
            cfg,
            probe,
            state: Mutex::new(st),
            cv: Condvar::new(),
            sink: Mutex::new(None),
        });
        let w = inner.clone();
        let handle = std::thread::Builder::new()
            .name("arec-export".into())
            .spawn(move || worker(w))
            .expect("spawn export thread");
        ExportManager {
            inner,
            worker: Mutex::new(Some(handle)),
        }
    }

    /// Where events (`state`, `progress`) go, as WebSocket messages.
    pub fn set_sink(&self, sink: Sink) {
        *lock(&self.inner.sink) = Some(sink);
    }

    pub fn config(&self) -> &ExportConfig {
        &self.inner.cfg
    }

    /// Stop the running job and the worker. Queued jobs stay `queued` on disk: after a restart
    /// they are `failed` (`interrupted`).
    pub fn shutdown(&self) {
        {
            let mut st = lock(&self.inner.state);
            st.shutdown = true;
            for e in st.jobs.values() {
                e.cancel.store(true, Ordering::SeqCst);
            }
        }
        self.inner.cv.notify_all();
        let h = lock(&self.worker).take();
        if let Some(h) = h {
            let _ = h.join();
        }
    }

    /// Plan and queue a job. `project` is the snapshot, `live` the running take as far as it is
    /// written (already part of `project` as clips).
    pub fn create(
        &self,
        req: ExportRequest,
        project: Project,
        library_dir: PathBuf,
        live: Vec<TakeJson>,
    ) -> Result<JobJson, CreateError> {
        self.cleanup();
        let now = now_unix();
        let plan = make_plan(
            &project,
            &req,
            PlanCfg {
                rf64_threshold: self.inner.cfg.rf64_threshold,
                unix_seconds: now,
            },
        )
        .map_err(|e| match e {
            PlanError::Invalid(m) => CreateError::Invalid(m),
            PlanError::NothingToExport(m) => CreateError::NothingToExport(m),
        })?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        let job = JobJson {
            id: id.clone(),
            state: JobState::Queued,
            created_unix: now,
            started_unix: None,
            finished_unix: None,
            options: req,
            progress: Progress {
                frames_total: plan.total_frames(),
                files_total: plan.files.len(),
                ..Default::default()
            },
            throttled: false,
            recording: self.inner.probe.recording(),
            estimated_bytes: plan.total_bytes(),
            files: plan.files.iter().map(file_json).collect(),
            skipped: plan.skipped.clone(),
            clipped_samples: 0,
            error: None,
        };
        {
            let mut st = lock(&self.inner.state);
            if st.shutdown {
                return Err(CreateError::ShuttingDown);
            }
            if st.queue.len() >= self.inner.cfg.max_queued {
                return Err(CreateError::QueueFull);
            }
            st.order.push(id.clone());
            st.queue.push_back(id.clone());
            st.jobs.insert(
                id,
                Entry {
                    job: job.clone(),
                    cancel: Arc::new(AtomicBool::new(false)),
                    delete_after: false,
                    input: Some(JobInput {
                        project,
                        library_dir,
                        live,
                        plan,
                    }),
                },
            );
        }
        self.inner.cv.notify_all();
        self.inner.publish("state", &job);
        Ok(job)
    }

    pub fn list(&self) -> Vec<JobJson> {
        self.cleanup();
        let st = lock(&self.inner.state);
        st.order
            .iter()
            .filter_map(|id| st.jobs.get(id).map(|e| e.job.clone()))
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<JobJson> {
        self.cleanup();
        lock(&self.inner.state).jobs.get(id).map(|e| e.job.clone())
    }

    /// Cancel a queued or running job. A running job ends at the next block.
    pub fn cancel(&self, id: &str) -> Result<JobJson, JobError> {
        let (job, emit) = {
            let mut st = lock(&self.inner.state);
            let e = st.jobs.get_mut(id).ok_or(JobError::NotFound)?;
            if e.job.state.finished() {
                return Err(JobError::Finished);
            }
            e.cancel.store(true, Ordering::SeqCst);
            if e.job.state == JobState::Queued {
                e.job.state = JobState::Cancelled;
                e.job.finished_unix = Some(now_unix());
                e.input = None;
                let job = e.job.clone();
                st.queue.retain(|q| q != id);
                persist(&self.inner.cfg.dir, &job);
                (job, true)
            } else {
                (e.job.clone(), false)
            }
        };
        if emit {
            self.inner.publish("state", &job);
        }
        Ok(job)
    }

    /// Delete a job and its files; a running job is cancelled first and removed when it stops.
    pub fn delete(&self, id: &str) -> Result<(), JobError> {
        let job = {
            let mut st = lock(&self.inner.state);
            let e = st.jobs.get_mut(id).ok_or(JobError::NotFound)?;
            if e.job.state == JobState::Running {
                e.cancel.store(true, Ordering::SeqCst);
                e.delete_after = true;
                return Ok(());
            }
            let mut job = e.job.clone();
            st.jobs.remove(id);
            st.order.retain(|x| x != id);
            st.queue.retain(|x| x != id);
            job.state = JobState::Cancelled;
            job
        };
        let _ = std::fs::remove_dir_all(self.inner.cfg.dir.join(id));
        self.inner.publish_deleted(&job);
        Ok(())
    }

    /// The path of a result file of a finished job.
    pub fn file_path(&self, id: &str, name: &str) -> Result<(PathBuf, u64), JobError> {
        let job = self.get(id).ok_or(JobError::NotFound)?;
        if job.state != JobState::Done {
            return Err(JobError::NotDone);
        }
        let f = job
            .files
            .iter()
            .find(|f| f.name == name)
            .ok_or(JobError::NotFound)?;
        Ok((self.inner.cfg.dir.join(id).join(&f.name), f.bytes))
    }

    pub fn zip_entries(&self, id: &str) -> Result<Vec<ZipEntry>, JobError> {
        let job = self.get(id).ok_or(JobError::NotFound)?;
        if job.state != JobState::Done {
            return Err(JobError::NotDone);
        }
        Ok(job
            .files
            .iter()
            .map(|f| ZipEntry {
                name: f.name.clone(),
                path: self.inner.cfg.dir.join(id).join(&f.name),
                size: f.bytes,
            })
            .collect())
    }

    /// Remove finished jobs whose retention has run out (SPECIFICATION.md 9.4).
    pub fn cleanup(&self) {
        let now = now_unix();
        let old: Vec<String> = {
            let st = lock(&self.inner.state);
            st.jobs
                .values()
                .filter(|e| {
                    e.job.state.finished()
                        && e.job
                            .finished_unix
                            .is_some_and(|t| t + self.inner.cfg.retention.as_secs() <= now)
                })
                .map(|e| e.job.id.clone())
                .collect()
        };
        for id in old {
            let _ = self.delete(&id);
        }
    }
}

fn file_json(f: &FilePlan) -> FileJson {
    FileJson {
        name: f.name.clone(),
        track: f.track_id.clone(),
        section: f.section.clone(),
        channels: f.spec.channels,
        bit_depth: f.spec.depth.bits(),
        frames: f.frames(),
        bytes: f.bytes,
        rf64: f.rf64,
        state: FileState::Pending,
    }
}

impl Inner {
    fn publish(&self, event: &str, job: &JobJson) {
        let sink = lock(&self.sink).clone();
        if let Some(s) = sink {
            s(json!({"type": "export", "event": event, "job": job}));
        }
    }

    fn publish_deleted(&self, job: &JobJson) {
        let sink = lock(&self.sink).clone();
        if let Some(s) = sink {
            let mut v = serde_json::to_value(job).unwrap_or_default();
            v["state"] = "deleted".into();
            s(json!({"type": "export", "event": "state", "job": v}));
        }
    }
}

/// `job.json` of a finished job (atomic).
fn persist(dir: &Path, job: &JobJson) {
    let d = dir.join(&job.id);
    if std::fs::create_dir_all(&d).is_err() {
        return;
    }
    let tmp = d.join("job.json.tmp");
    if let Ok(text) = serde_json::to_vec_pretty(job) {
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, d.join("job.json"));
        }
    }
}

/// Jobs of an earlier run: finished ones are kept, unfinished ones become `failed`
/// (`interrupted`), directories without `job.json` are removed.
fn load_existing(dir: &Path, st: &mut State) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut jobs = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let is_id = name.len() == 32 && name.bytes().all(|b| b.is_ascii_hexdigit());
        if !is_id || !e.path().is_dir() {
            continue;
        }
        let job: Option<JobJson> = std::fs::read(e.path().join("job.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .filter(|j: &JobJson| j.id == name);
        match job {
            None => {
                let _ = std::fs::remove_dir_all(e.path());
            }
            Some(mut j) => {
                if !j.state.finished() {
                    j.state = JobState::Failed;
                    j.throttled = false;
                    j.finished_unix.get_or_insert_with(now_unix);
                    j.error = Some(ErrorJson {
                        code: "interrupted".into(),
                        message: "the recorder was restarted during the export".into(),
                    });
                    persist(dir, &j);
                }
                jobs.push(j);
            }
        }
    }
    jobs.sort_by(|a, b| (a.created_unix, &a.id).cmp(&(b.created_unix, &b.id)));
    for j in jobs {
        st.order.push(j.id.clone());
        st.jobs.insert(
            j.id.clone(),
            Entry {
                job: j,
                cancel: Arc::new(AtomicBool::new(false)),
                delete_after: false,
                input: None,
            },
        );
    }
}

// ---- the worker -------------------------------------------------------------------------

/// Lowest CPU priority and idle I/O class for the calling thread (Linux; errors are ignored).
fn lower_priority() {
    #[cfg(target_os = "linux")]
    // SAFETY: plain system calls with integer arguments on the calling thread.
    unsafe {
        let tid = libc::syscall(libc::SYS_gettid) as libc::id_t;
        libc::setpriority(libc::PRIO_PROCESS, tid, 19);
        // ioprio_set(IOPRIO_WHO_PROCESS, this thread, IOPRIO_CLASS_IDLE << 13)
        libc::syscall(libc::SYS_ioprio_set, 1, 0, 3 << 13);
    }
}

fn worker(inner: Arc<Inner>) {
    if inner.cfg.low_priority {
        lower_priority();
    }
    loop {
        let (id, input, cancel) = {
            let mut st = lock(&inner.state);
            loop {
                if st.shutdown {
                    return;
                }
                if let Some(id) = st.queue.pop_front() {
                    let Some(e) = st.jobs.get_mut(&id) else {
                        continue;
                    };
                    if e.job.state != JobState::Queued {
                        continue;
                    }
                    e.job.state = JobState::Running;
                    e.job.started_unix = Some(now_unix());
                    e.job.recording = inner.probe.recording();
                    let input = e.input.take();
                    break (id, input, e.cancel.clone());
                }
                st = inner.cv.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        };
        if let Some(job) = lock(&inner.state).jobs.get(&id).map(|e| e.job.clone()) {
            inner.publish("state", &job);
        }
        if let Some(input) = input {
            run_job(&inner, &id, input, &cancel);
        }
    }
}

struct JobHooks<'a> {
    inner: &'a Inner,
    id: &'a str,
    cancel: &'a AtomicBool,
    paused: bool,
    rate_from: Option<Instant>,
    rate_bytes: u64,
    last_pub: Instant,
}

impl JobHooks<'_> {
    fn stop(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn with_job<R>(&self, f: impl FnOnce(&mut JobJson) -> R) -> Option<R> {
        lock(&self.inner.state)
            .jobs
            .get_mut(self.id)
            .map(|e| f(&mut e.job))
    }
}

impl Hooks for JobHooks<'_> {
    fn block_done(&mut self, frames: u64, bytes: u64) -> Result<(), RenderError> {
        let cfg = &self.inner.cfg;
        let rec = self.inner.probe.recording();
        self.with_job(|j| {
            j.progress.frames_done += frames;
            let t = j.progress.frames_total.max(1);
            j.progress.fraction = j.progress.frames_done as f64 / t as f64;
            j.recording = rec;
        });
        if self.last_pub.elapsed() >= cfg.progress_interval {
            self.last_pub = Instant::now();
            if let Some(j) = self.with_job(|j| j.clone()) {
                self.inner.publish("progress", &j);
            }
        }
        // Pause while the write buffer of the recording is full (9.2).
        loop {
            if self.stop() {
                return Err(RenderError::Stopped);
            }
            let rec = self.inner.probe.recording();
            let was = self.paused;
            if rec {
                let fill = self.inner.probe.write_buffer_fill();
                if self.paused && fill < cfg.pause_lo {
                    self.paused = false;
                } else if !self.paused && fill >= cfg.pause_hi {
                    self.paused = true;
                }
            } else {
                self.paused = false;
            }
            if was != self.paused {
                let p = self.paused;
                if let Some(j) = self.with_job(|j| {
                    j.throttled = p;
                    j.clone()
                }) {
                    self.inner.publish("state", &j);
                }
            }
            if !self.paused {
                break;
            }
            std::thread::sleep(cfg.poll);
        }
        // Rate limit while recording.
        if self.inner.probe.recording() && cfg.recording_rate > 0 {
            let from = *self.rate_from.get_or_insert_with(Instant::now);
            self.rate_bytes += bytes;
            let due = Duration::from_secs_f64(self.rate_bytes as f64 / cfg.recording_rate as f64);
            while from.elapsed() < due {
                if self.stop() {
                    return Err(RenderError::Stopped);
                }
                std::thread::sleep((due - from.elapsed()).min(cfg.poll));
            }
        } else {
            self.rate_from = None;
            self.rate_bytes = 0;
        }
        Ok(())
    }
}

fn run_job(inner: &Inner, id: &str, input: JobInput, cancel: &AtomicBool) {
    let dir = inner.cfg.dir.join(id);
    let result = render_all(inner, id, input, cancel, &dir);
    let (state, error) = match result {
        Ok(()) => (JobState::Done, None),
        Err(RenderError::Stopped) if lock(&inner.state).shutdown => (
            JobState::Failed,
            Some(ErrorJson {
                code: "interrupted".into(),
                message: "the recorder is shutting down".into(),
            }),
        ),
        Err(RenderError::Stopped) => (JobState::Cancelled, None),
        Err(RenderError::SourceMissing(m)) => (
            JobState::Failed,
            Some(ErrorJson {
                code: "source_missing".into(),
                message: m,
            }),
        ),
        Err(RenderError::Io(m)) => (
            JobState::Failed,
            Some(ErrorJson {
                code: "io_error".into(),
                message: m,
            }),
        ),
    };
    if state != JobState::Done {
        // no half written files
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                if e.file_name() != "job.json" {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
    let (job, delete) = {
        let mut st = lock(&inner.state);
        let Some(e) = st.jobs.get_mut(id) else { return };
        e.job.state = state;
        e.job.error = error;
        e.job.throttled = false;
        e.job.finished_unix = Some(now_unix());
        e.job.progress.current = None;
        if state != JobState::Done {
            for f in &mut e.job.files {
                f.state = FileState::Pending;
            }
        }
        (e.job.clone(), e.delete_after)
    };
    if delete {
        {
            let mut st = lock(&inner.state);
            st.jobs.remove(id);
            st.order.retain(|x| x != id);
        }
        let _ = std::fs::remove_dir_all(&dir);
        inner.publish_deleted(&job);
    } else {
        persist(&inner.cfg.dir, &job);
        inner.publish("state", &job);
    }
}

fn render_all(
    inner: &Inner,
    id: &str,
    input: JobInput,
    cancel: &AtomicBool,
    dir: &Path,
) -> Result<(), RenderError> {
    let JobInput {
        project,
        library_dir,
        live,
        plan,
    } = input;
    std::fs::create_dir_all(dir).map_err(|e| RenderError::Io(format!("{}: {e}", dir.display())))?;
    let mut takes: HashMap<String, TakeJson> = HashMap::new();
    let mut running = HashSet::new();
    for t in live {
        running.insert(t.id.clone());
        takes.insert(t.id.clone(), t);
    }
    for c in project.clips.values() {
        if !takes.contains_key(&c.take_id) {
            if let Some(t) = takes::read(&library_dir, &c.take_id) {
                takes.insert(t.id.clone(), t);
            }
        }
    }
    let snap = Snapshot {
        project,
        takes,
        library_dir,
        running,
    };
    for f in &plan.files {
        render::preflight(&snap, f)?;
    }
    let mut hooks = JobHooks {
        inner,
        id,
        cancel,
        paused: false,
        rate_from: None,
        rate_bytes: 0,
        last_pub: Instant::now(),
    };
    for (i, f) in plan.files.iter().enumerate() {
        if hooks.stop() {
            return Err(RenderError::Stopped);
        }
        hooks.with_job(|j| {
            j.files[i].state = FileState::Writing;
            j.progress.current = Some(f.name.clone());
        });
        let clipped = render::render_file(
            &snap,
            f,
            &dir.join(&f.name),
            0x9E37_79B9_7F4A_7C15 ^ i as u64,
            inner.cfg.block_frames,
            &mut hooks,
        )?;
        let job = hooks.with_job(|j| {
            j.files[i].state = FileState::Done;
            j.progress.files_done += 1;
            j.clipped_samples += clipped;
            j.clone()
        });
        if let Some(j) = job {
            inner.publish("progress", &j);
        }
    }
    Ok(())
}
