//! Test helpers: a fake flow (sine) and a counting allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::source::{index_at, Clock, FlowInfo, FlowSource, ReadError, SAMPLE_RATE};

struct Counting;

thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: every call goes to the system allocator; the counter is a const-initialised
// thread local, which neither allocates nor re-enters. (Pattern of the MXL Audio Mixer's
// `test_alloc.rs`, MIT.)
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// Allocations of this thread so far.
pub fn allocations() -> usize {
    COUNT.with(|c| c.get())
}

/// A flow that carries a sine per channel (1 kHz x (channel + 1), amplitude 0.5 / (channel + 1)),
/// fully determined by the sample index, "written" up to the clock's now.
pub struct FakeFlow {
    clock: Arc<dyn Clock>,
    channels: usize,
    outage: AtomicBool,
    absent: AtomicBool,
    history_frames: u64,
}

impl FakeFlow {
    pub fn new(clock: Arc<dyn Clock>, channels: usize) -> Arc<Self> {
        Arc::new(Self {
            clock,
            channels,
            outage: AtomicBool::new(false),
            absent: AtomicBool::new(false),
            history_frames: 9_600, // 200 ms
        })
    }

    pub fn amplitude(&self, channel: usize) -> f32 {
        0.5 / (channel as f32 + 1.0)
    }

    pub fn sample(&self, channel: usize, index: u64) -> f32 {
        let freq = 1_000.0 * (channel as f64 + 1.0);
        // Period of 1 kHz at 48 kHz is 48 samples: the phase depends on index mod 48 only.
        let phase = (index % 48) as f64 / f64::from(SAMPLE_RATE);
        (f64::from(self.amplitude(channel)) * (2.0 * std::f64::consts::PI * freq * phase).sin())
            as f32
    }

    /// While set, the flow has never been written at all.
    pub fn set_absent(&self, on: bool) {
        self.absent.store(on, Ordering::Relaxed);
    }

    /// While set, nothing new is written (reads of the future fail).
    pub fn set_outage(&self, on: bool) {
        self.outage.store(on, Ordering::Relaxed);
    }
}

pub struct FakeSource {
    flow: Arc<FakeFlow>,
    info: FlowInfo,
    /// Index at which the outage started (frozen head).
    frozen: Option<u64>,
}

impl FakeSource {
    pub fn new(flow: Arc<FakeFlow>) -> Self {
        let info = FlowInfo {
            channels: flow.channels,
            sample_rate: SAMPLE_RATE,
            label: Some("Fake".into()),
        };
        Self {
            flow,
            info,
            frozen: None,
        }
    }
}

impl FlowSource for FakeSource {
    fn info(&self) -> &FlowInfo {
        &self.info
    }

    fn read(
        &mut self,
        start: u64,
        count: usize,
        out: &mut [f32],
        stride: usize,
    ) -> Result<(), ReadError> {
        let now = index_at(self.flow.clock.now_ns());
        if self.flow.absent.load(Ordering::Relaxed) {
            return Err(ReadError::TooEarly);
        }
        let head = if self.flow.outage.load(Ordering::Relaxed) {
            *self.frozen.get_or_insert(now)
        } else {
            self.frozen = None;
            now
        };
        let end = start + count as u64;
        if end > head {
            return Err(ReadError::TooEarly);
        }
        if start + self.flow.history_frames < head {
            return Err(ReadError::TooLate);
        }
        for c in 0..self.flow.channels {
            for k in 0..count {
                out[c * stride + k] = self.flow.sample(c, start + k as u64);
            }
        }
        Ok(())
    }
}

/// A factory over fake flows, keyed by (domain, flow).
#[derive(Default)]
pub struct FakeFactory {
    flows: std::sync::Mutex<std::collections::HashMap<(uuid::Uuid, uuid::Uuid), Arc<FakeFlow>>>,
}

impl FakeFactory {
    pub fn add(&self, domain: uuid::Uuid, flow: uuid::Uuid, f: Arc<FakeFlow>) {
        self.flows.lock().unwrap().insert((domain, flow), f);
    }
}

impl super::source::SourceFactory for FakeFactory {
    fn open(
        &self,
        domain: uuid::Uuid,
        flow: uuid::Uuid,
    ) -> Result<Box<dyn FlowSource>, super::source::OpenError> {
        self.flows
            .lock()
            .unwrap()
            .get(&(domain, flow))
            .map(|f| Box::new(FakeSource::new(f.clone())) as Box<dyn FlowSource>)
            .ok_or(super::source::OpenError::FlowNotFound(flow))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counting_allocator_sees_allocations() {
        let before = allocations();
        let v: Vec<u8> = Vec::with_capacity(1024);
        std::hint::black_box(&v);
        assert!(allocations() > before);
        let before = allocations();
        let x = [1u8; 64];
        std::hint::black_box(&x);
        assert_eq!(allocations(), before);
    }
}

/// What a [`FakeSinks`] output received: `(index, channel, value)` in write order.
#[derive(Default)]
pub struct Captured {
    pub writes: Vec<(u64, usize, Vec<f32>)>,
    pub opened: usize,
}

/// Output flows that keep what they are given.
#[derive(Default)]
pub struct FakeSinks {
    pub captured: Arc<std::sync::Mutex<std::collections::HashMap<String, Captured>>>,
    pub fail_open: AtomicBool,
}

struct FakeSink {
    slot: String,
    channels: usize,
    captured: Arc<std::sync::Mutex<std::collections::HashMap<String, Captured>>>,
}

impl super::thru::FlowSink for FakeSink {
    fn write(&mut self, end: u64, count: usize, data: &[f32], stride: usize) -> Result<(), String> {
        let mut g = self.captured.lock().unwrap();
        let c = g.entry(self.slot.clone()).or_default();
        for ch in 0..self.channels {
            c.writes.push((
                end - count as u64,
                ch,
                data[ch * stride..ch * stride + count].to_vec(),
            ));
        }
        Ok(())
    }
}

impl super::thru::SinkFactory for FakeSinks {
    fn open(
        &self,
        slot: &str,
        channels: usize,
        _label: &str,
    ) -> Result<super::thru::OpenedSink, String> {
        if self.fail_open.load(Ordering::Relaxed) {
            return Err("output domain is read-only".into());
        }
        self.captured
            .lock()
            .unwrap()
            .entry(slot.to_string())
            .or_default()
            .opened += 1;
        Ok(super::thru::OpenedSink {
            sink: Box::new(FakeSink {
                slot: slot.to_string(),
                channels,
                captured: self.captured.clone(),
            }),
            domain_id: uuid::Uuid::from_u128(1),
            flow_id: uuid::Uuid::from_u128(2),
        })
    }
}
