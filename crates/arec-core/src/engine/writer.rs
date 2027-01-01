//! The writer thread: drains the slot rings into one mono WAV per channel.
//!
//! All disk access of the recorder happens here (V12: the audio thread never writes
//! to disk). Files go to `<library>/<take-id>/<slot>_<channel>.wav`; a channel that
//! outgrows the file size limit continues in `<slot>_<channel>_p<N>.wav`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::reader::SlotRt;
#[cfg(test)]
use super::wav;
use super::wav::{WavMeta, WavWriter};
use super::window::{self, FileEntry, Limit, RingShared, RingSpec, Seg, BYTES_PER_FRAME};
use super::{Error, TakeFile, TakeId, TakeSummary};

/// Frames per copy out of the ring.
const CHUNK: usize = 4096;
const LOOP_INTERVAL: Duration = Duration::from_millis(10);

/// A slot as the writer sees it.
#[derive(Clone)]
pub struct WriterSlot {
    pub key: String,
    pub armed: Arc<AtomicBool>,
    pub rt: Arc<SlotRt>,
    pub channels: usize,
    /// Display name for the channel names in the iXML block.
    pub name: Arc<Mutex<String>>,
}

pub struct TakeRequest {
    pub id: TakeId,
    pub name: String,
    pub dir: PathBuf,
    pub start_index: u64,
    pub unix_seconds: u64,
    /// Ring recording: the rules and the resolved segment length in frames.
    pub ring: Option<(RingSpec, u64)>,
}

pub enum Command {
    Start(TakeRequest, Sender<Result<(), Error>>),
    Stop(Sender<Result<TakeSummary, Error>>),
    Shutdown,
}

#[derive(Clone, Copy)]
pub struct WriterConfig {
    pub max_file_bytes: u64,
    pub flush_interval: Duration,
}

struct Rec {
    writers: Vec<WavWriter>,
    part: u32,
    /// Index of the first frame of the current part.
    part_start: u64,
    /// Frames written in the current part.
    part_frames: u64,
}

struct SlotState {
    /// Next frame index to take from the ring.
    tail: u64,
    /// Frames written to disk for this slot in this take (including silence for lost frames).
    written: u64,
    rec: Option<Rec>,
    next_part: u32,
    files: Vec<TakeFile>,
    failed: bool,
}

struct Active {
    req: TakeRequest,
    slots: HashMap<String, SlotState>,
    ring: RingLive,
}

/// What the writer knows of the ring window between two evaluations.
#[derive(Default)]
struct RingLive {
    /// Window without the running segment, as of the last evaluation.
    base_frames: u64,
    base_bytes: u64,
    /// Number of the running segment and the channels written into it.
    cur_k: u64,
    channels: u64,
    segments: u64,
}

pub fn file_name(slot: &str, channel: usize, part: u32) -> String {
    if part <= 1 {
        format!("{slot}_{channel:02}.wav")
    } else {
        format!("{slot}_{channel:02}_p{part}.wav")
    }
}

fn note_error(rt: &SlotRt, what: String) {
    rt.write_errors.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut l) = rt.last_error.lock() {
        *l = Some(what);
    }
}

fn channel_name(name: &str, channels: usize, channel: usize) -> String {
    if channels == 1 {
        name.to_string()
    } else {
        format!("{name} {channel}")
    }
}

fn open_part(
    dir: &Path,
    slot: &WriterSlot,
    take: &TakeRequest,
    part: u32,
    start: u64,
    cfg: &WriterConfig,
) -> std::io::Result<Rec> {
    let name = slot.name.lock().map(|n| n.clone()).unwrap_or_default();
    let mut writers = Vec::with_capacity(slot.channels);
    for c in 1..=slot.channels {
        let meta = WavMeta {
            start_index: start,
            channel_name: channel_name(&name, slot.channels, c),
            channel_index: c as u32,
            take_name: take.name.clone(),
            part,
            unix_seconds: take.unix_seconds,
        };
        writers.push(WavWriter::create(
            &dir.join(file_name(&slot.key, c, part)),
            &meta,
            cfg.max_file_bytes,
        )?);
    }
    Ok(Rec {
        writers,
        part,
        part_start: start,
        part_frames: 0,
    })
}

impl Rec {
    fn close(self, slot: &str, files: &mut Vec<TakeFile>) -> std::io::Result<()> {
        let mut result = Ok(());
        for (i, w) in self.writers.into_iter().enumerate() {
            let path = w.path().to_path_buf();
            let frames = w.frames();
            if let Err(e) = w.finish() {
                result = Err(e);
            }
            files.push(TakeFile {
                slot: slot.to_string(),
                channel: i as u32 + 1,
                part: self.part,
                file: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                start_index: self.part_start,
                frames,
            });
        }
        result
    }
}

pub struct Writer {
    cfg: WriterConfig,
    slots: Arc<Mutex<Vec<WriterSlot>>>,
    active: Option<Active>,
    last_flush: Instant,
    bufs: Vec<f32>,
    shared: Arc<RingShared>,
}

/// Write `n` frames from `bufs` (planar, stride CHUNK) to all channel files of the
/// slot, continuing in a new part when the size limit or (ring recording) a segment
/// boundary is reached. The new part begins at the next sample: nothing is lost or written
/// twice. Returns `true` when a new part was opened.
fn write_chunk(
    cfg: &WriterConfig,
    bufs: &[f32],
    n: usize,
    req: &TakeRequest,
    slot: &WriterSlot,
    state: &mut SlotState,
) -> std::io::Result<bool> {
    let mut off = 0;
    let mut rotated = false;
    while off < n {
        let Some(rec) = state.rec.as_mut() else {
            return Ok(rotated);
        };
        let idx = state.tail + off as u64;
        let mut cap = rec.writers[0].remaining_frames() as usize;
        let mut rotate = cap == 0;
        if let Some((_, seg)) = req.ring {
            let since = idx.saturating_sub(req.start_index);
            if rec.part_frames > 0 && idx > req.start_index && since.is_multiple_of(seg) {
                rotate = true;
            } else {
                cap = cap.min((seg - since % seg) as usize);
            }
        }
        if rotate {
            if let Some(rec) = state.rec.take() {
                rec.close(&slot.key, &mut state.files)?;
            }
            let part = state.next_part;
            state.next_part += 1;
            state.rec = Some(open_part(&req.dir, slot, req, part, idx, cfg)?);
            rotated = true;
            continue;
        }
        let m = (n - off).min(cap);
        for (c, w) in rec.writers.iter_mut().enumerate() {
            w.write(&bufs[c * CHUNK + off..c * CHUNK + off + m])?;
        }
        rec.part_frames += m as u64;
        off += m;
    }
    Ok(rotated)
}

/// Evaluate the ring window: what the library holds of ring takes plus this take, delete
/// the oldest whole segments that do not fit (SPECIFICATION.md 3.1), publish the status.
fn evaluate_ring(st: &mut Active, shared: &RingShared) {
    let Some((spec, seg)) = st.req.ring else {
        return;
    };
    let Some(lib) = st.req.dir.parent().map(Path::to_path_buf) else {
        return;
    };
    let id = st.req.id.as_str().to_string();
    let take_start = st.req.start_index;
    // Files of this take: closed ones and the parts that are open.
    let mut files: Vec<FileEntry> = Vec::new();
    let mut open_min_k = u64::MAX;
    let mut cur_k = 0;
    let mut channels = 0u64;
    for state in st.slots.values() {
        for f in &state.files {
            files.push(FileEntry {
                file: f.file.clone(),
                start_index: f.start_index,
                frames: f.frames,
            });
        }
        if let Some(rec) = &state.rec {
            let k = window::segment_of(rec.part_start, take_start, seg);
            open_min_k = open_min_k.min(k);
            cur_k = cur_k.max(k);
            channels += rec.writers.len() as u64;
            for w in &rec.writers {
                files.push(FileEntry {
                    file: w
                        .path()
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    start_index: rec.part_start,
                    frames: w.frames(),
                });
            }
        }
    }
    let mut segs: Vec<Seg> = window::segments_of(
        &id,
        take_start,
        seg,
        &files,
        &st.req.dir,
        |k| k < open_min_k,
        false,
    );
    let mut others = window::ring_takes(&lib, Some(&id));
    for t in &others {
        segs.extend(t.segments(spec.protect));
    }
    let running = segs
        .iter()
        .find(|s| s.take == id && s.k == cur_k)
        .map(|s| (s.frames, s.bytes))
        .unwrap_or((0, 0));
    let reserve = match spec.limit {
        Limit::Frames(_) => seg.saturating_sub(running.0),
        Limit::Bytes(_) => (seg * BYTES_PER_FRAME * channels.max(1)).saturating_sub(running.1),
    };
    let plan = window::select_prune(&segs, spec.limit, reserve);
    let mut pruned_segments = 0;
    let mut pruned_takes = 0;
    for (take, k) in &plan.delete {
        if *take == id {
            for state in st.slots.values_mut() {
                state.files.retain(|f| {
                    let hit = window::segment_of(f.start_index, take_start, seg) == *k;
                    if hit {
                        let _ = std::fs::remove_file(st.req.dir.join(&f.file));
                    }
                    !hit
                });
            }
        } else if let Some(t) = others.iter_mut().find(|t| t.id == *take) {
            match window::delete_segment(t, *k) {
                Ok(removed) => {
                    pruned_takes += u64::from(removed);
                    t.files.retain(|f| {
                        window::segment_of(f.start_index, t.start_index, t.segment_frames) != *k
                    });
                }
                Err(e) => {
                    eprintln!("arec: ring: deleting segment {k} of take {take} failed: {e}");
                    continue;
                }
            }
        }
        pruned_segments += 1;
    }
    let gone = |s: &Seg| plan.delete.iter().any(|(t, k)| *t == s.take && *k == s.k);
    let kept: Vec<&Seg> = segs.iter().filter(|s| !gone(s)).collect();
    let base = kept.iter().filter(|s| !(s.take == id && s.k >= cur_k));
    st.ring = RingLive {
        base_frames: base.clone().map(|s| s.frames).sum(),
        base_bytes: base.map(|s| s.bytes).sum(),
        cur_k,
        channels,
        segments: kept.len() as u64,
    };
    shared.update(|s| {
        s.active = true;
        s.take = Some(id.clone());
        s.segment_frames = seg;
        s.pruned_segments += pruned_segments;
        s.pruned_takes += pruned_takes;
        s.limit_exceeded = plan.exceeded;
    });
    publish_live(st, shared);
    shared.changes.fetch_add(1, Ordering::Relaxed);
}

/// Window size including the part of the running segment written so far.
fn publish_live(st: &Active, shared: &RingShared) {
    let Some((_, seg)) = st.req.ring else {
        return;
    };
    let tail = st.slots.values().map(|s| s.tail).max().unwrap_or(0);
    let open = tail
        .saturating_sub(window::segment_start(
            st.req.start_index,
            st.ring.cur_k,
            seg,
        ))
        .min(seg);
    shared.update(|s| {
        s.window_frames = st.ring.base_frames + open;
        s.window_bytes = st.ring.base_bytes + open * BYTES_PER_FRAME * st.ring.channels;
        s.segments = st.ring.segments;
    });
}

/// Copy frames from the ring to the files until `tail` reaches the head (or `until`).
/// Frames the ring lost (writer too slow) become silence in the file and are counted.
fn drain(
    cfg: &WriterConfig,
    bufs: &mut Vec<f32>,
    st: &mut Active,
    slot: &WriterSlot,
    until: Option<u64>,
    shared: &RingShared,
) {
    let ring = &slot.rt.ring;
    let cap = ring.capacity() as u64;
    if bufs.len() < slot.channels * CHUNK {
        bufs.resize(slot.channels * CHUNK, 0.0);
    }
    loop {
        let Active { req, slots, .. } = &mut *st;
        let Some(state) = slots.get_mut(&slot.key) else {
            return;
        };
        if state.rec.is_none() {
            return;
        }
        let head = ring.head();
        let limit = until.map_or(head, |u| u.min(head));
        slot.rt.fill_permille.store(
            (head.saturating_sub(state.tail).min(cap) * 1000 / cap) as u32,
            Ordering::Relaxed,
        );
        if state.tail >= limit {
            return;
        }
        // Frames older than the ring holds are gone.
        let oldest = head.saturating_sub(cap);
        let (n, lost) = if state.tail < oldest {
            let lost = ((oldest - state.tail) as usize).min(CHUNK);
            bufs[..slot.channels * CHUNK].fill(0.0);
            (lost, lost)
        } else {
            let n = ((limit - state.tail) as usize).min(CHUNK);
            let r = ring.read(state.tail, n, &mut bufs[..slot.channels * CHUNK], CHUNK);
            (n, r.lost)
        };
        if lost > 0 {
            slot.rt
                .overrun_frames
                .fetch_add(lost as u64, Ordering::Relaxed);
        }
        let rotated = match write_chunk(cfg, bufs, n, req, slot, state) {
            Ok(r) => r,
            Err(e) => {
                note_error(&slot.rt, format!("write: {e}"));
                state.failed = true;
                if let Some(rec) = state.rec.take() {
                    let _ = rec.close(&slot.key, &mut state.files);
                }
                return;
            }
        };
        state.tail += n as u64;
        state.written += n as u64;
        slot.rt
            .recorded_frames
            .store(state.written, Ordering::Relaxed);
        if rotated {
            evaluate_ring(st, shared);
        }
    }
}

impl Writer {
    pub fn new(
        cfg: WriterConfig,
        slots: Arc<Mutex<Vec<WriterSlot>>>,
        shared: Arc<RingShared>,
    ) -> Self {
        Self {
            cfg,
            slots,
            active: None,
            last_flush: Instant::now(),
            bufs: Vec::new(),
            shared,
        }
    }

    /// Thread body.
    pub fn run(mut self, rx: Receiver<Command>) {
        loop {
            match rx.recv_timeout(LOOP_INTERVAL) {
                Ok(Command::Start(req, reply)) => {
                    let r = self.start(req);
                    let _ = reply.send(r);
                }
                Ok(Command::Stop(reply)) => {
                    let r = self.stop();
                    let _ = reply.send(r);
                }
                Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                    let _ = self.stop();
                    return;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.tick();
        }
    }

    fn slot_list(&self) -> Vec<WriterSlot> {
        self.slots.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn start(&mut self, req: TakeRequest) -> Result<(), Error> {
        if self.active.is_some() {
            return Err(Error::AlreadyRecording);
        }
        let mut st = Active {
            req,
            slots: HashMap::new(),
            ring: RingLive::default(),
        };
        for slot in self
            .slot_list()
            .iter()
            .filter(|s| s.armed.load(Ordering::Relaxed))
        {
            if let Err(e) = begin_slot(&self.cfg, &mut st, slot, true) {
                // Close what was opened so far; the take directory stays (it is the
                // caller's to remove) but holds no half-written file.
                for s in st.slots.values_mut() {
                    if let Some(rec) = s.rec.take() {
                        let _ = rec.close("", &mut s.files);
                    }
                }
                return Err(Error::Io(format!("{}: {e}", slot.key)));
            }
        }
        self.last_flush = Instant::now();
        if st.req.ring.is_some() {
            evaluate_ring(&mut st, &self.shared);
        }
        self.active = Some(st);
        Ok(())
    }

    fn tick(&mut self) {
        let Some(mut st) = self.active.take() else {
            for s in self.slot_list() {
                s.rt.fill_permille.store(0, Ordering::Relaxed);
            }
            return;
        };
        let slots = self.slot_list();
        // Slots that went away: close their files.
        for (k, state) in st.slots.iter_mut() {
            if !slots.iter().any(|s| &s.key == k) {
                if let Some(rec) = state.rec.take() {
                    let _ = rec.close(k, &mut state.files);
                }
            }
        }
        let flush_due = self.last_flush.elapsed() >= self.cfg.flush_interval;
        for slot in &slots {
            let armed = slot.armed.load(Ordering::Relaxed);
            let recording = st.slots.get(&slot.key).is_some_and(|s| s.rec.is_some());
            if armed && !recording {
                if let Err(e) = begin_slot(&self.cfg, &mut st, slot, false) {
                    note_error(&slot.rt, format!("open files: {e}"));
                    if let Some(s) = st.slots.get_mut(&slot.key) {
                        s.failed = true;
                    }
                }
            } else if !armed && recording {
                close_slot(&self.cfg, &mut self.bufs, &mut st, slot, &self.shared);
            }
            if st.slots.get(&slot.key).is_some_and(|s| s.rec.is_some()) {
                drain(&self.cfg, &mut self.bufs, &mut st, slot, None, &self.shared);
                if flush_due {
                    if let Some(rec) = st.slots.get_mut(&slot.key).and_then(|s| s.rec.as_mut()) {
                        for w in &mut rec.writers {
                            if let Err(e) = w.flush() {
                                note_error(&slot.rt, format!("flush: {e}"));
                            }
                        }
                    }
                }
            } else {
                slot.rt.fill_permille.store(0, Ordering::Relaxed);
            }
        }
        if flush_due {
            self.last_flush = Instant::now();
        }
        if st.req.ring.is_some() {
            publish_live(&st, &self.shared);
        }
        self.active = Some(st);
    }

    fn stop(&mut self) -> Result<TakeSummary, Error> {
        let Some(mut st) = self.active.take() else {
            return Err(Error::NotRecording);
        };
        for slot in self.slot_list() {
            if st.slots.get(&slot.key).is_some_and(|s| s.rec.is_some()) {
                close_slot(&self.cfg, &mut self.bufs, &mut st, &slot, &self.shared);
            }
        }
        // Slots removed during the take may still hold open files.
        for (k, s) in st.slots.iter_mut() {
            if let Some(rec) = s.rec.take() {
                let _ = rec.close(k, &mut s.files);
            }
        }
        if st.req.ring.is_some() {
            publish_live(&st, &self.shared);
            self.shared.update(|s| s.active = false);
        }
        let mut files = Vec::new();
        for (_, s) in st.slots.drain() {
            files.extend(s.files);
        }
        files.sort_by(|a, b| (&a.slot, a.channel, a.part).cmp(&(&b.slot, b.channel, b.part)));
        Ok(TakeSummary {
            id: st.req.id.clone(),
            name: st.req.name.clone(),
            dir: st.req.dir.clone(),
            start_index: st.req.start_index,
            files,
        })
    }
}

/// Open the files of an armed slot. A slot armed at the start of the take begins at
/// the take's start index; one that joins later begins at its current head.
fn begin_slot(
    cfg: &WriterConfig,
    st: &mut Active,
    slot: &WriterSlot,
    initial: bool,
) -> std::io::Result<()> {
    let start = if initial {
        st.req.start_index
    } else {
        st.req.start_index.max(slot.rt.ring.head())
    };
    let state = st.slots.entry(slot.key.clone()).or_insert(SlotState {
        tail: start,
        written: 0,
        rec: None,
        next_part: 1,
        files: Vec::new(),
        failed: false,
    });
    if state.rec.is_some() || state.failed {
        return Ok(());
    }
    state.tail = state.tail.max(start);
    let part = state.next_part;
    state.next_part += 1;
    state.rec = Some(open_part(
        &st.req.dir,
        slot,
        &st.req,
        part,
        state.tail,
        cfg,
    )?);
    Ok(())
}

/// Drain to the current head and close the slot's files.
fn close_slot(
    cfg: &WriterConfig,
    bufs: &mut Vec<f32>,
    st: &mut Active,
    slot: &WriterSlot,
    shared: &RingShared,
) {
    let head = slot.rt.ring.head();
    drain(cfg, bufs, st, slot, Some(head), shared);
    if let Some(state) = st.slots.get_mut(&slot.key) {
        if let Some(rec) = state.rec.take() {
            if let Err(e) = rec.close(&slot.key, &mut state.files) {
                note_error(&slot.rt, format!("close: {e}"));
            }
        }
    }
    slot.rt.fill_permille.store(0, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(channels: usize) -> WriterSlot {
        WriterSlot {
            key: "s".into(),
            armed: Arc::new(AtomicBool::new(true)),
            rt: Arc::new(SlotRt::new(channels, 2048)),
            channels,
            name: Arc::new(Mutex::new("S".into())),
        }
    }

    fn feed(rt: &SlotRt, from: u64, frames: usize) {
        let ch = rt.ring.channels();
        let mut block = vec![0.0f32; ch * 480];
        let mut idx = from;
        let end = from + frames as u64;
        while idx < end {
            for c in 0..ch {
                for k in 0..480 {
                    block[c * 480 + k] = ((idx + k as u64) % 1000) as f32 + 1.0;
                }
            }
            rt.ring.write(idx, 480, &block, 480);
            idx += 480;
        }
    }

    fn start(dir: &Path, slot: &WriterSlot, cfg: &WriterConfig, at: u64) -> Active {
        let mut st = Active {
            req: TakeRequest {
                id: TakeId::new("t").unwrap(),
                name: "t".into(),
                dir: dir.to_path_buf(),
                start_index: at,
                unix_seconds: 0,
                ring: None,
            },
            slots: HashMap::new(),
            ring: RingLive::default(),
        };
        begin_slot(cfg, &mut st, slot, true).unwrap();
        st
    }

    #[test]
    fn frames_the_writer_was_too_slow_for_become_counted_silence() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = WriterConfig {
            max_file_bytes: wav::DEFAULT_MAX_FILE_BYTES,
            flush_interval: Duration::from_secs(1),
        };
        let s = slot(1);
        let base = 10_000u64;
        let mut st = start(dir.path(), &s, &cfg, base);
        // The producer runs 4800 frames ahead of a ring of 2048: the oldest are gone.
        feed(&s.rt, base, 4800);
        let mut bufs = Vec::new();
        drain(&cfg, &mut bufs, &mut st, &s, None, &RingShared::default());
        let lost = s.rt.overrun_frames.load(Ordering::Relaxed);
        assert_eq!(lost, 4800 - 2048);
        let state = st.slots.get_mut("s").unwrap();
        let rec = state.rec.take().unwrap();
        let mut files = Vec::new();
        rec.close("s", &mut files).unwrap();
        let data: Vec<f32> = hound::WavReader::open(dir.path().join("s_01.wav"))
            .unwrap()
            .samples::<f32>()
            .map(|v| v.unwrap())
            .collect();
        // The file keeps the timeline: lost frames are zeros, the rest is exact.
        assert_eq!(data.len(), 4800);
        assert!(data[..lost as usize].iter().all(|v| *v == 0.0));
        for (k, v) in data.iter().enumerate().skip(lost as usize) {
            assert_eq!(*v, ((base + k as u64) % 1000) as f32 + 1.0, "{k}");
        }
    }

    #[test]
    fn a_write_error_fails_only_that_slot_and_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = WriterConfig {
            max_file_bytes: 1300, // a few dozen frames per file: forces a rotation
            flush_interval: Duration::from_secs(1),
        };
        let s = slot(1);
        let mut st = start(dir.path(), &s, &cfg, 0);
        // The directory is gone, so the next part cannot be created.
        std::fs::remove_dir_all(dir.path()).unwrap();
        feed(&s.rt, 0, 1920);
        let mut bufs = Vec::new();
        drain(&cfg, &mut bufs, &mut st, &s, None, &RingShared::default());
        assert!(st.slots["s"].failed);
        assert_eq!(s.rt.write_errors.load(Ordering::Relaxed), 1);
        assert!(s
            .rt
            .last_error
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .starts_with("write:"));
        // A failed slot is not retried within the take.
        assert!(st.slots["s"].rec.is_none());
    }
}
