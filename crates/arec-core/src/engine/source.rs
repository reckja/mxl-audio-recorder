//! The boundary to the outside world: a clock and a source of flow samples.
//!
//! Everything in the engine that reads samples does so through [`FlowSource`]; the
//! real implementation (libmxl) is in `libmxl.rs`. Tests use a fake.
//!
//! The TAI clock and the index arithmetic are adapted from the MXL Audio Mixer
//! (`src/timing.rs`, MIT, see THIRD_PARTY_NOTICES.md).

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use uuid::Uuid;

/// Sample rate of all recorded audio (SPECIFICATION 2).
pub const SAMPLE_RATE: u32 = 48_000;
const NANOS: u64 = 1_000_000_000;

/// Sample index at clock time `ns` (nanoseconds).
pub fn index_at(ns: u64) -> u64 {
    (u128::from(ns) * u128::from(SAMPLE_RATE) / u128::from(NANOS)) as u64
}

/// Clock time (nanoseconds) of sample index `index`, rounded up.
pub fn time_of(index: u64) -> u64 {
    (u128::from(index) * u128::from(NANOS)).div_ceil(u128::from(SAMPLE_RATE)) as u64
}

/// A clock with absolute sleeping. The platform clock is `CLOCK_TAI` ([`TaiClock`]).
pub trait Clock: Send + Sync {
    /// Nanoseconds since the clock's epoch.
    fn now_ns(&self) -> u64;
    /// Sleep until the absolute time `ns`; may return early.
    fn sleep_until_ns(&self, ns: u64);
}

/// `CLOCK_TAI`, the clock MXL uses (sample index = TAI seconds x 48000).
#[derive(Debug, Default, Clone, Copy)]
pub struct TaiClock;

impl Clock for TaiClock {
    fn now_ns(&self) -> u64 {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: valid timespec; CLOCK_TAI exists on Linux.
        unsafe { libc::clock_gettime(libc::CLOCK_TAI, &mut ts) };
        ts.tv_sec as u64 * NANOS + ts.tv_nsec as u64
    }

    fn sleep_until_ns(&self, ns: u64) {
        let ts = libc::timespec {
            tv_sec: (ns / NANOS) as libc::time_t,
            tv_nsec: (ns % NANOS) as libc::c_long,
        };
        // SAFETY: valid timespec. Returns early on a signal, which is allowed.
        unsafe {
            libc::clock_nanosleep(
                libc::CLOCK_TAI,
                libc::TIMER_ABSTIME,
                &ts,
                std::ptr::null_mut(),
            )
        };
    }
}

/// Result of the start-up clock check (V2): the kernel's TAI offset must be the current
/// TAI-UTC offset, otherwise every MXL timestamp is off by that much.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaiCheck {
    /// Measured `CLOCK_TAI - CLOCK_REALTIME`, in whole seconds.
    pub offset_s: i64,
    pub ok: bool,
}

/// TAI-UTC since 2017.
pub const TAI_UTC_OFFSET_S: i64 = 37;

/// Compare `CLOCK_TAI` with `CLOCK_REALTIME`.
pub fn check_tai_offset() -> TaiCheck {
    let read = |clock| {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: valid timespec.
        unsafe { libc::clock_gettime(clock, &mut ts) };
        ts.tv_sec as f64 + ts.tv_nsec as f64 / 1e9
    };
    let offset_s = (read(libc::CLOCK_TAI) - read(libc::CLOCK_REALTIME)).round() as i64;
    TaiCheck {
        offset_s,
        ok: offset_s == TAI_UTC_OFFSET_S,
    }
}

/// A monotonic clock with an arbitrary epoch, for tests and non-MXL sources.
#[derive(Debug, Clone, Copy)]
pub struct MonotonicClock {
    start: Instant,
    epoch_ns: u64,
}

impl MonotonicClock {
    /// Starts at `epoch_ns` (non-zero, so sample indices are large like TAI indices).
    pub fn new(epoch_ns: u64) -> Self {
        Self {
            start: Instant::now(),
            epoch_ns,
        }
    }
}

impl Clock for MonotonicClock {
    fn now_ns(&self) -> u64 {
        self.epoch_ns + self.start.elapsed().as_nanos() as u64
    }

    fn sleep_until_ns(&self, ns: u64) {
        let now = self.now_ns();
        if ns > now {
            std::thread::sleep(Duration::from_nanos(ns - now));
        }
    }
}

/// What a connected flow looks like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowInfo {
    pub channels: usize,
    pub sample_rate: u32,
    /// The label of the flow, when it has one (used as a track name proposal).
    pub label: Option<String>,
}

/// Why a read returned no samples.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// The range is not written yet (or the writer is gone).
    TooEarly,
    /// The range has left the flow's history.
    TooLate,
    /// Anything else (no allocation on the real-time path, so no text); counted,
    /// never guessed around.
    Failed,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::TooEarly => f.write_str("samples not written yet"),
            ReadError::TooLate => f.write_str("samples no longer in the flow history"),
            ReadError::Failed => f.write_str("read failed"),
        }
    }
}

/// A flow reader. Called from the real-time reader thread: `read` MUST NOT allocate,
/// lock or log.
pub trait FlowSource: Send {
    fn info(&self) -> &FlowInfo;
    /// Copy `count` frames starting at sample index `start` into `out`, planar:
    /// channel `c` occupies `out[c * stride .. c * stride + count]`. Never blocks.
    fn read(
        &mut self,
        start: u64,
        count: usize,
        out: &mut [f32],
        stride: usize,
    ) -> Result<(), ReadError>;
}

/// Why a flow could not be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    DomainNotFound(Uuid),
    FlowNotFound(Uuid),
    /// Not audio, not 48 kHz, or no channels.
    Unsupported(String),
    Other(String),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::DomainNotFound(d) => write!(f, "MXL domain {d} not found"),
            OpenError::FlowNotFound(id) => write!(f, "flow {id} not found"),
            OpenError::Unsupported(s) => write!(f, "unsupported flow: {s}"),
            OpenError::Other(s) => f.write_str(s),
        }
    }
}

/// Opens flow readers by domain and flow id.
pub trait SourceFactory: Send + Sync {
    fn open(&self, domain_id: Uuid, flow_id: Uuid) -> Result<Box<dyn FlowSource>, OpenError>;
}

/// Shared handle type used by the engine.
pub type SharedFactory = Arc<dyn SourceFactory>;
/// Shared clock handle.
pub type SharedClock = Arc<dyn Clock>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tai_check_reports_the_measured_offset() {
        let c = check_tai_offset();
        assert_eq!(c.ok, c.offset_s == 37);
        assert!((0..=40).contains(&c.offset_s), "{c:?}");
    }

    #[test]
    fn index_and_time_round_trip() {
        for idx in [0u64, 1, 47, 48, 1_000_003, 80_000_000_000_000] {
            assert_eq!(index_at(time_of(idx)), idx);
        }
        assert_eq!(index_at(1_000_000_000), 48_000);
    }
}
