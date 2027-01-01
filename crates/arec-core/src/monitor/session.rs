//! The thread of one listening session (SPECIFICATION.md 8.1.2): read the rings of the
//! selected slots, mix 10 ms blocks, encode Opus, send over RTSP.
//!
//! The session thread is a consumer of the engine's rings like the writer thread: the real-time
//! reader threads of the engine are never involved, take no lock and allocate nothing for it.
//! Everything that allocates (resolving the selection, the buffers) happens here, off the
//! audio path, and only when the selection changes or about twice a second.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::downmix::Gains;
use super::mix::{self, Source, FRAME};
use super::rtsp::Publisher;
use crate::engine::{Engine, Tap};

/// Opus bit rate (SPECIFICATION.md 8.1).
pub const BITRATE: i32 = 128_000;
/// The session thread starts this far behind the head of the ring (two blocks, 20 ms).
pub const TARGET_LAG: u64 = 2 * FRAME as u64;
/// It jumps ahead when it falls further behind than this (eight blocks, 80 ms).
pub const MAX_LAG: u64 = 8 * FRAME as u64;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const RETRY_AFTER: Duration = Duration::from_secs(1);
/// The selection is looked up again at least this often (a flow that connects later).
const RESOLVE_EVERY: Duration = Duration::from_millis(500);

pub const CONNECTING: u8 = 1;
pub const PLAYING: u8 = 2;
pub const STOPPED: u8 = 3;

/// One entry of the channel selection: a block (no `channel`) or one channel of it (1-based).
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub input: String,
    #[serde(default)]
    pub channel: Option<usize>,
}

/// The downmix gains the threads use; `generation` changes with every new preset.
pub struct GainsCell {
    generation: AtomicU64,
    gains: Mutex<Arc<Gains>>,
}

impl GainsCell {
    pub fn new(g: Gains) -> Self {
        Self {
            generation: AtomicU64::new(1),
            gains: Mutex::new(Arc::new(g)),
        }
    }

    pub fn set(&self, g: Gains) {
        *self.gains.lock().unwrap_or_else(|e| e.into_inner()) = Arc::new(g);
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub fn get(&self) -> Arc<Gains> {
        self.gains.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
}

/// What a session shares with the API and its thread.
pub struct Ctl {
    pub(super) stop: AtomicBool,
    pub(super) state: AtomicU8,
    error: Mutex<String>,
    born: Instant,
    /// Milliseconds since `born` of the last sign of life.
    seen: AtomicU64,
    selection: Mutex<Vec<Selection>>,
    selection_generation: AtomicU64,
}

impl Ctl {
    pub fn new(selection: Vec<Selection>) -> Arc<Self> {
        let c = Arc::new(Self {
            stop: AtomicBool::new(false),
            state: AtomicU8::new(CONNECTING),
            error: Mutex::new(String::new()),
            born: Instant::now(),
            seen: AtomicU64::new(0),
            selection: Mutex::new(selection),
            selection_generation: AtomicU64::new(1),
        });
        c.touch();
        c
    }

    pub fn touch(&self) {
        self.seen
            .store(self.born.elapsed().as_millis() as u64, Ordering::Relaxed);
    }

    pub fn idle(&self) -> Duration {
        let now = self.born.elapsed().as_millis() as u64;
        Duration::from_millis(now.saturating_sub(self.seen.load(Ordering::Relaxed)))
    }

    pub fn running(&self) -> bool {
        self.state.load(Ordering::Relaxed) != STOPPED
    }

    pub fn error(&self) -> String {
        self.error.lock().map(|e| e.clone()).unwrap_or_default()
    }

    fn set_error(&self, e: String) {
        if let Ok(mut g) = self.error.lock() {
            *g = e;
        }
    }

    pub fn set_selection(&self, s: Vec<Selection>) {
        *self.selection.lock().unwrap_or_else(|e| e.into_inner()) = s;
        self.selection_generation.fetch_add(1, Ordering::Release);
    }

    pub fn selection(&self) -> Vec<Selection> {
        self.selection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

/// A selection entry with its connection and its buffer.
struct Resolved {
    tap: Option<Tap>,
    /// 0-based.
    channel: Option<usize>,
    /// Planar block, `channels * FRAME`.
    data: Vec<f32>,
}

fn resolve(engine: &Engine, sel: &[Selection]) -> Vec<Resolved> {
    sel.iter()
        .map(|s| {
            let tap = engine.tap(&s.input);
            let data = vec![0.0; tap.as_ref().map_or(0, |t| t.channels()) * FRAME];
            Resolved {
                tap,
                channel: s.channel.map(|c| c.saturating_sub(1)),
                data,
            }
        })
        .collect()
}

pub struct Worker {
    pub url: String,
    pub ctl: Arc<Ctl>,
    pub engine: Arc<Engine>,
    pub gains: Arc<GainsCell>,
    /// Blocks skipped because the thread fell behind (metric).
    pub dropped: Arc<AtomicU64>,
    pub grace: Duration,
}

impl Worker {
    pub fn run(self) {
        let ctl = self.ctl.clone();
        self.stream();
        ctl.state.store(STOPPED, Ordering::Relaxed);
    }

    fn stream(&self) {
        let ctl = &self.ctl;
        let mut encoder =
            match opus::Encoder::new(48_000, opus::Channels::Stereo, opus::Application::Audio) {
                Ok(e) => e,
                Err(e) => return ctl.set_error(format!("Opus: {e}")),
            };
        let _ = encoder.set_bitrate(opus::Bitrate::Bits(BITRATE));

        let mut publisher: Option<Publisher> = None;
        let mut next_connect = Instant::now();
        let mut items: Vec<Resolved> = Vec::new();
        let mut seen_selection = 0;
        let mut resolved_at = Instant::now() - RESOLVE_EVERY;
        let mut gains_generation = 0;
        let mut gains = self.gains.get();
        let mut cursor: Option<u64> = None;
        let mut frames_sent: u32 = 0;
        let mut silence_due = Instant::now();
        let mut out = Box::new([0.0f32; FRAME * 2]);
        let mut mono = Box::new([0.0f32; FRAME]);
        let mut packet = [0u8; 1500];

        loop {
            if ctl.stop.load(Ordering::Relaxed) || ctl.idle() > self.grace {
                return;
            }
            let generation = ctl.selection_generation.load(Ordering::Acquire);
            if generation != seen_selection || resolved_at.elapsed() >= RESOLVE_EVERY {
                seen_selection = generation;
                resolved_at = Instant::now();
                items = resolve(&self.engine, &ctl.selection());
            }
            if self.gains.generation() != gains_generation {
                gains_generation = self.gains.generation();
                gains = self.gains.get();
            }
            if publisher.is_none() {
                if Instant::now() < next_connect {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                match Publisher::connect(&self.url, CONNECT_TIMEOUT) {
                    Ok(p) => {
                        publisher = Some(p);
                        frames_sent = 0;
                        cursor = None;
                        silence_due = Instant::now();
                        ctl.set_error(String::new());
                        ctl.state.store(PLAYING, Ordering::Relaxed);
                    }
                    Err(e) => {
                        ctl.set_error(format!("cannot publish: {e}"));
                        ctl.state.store(CONNECTING, Ordering::Relaxed);
                        next_connect = Instant::now() + RETRY_AFTER;
                        continue;
                    }
                }
            }

            // The sources that deliver now, and how far all of them have got.
            let head = items
                .iter()
                .filter_map(|i| i.tap.as_ref())
                .filter(|t| t.alive())
                .map(Tap::head)
                .filter(|h| *h > 0)
                .min();
            match head {
                None => {
                    // Nothing to hear (no input connected yet): silence, paced by the clock.
                    cursor = None;
                    let now = Instant::now();
                    if now < silence_due {
                        std::thread::sleep((silence_due - now).min(Duration::from_millis(5)));
                        continue;
                    }
                    silence_due += Duration::from_millis(10);
                    if now.saturating_duration_since(silence_due) > Duration::from_millis(250) {
                        silence_due = now;
                    }
                    out.fill(0.0);
                }
                Some(h) => {
                    let c = match cursor {
                        None => h.saturating_sub(TARGET_LAG),
                        Some(c) if c > h => h.saturating_sub(TARGET_LAG),
                        Some(c) if h - c > MAX_LAG => {
                            let to = h.saturating_sub(TARGET_LAG);
                            self.dropped
                                .fetch_add((to - c) / FRAME as u64, Ordering::Relaxed);
                            to
                        }
                        Some(c) => c,
                    };
                    cursor = Some(c);
                    if h < c + FRAME as u64 {
                        std::thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    for it in items.iter_mut() {
                        if let Some(t) = it.tap.as_ref().filter(|t| t.alive() && t.head() > 0) {
                            t.read(c, FRAME, &mut it.data, FRAME);
                        }
                    }
                    mix_items(&items, &gains, &mut out, &mut mono);
                    cursor = Some(c + FRAME as u64);
                }
            }

            let n = match encoder.encode_float(&out[..], &mut packet) {
                Ok(n) => n,
                Err(e) => return ctl.set_error(format!("Opus: {e}")),
            };
            let timestamp = frames_sent.wrapping_mul(FRAME as u32);
            frames_sent = frames_sent.wrapping_add(1);
            if let Some(p) = publisher.as_mut() {
                if let Err(e) = p.send(&packet[..n], timestamp) {
                    ctl.set_error(format!("RTSP: {e}"));
                    ctl.state.store(CONNECTING, Ordering::Relaxed);
                    publisher = None;
                    next_connect = Instant::now() + RETRY_AFTER;
                }
            }
        }
    }
}

/// Mix the items that have data now (no allocation: the sources are an iterator over the
/// buffers).
fn mix_items(
    items: &[Resolved],
    gains: &Gains,
    out: &mut [f32; FRAME * 2],
    mono: &mut [f32; FRAME],
) {
    let sources = items.iter().filter_map(|it| {
        let t = it.tap.as_ref().filter(|t| t.alive() && t.head() > 0)?;
        Some(Source {
            data: &it.data,
            channels: t.channels(),
            stride: FRAME,
            channel: it.channel,
        })
    });
    mix::mix(sources, gains, out, mono);
}
