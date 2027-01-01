//! Single-producer single-consumer sample ring addressed by absolute sample index.
//!
//! The producer (real-time reader thread) writes frames at their sample index; the
//! consumer (writer thread) copies them out. The producer never waits for the
//! consumer: when the consumer is too slow, the oldest frames are overwritten and the
//! consumer detects this (seqlock scheme) and reports exactly how many frames were
//! lost. Storage is `AtomicU32` (f32 bits) with relaxed access, so overwriting while
//! reading is not a data race; no locks, no allocation after `new`.

use std::sync::atomic::{fence, AtomicU32, AtomicU64, Ordering};

/// Result of [`Ring::read`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Read {
    /// Frames of the range that were overwritten before they could be read
    /// (they are zeroed in the output).
    pub lost: usize,
}

pub struct Ring {
    channels: usize,
    cap: usize,
    data: Box<[AtomicU32]>,
    /// One past the last frame whose data is complete.
    head: AtomicU64,
    /// One past the last frame the producer has started to write.
    reserved: AtomicU64,
}

impl Ring {
    /// `min_frames` is rounded up to a power of two.
    pub fn new(channels: usize, min_frames: usize) -> Self {
        let cap = min_frames.max(2).next_power_of_two();
        let data = (0..channels * cap).map(|_| AtomicU32::new(0)).collect();
        Self {
            channels,
            cap,
            data,
            head: AtomicU64::new(0),
            reserved: AtomicU64::new(0),
        }
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Capacity in frames.
    pub fn capacity(&self) -> usize {
        self.cap
    }

    /// One past the newest complete frame; 0 before the first write.
    pub fn head(&self) -> u64 {
        self.head.load(Ordering::Acquire)
    }

    /// Producer: store frames `[index, index + n)`; `src` is planar, channel `c` at
    /// `src[c * stride ..][..n]`. `index` must continue where the last call ended, or
    /// be the first call. `n` must not exceed the capacity. Real-time safe.
    pub fn write(&self, index: u64, n: usize, src: &[f32], stride: usize) {
        debug_assert!(n <= self.cap);
        self.reserved.store(index + n as u64, Ordering::Relaxed);
        fence(Ordering::Release);
        let mask = self.cap - 1;
        for c in 0..self.channels {
            let base = c * self.cap;
            let s = &src[c * stride..c * stride + n];
            for (k, v) in s.iter().enumerate() {
                let pos = (index as usize + k) & mask;
                self.data[base + pos].store(v.to_bits(), Ordering::Relaxed);
            }
        }
        self.head.store(index + n as u64, Ordering::Release);
    }

    /// Consumer: copy frames `[from, from + n)` into `dst` (planar, channel `c` at
    /// `dst[c * stride ..][..n]`). The range must be complete (`from + n <= head`) and
    /// `n <= capacity`. Frames overwritten by the producer meanwhile are zeroed and
    /// counted in `lost` (always a prefix of the range).
    pub fn read(&self, from: u64, n: usize, dst: &mut [f32], stride: usize) -> Read {
        let mask = self.cap - 1;
        for c in 0..self.channels {
            let base = c * self.cap;
            let d = &mut dst[c * stride..c * stride + n];
            for (k, v) in d.iter_mut().enumerate() {
                let pos = (from as usize + k) & mask;
                *v = f32::from_bits(self.data[base + pos].load(Ordering::Relaxed));
            }
        }
        fence(Ordering::Acquire);
        let reserved = self.reserved.load(Ordering::Relaxed);
        // Frames below `reserved - cap` may have been overwritten.
        let valid_from = reserved.saturating_sub(self.cap as u64);
        let lost = valid_from.saturating_sub(from).min(n as u64) as usize;
        if lost > 0 {
            for c in 0..self.channels {
                dst[c * stride..c * stride + lost].fill(0.0);
            }
        }
        Read { lost }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(channels: usize, start: u64, n: usize) -> Vec<f32> {
        let mut v = vec![0.0; channels * n];
        for c in 0..channels {
            for k in 0..n {
                v[c * n + k] = (start + k as u64) as f32 + c as f32 * 0.5;
            }
        }
        v
    }

    #[test]
    fn write_then_read_returns_the_same_frames() {
        let ring = Ring::new(2, 64);
        assert_eq!(ring.capacity(), 64);
        ring.write(1000, 16, &block(2, 1000, 16), 16);
        assert_eq!(ring.head(), 1016);
        let mut out = vec![0.0; 2 * 16];
        let r = ring.read(1000, 16, &mut out, 16);
        assert_eq!(r.lost, 0);
        assert_eq!(out, block(2, 1000, 16));
    }

    #[test]
    fn capacity_is_a_power_of_two() {
        assert_eq!(Ring::new(1, 100).capacity(), 128);
        assert_eq!(Ring::new(1, 1).capacity(), 2);
    }

    #[test]
    fn wrapping_works_and_overrun_is_counted() {
        let ring = Ring::new(1, 64);
        let mut next = 5000u64;
        for _ in 0..10 {
            ring.write(next, 16, &block(1, next, 16), 16);
            next += 16;
        }
        // 160 frames written, 64 kept: frames 5000..5096 are gone.
        let mut out = vec![1.0; 32];
        let r = ring.read(5080, 32, &mut out, 32);
        assert_eq!(r.lost, 16);
        assert!(out[..16].iter().all(|v| *v == 0.0));
        assert_eq!(out[16..], block(1, 5096, 16)[..]);
        // A range still inside is intact.
        let r = ring.read(5100, 16, &mut out, 32);
        assert_eq!(r.lost, 0);
        assert_eq!(out[..16], block(1, 5100, 16)[..]);
    }

    #[test]
    fn concurrent_consumer_sees_only_correct_or_counted_frames() {
        use std::sync::Arc;
        let ring = Arc::new(Ring::new(2, 256));
        let producer = {
            let ring = ring.clone();
            std::thread::spawn(move || {
                let mut next = 0u64;
                while next < 400_000 {
                    ring.write(next, 32, &block(2, next, 32), 32);
                    next += 32;
                }
            })
        };
        let mut tail = 0u64;
        let mut lost_total = 0usize;
        let mut out = vec![0.0f32; 2 * 64];
        while tail < 390_000 {
            let head = ring.head();
            if head < tail + 64 {
                std::thread::yield_now();
                continue;
            }
            let r = ring.read(tail, 64, &mut out, 64);
            lost_total += r.lost;
            for c in 0..2 {
                for k in r.lost..64 {
                    let want = (tail + k as u64) as f32 + c as f32 * 0.5;
                    assert_eq!(out[c * 64 + k], want, "frame {}", tail + k as u64);
                }
            }
            tail += 64;
        }
        producer.join().unwrap();
        // Whatever was lost was reported, nothing wrong was passed on silently.
        let _ = lost_total;
    }
}
