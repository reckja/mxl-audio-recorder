//! Pass-through (SPECIFICATION.md 3.4): while a slot is armed and its switch is on, the
//! input goes to an output flow.
//!
//! The pass-through runs in its own thread, separate from the reader thread: it reads the
//! slot ring the reader fills (as the writer thread does) and writes the same sample
//! indexes into the output flow. It therefore never blocks the recording path and the
//! reader thread does nothing extra (no allocation, no lock, no logging there). The output
//! lags the input by the reader's safety margin (`ReaderTuning`, 50 ms by default) plus the
//! poll interval of this thread ([`POLL`]).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use uuid::Uuid;

use super::reader::SlotRt;

/// Frames per write to the output flow.
const CHUNK: usize = 4096;
/// Poll interval of the pass-through thread.
pub const POLL: Duration = Duration::from_millis(5);
/// A failed open is tried again after this time.
const RETRY: Duration = Duration::from_secs(1);

/// An output flow that takes planar float32 samples.
pub trait FlowSink: Send {
    /// Write `count` frames per channel, `[end - count, end)` on the platform clock index.
    /// `data` is planar with `stride` frames per channel.
    fn write(&mut self, end: u64, count: usize, data: &[f32], stride: usize) -> Result<(), String>;
}

/// What opening an output flow gives.
pub struct OpenedSink {
    pub sink: Box<dyn FlowSink>,
    pub domain_id: Uuid,
    pub flow_id: Uuid,
}

/// Opens the output flow of a slot.
pub trait SinkFactory: Send + Sync {
    /// `label`: the slot's display name. `Err` is the reason, shown in the status.
    fn open(&self, slot: &str, channels: usize, label: &str) -> Result<OpenedSink, String>;
}

pub type SharedSinkFactory = Arc<dyn SinkFactory>;

/// Counters of one slot's pass-through, read by the status.
#[derive(Default)]
pub struct ThruRt {
    /// The output is being written right now (armed, switched on, flow open).
    pub active: AtomicBool,
    pub frames: AtomicU64,
    pub errors: AtomicU64,
    pub flow: Mutex<Option<(Uuid, Uuid)>>,
    pub last_error: Mutex<Option<String>>,
}

impl ThruRt {
    fn fail(&self, what: String) {
        self.errors.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut l) = self.last_error.lock() {
            *l = Some(what);
        }
    }
}

/// What the thread of one connected slot needs.
pub struct ThruJob {
    pub slot: String,
    pub label: Arc<Mutex<String>>,
    pub channels: usize,
    pub rt: Arc<SlotRt>,
    pub armed: Arc<AtomicBool>,
    pub thru: Arc<AtomicBool>,
    pub factory: Option<SharedSinkFactory>,
    pub state: Arc<ThruRt>,
    pub stop: Arc<AtomicBool>,
}

/// Thread body.
pub fn run(job: ThruJob) {
    let ThruJob {
        slot,
        label,
        channels,
        rt,
        armed,
        thru,
        factory,
        state,
        stop,
    } = job;
    let mut sink: Option<Box<dyn FlowSink>> = None;
    let mut tail: Option<u64> = None;
    let mut retry_at = Instant::now();
    let mut buf = vec![0.0f32; channels * CHUNK];
    let cap = rt.ring.capacity() as u64;
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(POLL);
        let on = armed.load(Ordering::Relaxed) && thru.load(Ordering::Relaxed);
        if !on {
            // Off: nothing is written, and the next start begins at the live head.
            state.active.store(false, Ordering::Relaxed);
            tail = None;
            continue;
        }
        if sink.is_none() {
            let Some(f) = factory.as_ref() else {
                if state.last_error.lock().is_ok_and(|l| l.is_none()) {
                    state.fail("no output domain is configured".into());
                }
                state.active.store(false, Ordering::Relaxed);
                continue;
            };
            if Instant::now() < retry_at {
                continue;
            }
            let name = label.lock().map(|n| n.clone()).unwrap_or_default();
            match f.open(&slot, channels, &name) {
                Ok(o) => {
                    if let Ok(mut fl) = state.flow.lock() {
                        *fl = Some((o.domain_id, o.flow_id));
                    }
                    if let Ok(mut l) = state.last_error.lock() {
                        *l = None;
                    }
                    sink = Some(o.sink);
                }
                Err(e) => {
                    state.fail(format!("open output flow: {e}"));
                    retry_at = Instant::now() + RETRY;
                    continue;
                }
            }
        }
        let Some(out) = sink.as_mut() else { continue };
        let head = rt.ring.head();
        let mut at = tail.unwrap_or(head);
        // Frames the ring no longer holds are skipped (this thread was held up).
        at = at.max(head.saturating_sub(cap));
        while at < head {
            let n = ((head - at) as usize).min(CHUNK);
            let _ = rt.ring.read(at, n, &mut buf, CHUNK);
            match out.write(at + n as u64, n, &buf, CHUNK) {
                Ok(()) => {
                    state.frames.fetch_add(n as u64, Ordering::Relaxed);
                    state.active.store(true, Ordering::Relaxed);
                }
                Err(e) => {
                    state.fail(format!("write: {e}"));
                    // Drop the flow and open it again later.
                    sink = None;
                    state.active.store(false, Ordering::Relaxed);
                    retry_at = Instant::now() + RETRY;
                    break;
                }
            }
            at += n as u64;
        }
        tail = Some(at);
    }
    state.active.store(false, Ordering::Relaxed);
}
