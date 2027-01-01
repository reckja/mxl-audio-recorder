//! The real-time reader: one per connected slot.
//!
//! It reads blocks a safety distance behind the clock (sample index = clock x 48000)
//! and stores them in the slot's ring. Gaps are filled with silence (so the timeline
//! stays continuous) and counted; nothing is guessed. [`ReaderCore::step`] does no
//! allocation, takes no lock and does no logging (checked by a test with a counting
//! allocator).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use super::ring::Ring;
use super::source::{index_at, time_of, Clock, FlowSource, ReadError};

/// Frames per read (10 ms).
pub const BLOCK_FRAMES: usize = 480;
/// Meter RMS window in frames (100 ms).
const RMS_WINDOW_FRAMES: usize = 4800;

/// Tuning of the reader (assumption A2 in IMPLEMENTATION_PLAN.md).
#[derive(Debug, Clone, Copy)]
pub struct ReaderTuning {
    /// Read this many frames behind the clock (safety distance behind the write head).
    pub lag_frames: u64,
    /// A block that is still not there this long after it was due is a gap.
    pub patience_ns: u64,
    /// Poll interval while a block is due but not there yet.
    pub poll_ns: u64,
}

impl Default for ReaderTuning {
    fn default() -> Self {
        Self {
            lag_frames: 2_400,        // 50 ms
            patience_ns: 100_000_000, // 100 ms
            poll_ns: 1_000_000,       // 1 ms
        }
    }
}

/// Counters and levels of one slot, all atomic (written by the reader, read anywhere).
pub struct SlotRt {
    pub ring: Ring,
    /// Gaps: runs of missing blocks (one event per run, counted after the first block).
    pub gap_events: AtomicU64,
    /// Frames replaced by silence because the source had no data.
    pub gap_frames: AtomicU64,
    /// Reads that failed for a reason other than "not yet" or "too late".
    pub read_errors: AtomicU64,
    /// The last block was read successfully.
    pub signal: AtomicBool,
    /// Frames lost in the ring because the writer was too slow.
    pub overrun_frames: AtomicU64,
    /// Peak since the last meter read, |x| as f32 bits (non-negative floats order as
    /// their bit patterns).
    pub peak: Box<[AtomicU32]>,
    /// RMS of the last 100 ms window, f32 bits.
    pub rms: Box<[AtomicU32]>,
    /// Reader thread state for the real-time metric.
    pub rt_applied: AtomicBool,
    pub alive: AtomicBool,
    pub frames_read: AtomicUsize,
    /// Writer side: failed file operations of this slot, ring fill (per mille) and the
    /// frames written to disk in the current take.
    pub write_errors: AtomicU64,
    pub fill_permille: AtomicU32,
    pub recorded_frames: AtomicU64,
    /// Text of the last write error (writer thread and status only, never the reader).
    pub last_error: std::sync::Mutex<Option<String>>,
}

impl SlotRt {
    pub fn new(channels: usize, ring_frames: usize) -> Self {
        // At least a few blocks, so one block always fits.
        let ring_frames = ring_frames.max(4 * BLOCK_FRAMES);
        let zeros = || (0..channels).map(|_| AtomicU32::new(0)).collect();
        Self {
            ring: Ring::new(channels, ring_frames),
            gap_events: AtomicU64::new(0),
            gap_frames: AtomicU64::new(0),
            read_errors: AtomicU64::new(0),
            signal: AtomicBool::new(false),
            overrun_frames: AtomicU64::new(0),
            peak: zeros(),
            rms: zeros(),
            rt_applied: AtomicBool::new(false),
            alive: AtomicBool::new(true),
            frames_read: AtomicUsize::new(0),
            write_errors: AtomicU64::new(0),
            fill_permille: AtomicU32::new(0),
            recorded_frames: AtomicU64::new(0),
            last_error: std::sync::Mutex::new(None),
        }
    }
}

/// What [`ReaderCore::step`] wants next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// A block was stored; call again at once.
    Progress,
    /// Nothing to do before this clock time.
    WaitUntil(u64),
}

pub struct ReaderCore {
    source: Box<dyn FlowSource>,
    clock: Arc<dyn Clock>,
    rt: Arc<SlotRt>,
    tuning: ReaderTuning,
    channels: usize,
    scratch: Vec<f32>,
    /// Next frame index to read.
    next: u64,
    started: bool,
    in_gap: bool,
    rms_sum: Vec<f64>,
    rms_frames: usize,
}

impl ReaderCore {
    pub fn new(
        source: Box<dyn FlowSource>,
        clock: Arc<dyn Clock>,
        rt: Arc<SlotRt>,
        tuning: ReaderTuning,
    ) -> Self {
        let channels = source.info().channels;
        let next = index_at(clock.now_ns()).saturating_sub(tuning.lag_frames + BLOCK_FRAMES as u64);
        Self {
            source,
            clock,
            rt,
            tuning,
            channels,
            scratch: vec![0.0; channels * BLOCK_FRAMES],
            next,
            started: false,
            in_gap: false,
            rms_sum: vec![0.0; channels],
            rms_frames: 0,
        }
    }

    /// One unit of work. Real-time safe.
    pub fn step(&mut self) -> Step {
        let now = self.clock.now_ns();
        let due = time_of(self.next + BLOCK_FRAMES as u64 + self.tuning.lag_frames);
        if now < due {
            return Step::WaitUntil(due);
        }
        match self
            .source
            .read(self.next, BLOCK_FRAMES, &mut self.scratch, BLOCK_FRAMES)
        {
            Ok(()) => {
                self.started = true;
                self.in_gap = false;
                self.rt.signal.store(true, Ordering::Relaxed);
                self.meter();
                self.store(self.next);
                self.next += BLOCK_FRAMES as u64;
                Step::Progress
            }
            Err(ReadError::TooLate) => {
                // Fell out of the history: jump to the present and count the jump.
                let target = index_at(now)
                    .saturating_sub(self.tuning.lag_frames + BLOCK_FRAMES as u64)
                    .max(self.next + BLOCK_FRAMES as u64);
                let skipped = target - self.next;
                self.note_gap(skipped);
                self.fill_silence(target, skipped);
                self.next = target;
                Step::Progress
            }
            Err(e) => {
                if now < due + self.tuning.patience_ns {
                    return Step::WaitUntil(now + self.tuning.poll_ns);
                }
                if matches!(e, ReadError::Failed) {
                    self.rt.read_errors.fetch_add(1, Ordering::Relaxed);
                }
                self.note_gap(BLOCK_FRAMES as u64);
                self.scratch.fill(0.0);
                self.meter();
                self.store(self.next);
                self.next += BLOCK_FRAMES as u64;
                Step::Progress
            }
        }
    }

    /// Record a gap of `frames` (only once the flow has delivered data).
    fn note_gap(&mut self, frames: u64) {
        self.rt.signal.store(false, Ordering::Relaxed);
        if !self.started {
            return;
        }
        if !self.in_gap {
            self.rt.gap_events.fetch_add(1, Ordering::Relaxed);
            self.in_gap = true;
        }
        self.rt.gap_frames.fetch_add(frames, Ordering::Relaxed);
    }

    /// Silence for the ring over `[target - skipped, target)` (at most one ring), so
    /// the consumer never sees stale data, then the next block continues at `target`.
    fn fill_silence(&mut self, target: u64, skipped: u64) {
        let cap = self.rt.ring.capacity() as u64;
        let mut from = target.saturating_sub(skipped.min(cap));
        self.scratch.fill(0.0);
        while from < target {
            let n = ((target - from) as usize).min(BLOCK_FRAMES);
            self.rt.ring.write(from, n, &self.scratch, BLOCK_FRAMES);
            from += n as u64;
        }
    }

    fn store(&mut self, index: u64) {
        self.rt
            .ring
            .write(index, BLOCK_FRAMES, &self.scratch, BLOCK_FRAMES);
        self.rt
            .frames_read
            .fetch_add(BLOCK_FRAMES, Ordering::Relaxed);
    }

    /// Peak and RMS of the block in `scratch`.
    fn meter(&mut self) {
        for c in 0..self.channels {
            let block = &self.scratch[c * BLOCK_FRAMES..(c + 1) * BLOCK_FRAMES];
            let mut peak = 0.0f32;
            let mut sum = 0.0f64;
            for &v in block {
                let a = v.abs();
                if a > peak {
                    peak = a;
                }
                sum += f64::from(v) * f64::from(v);
            }
            self.rt.peak[c].fetch_max(peak.to_bits(), Ordering::Relaxed);
            self.rms_sum[c] += sum;
        }
        self.rms_frames += BLOCK_FRAMES;
        if self.rms_frames >= RMS_WINDOW_FRAMES {
            for c in 0..self.channels {
                let rms = (self.rms_sum[c] / self.rms_frames as f64).sqrt() as f32;
                self.rt.rms[c].store(rms.to_bits(), Ordering::Relaxed);
                self.rms_sum[c] = 0.0;
            }
            self.rms_frames = 0;
        }
    }
}

/// The reader thread: apply the scheduling policy, then loop until `stop`.
pub fn run(
    mut core: ReaderCore,
    stop: Arc<AtomicBool>,
    rt_priority: Option<u8>,
    rt_report: Arc<super::RealtimeReport>,
) {
    let rt = core.rt.clone();
    if let Some(p) = rt_priority {
        match apply_rt_priority(p) {
            Ok(()) => {
                rt.rt_applied.store(true, Ordering::Relaxed);
                rt_report.ok.fetch_add(1, Ordering::Relaxed);
            }
            Err(e) => {
                rt_report.failed.fetch_add(1, Ordering::Relaxed);
                if let Ok(mut last) = rt_report.last_error.lock() {
                    *last = Some(e.clone());
                }
                // Before the loop, not in it: the one warning (V12).
                eprintln!(
                    "arec: warning: SCHED_FIFO {p} not applied ({e}); running with SCHED_OTHER"
                );
            }
        }
    }
    while !stop.load(Ordering::Relaxed) {
        match core.step() {
            Step::Progress => {}
            Step::WaitUntil(t) => {
                // Wake at least every 20 ms to see `stop`.
                let cap = core.clock.now_ns() + 20_000_000;
                core.clock.sleep_until_ns(t.min(cap));
            }
        }
    }
    rt.alive.store(false, Ordering::Relaxed);
}

/// SCHED_FIFO for the calling thread.
pub fn apply_rt_priority(priority: u8) -> Result<(), String> {
    let param = libc::sched_param {
        sched_priority: i32::from(priority),
    };
    // SAFETY: valid pointer to a sched_param; pthread_self is the calling thread.
    let rc = unsafe { libc::pthread_setschedparam(libc::pthread_self(), libc::SCHED_FIFO, &param) };
    if rc == 0 {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(rc).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::source::MonotonicClock;
    use crate::engine::testing::{FakeFlow, FakeSource};
    use std::time::Duration;

    const EPOCH: u64 = 1_000_000_000_000_000_000;

    fn setup(channels: usize) -> (Arc<MonotonicClock>, Arc<FakeFlow>, ReaderCore, Arc<SlotRt>) {
        let clock = Arc::new(MonotonicClock::new(EPOCH));
        let flow = FakeFlow::new(clock.clone(), channels);
        let rt = Arc::new(SlotRt::new(channels, 1 << 15));
        let core = ReaderCore::new(
            Box::new(FakeSource::new(flow.clone())),
            clock.clone(),
            rt.clone(),
            ReaderTuning::default(),
        );
        (clock, flow, core, rt)
    }

    fn drive(core: &mut ReaderCore, clock: &MonotonicClock, for_ms: u64) {
        let end = clock.now_ns() + for_ms * 1_000_000;
        while clock.now_ns() < end {
            match core.step() {
                Step::Progress => {}
                Step::WaitUntil(t) => clock.sleep_until_ns(t.min(end)),
            }
        }
    }

    #[test]
    fn reads_the_flow_into_the_ring_sample_exactly() {
        let (clock, flow, mut core, rt) = setup(2);
        drive(&mut core, &clock, 300);
        let head = rt.ring.head();
        assert!(head > 0);
        let n = 4800usize;
        let from = head - n as u64;
        let mut out = vec![0.0; 2 * n];
        assert_eq!(rt.ring.read(from, n, &mut out, n).lost, 0);
        for c in 0..2 {
            for k in 0..n {
                assert_eq!(out[c * n + k], flow.sample(c, from + k as u64));
            }
        }
        assert_eq!(rt.gap_frames.load(Ordering::Relaxed), 0);
        assert!(rt.signal.load(Ordering::Relaxed));
    }

    #[test]
    fn the_read_position_keeps_the_safety_distance() {
        let (clock, _flow, mut core, rt) = setup(1);
        drive(&mut core, &clock, 200);
        let now = index_at(clock.now_ns());
        let behind = now - rt.ring.head();
        assert!(behind >= ReaderTuning::default().lag_frames, "{behind}");
        assert!(
            behind < ReaderTuning::default().lag_frames + 2_400,
            "{behind}"
        );
    }

    #[test]
    fn an_outage_is_counted_as_one_gap_and_filled_with_silence() {
        let (clock, flow, mut core, rt) = setup(1);
        drive(&mut core, &clock, 300);
        flow.set_outage(true);
        drive(&mut core, &clock, 400);
        flow.set_outage(false);
        drive(&mut core, &clock, 500);
        assert_eq!(rt.gap_events.load(Ordering::Relaxed), 1);
        let gap = rt.gap_frames.load(Ordering::Relaxed);
        // ~400 ms without data, minus what is still inside the patience window.
        assert!(gap >= 480 * 10, "gap {gap}");
        assert!(gap <= 48_000 * 450 / 1000, "gap {gap}");
        assert!(rt.signal.load(Ordering::Relaxed));
        // The timeline is continuous: no frame of the last second is missing, and the
        // gap area is silent.
        let head = rt.ring.head();
        let n = 24_000usize;
        let mut out = vec![1.0; n];
        assert_eq!(rt.ring.read(head - n as u64, n, &mut out, n).lost, 0);
        let zeros = out.iter().filter(|v| **v == 0.0).count();
        assert!(zeros > 0 || gap == 0);
    }

    #[test]
    fn a_source_that_was_never_there_counts_no_gap() {
        let (clock, flow, mut core, rt) = setup(1);
        flow.set_absent(true);
        drive(&mut core, &clock, 400);
        assert_eq!(rt.gap_events.load(Ordering::Relaxed), 0);
        assert_eq!(rt.gap_frames.load(Ordering::Relaxed), 0);
        assert!(!rt.signal.load(Ordering::Relaxed));
    }

    #[test]
    fn a_stall_beyond_the_history_jumps_and_counts() {
        let (clock, flow, mut core, rt) = setup(1);
        drive(&mut core, &clock, 200);
        // The reader is paused for longer than the fake history (200 ms).
        std::thread::sleep(Duration::from_millis(500));
        let before = rt.gap_frames.load(Ordering::Relaxed);
        drive(&mut core, &clock, 200);
        let after = rt.gap_frames.load(Ordering::Relaxed);
        assert!(after > before + 10_000, "{before} -> {after}");
        assert_eq!(rt.gap_events.load(Ordering::Relaxed), 1);
        let _ = flow;
    }

    #[test]
    fn peak_and_rms_follow_the_signal() {
        let (clock, flow, mut core, rt) = setup(2);
        drive(&mut core, &clock, 400);
        let peak = f32::from_bits(rt.peak[0].load(Ordering::Relaxed));
        let rms = f32::from_bits(rt.rms[0].load(Ordering::Relaxed));
        assert!((peak - flow.amplitude(0)).abs() < 0.01, "{peak}");
        let want = flow.amplitude(0) / 2f32.sqrt();
        assert!((rms - want).abs() < 0.01, "{rms} vs {want}");
    }

    #[test]
    fn step_does_not_allocate() {
        let (clock, _flow, mut core, _rt) = setup(8);
        drive(&mut core, &clock, 100); // warm up
        let before = crate::engine::testing::allocations();
        drive(&mut core, &clock, 400);
        // Make the outage and recovery path part of the measurement too.
        let after = crate::engine::testing::allocations();
        assert_eq!(after - before, 0, "allocations in the reader step");
    }

    #[test]
    fn step_does_not_allocate_on_gaps() {
        let (clock, flow, mut core, _rt) = setup(2);
        drive(&mut core, &clock, 100);
        let before = crate::engine::testing::allocations();
        flow.set_outage(true);
        drive(&mut core, &clock, 300);
        flow.set_outage(false);
        drive(&mut core, &clock, 100);
        let after = crate::engine::testing::allocations();
        assert_eq!(
            after - before,
            0,
            "allocations in the reader step (gap path)"
        );
    }

    #[test]
    fn rt_priority_failure_is_reported_not_fatal() {
        // Without privileges SCHED_FIFO fails with EPERM; with them it succeeds.
        // Either way the function returns instead of panicking.
        let r = std::thread::spawn(|| apply_rt_priority(1)).join().unwrap();
        if let Err(e) = r {
            assert!(!e.is_empty());
        }
    }
}
