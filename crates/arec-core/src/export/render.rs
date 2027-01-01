//! The renderer (SPECIFICATION.md 9.3): mixes the clips of a track into the channels of one
//! output file, block by block. Memory is bounded by the block size, never by the file.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use crate::project::peaks::wav_info;
use crate::project::{clip_sources, Clip, Env, FadeShape, Project};
use crate::takes::TakeJson;

use super::plan::{is_bad, FilePlan};
use super::wavout::{layout, OutWriter};

/// Frames per block and channel (SPECIFICATION.md 9.4).
pub const BLOCK_FRAMES: usize = 16_384;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderError {
    /// A take, a file or a channel the clips need is not there (`source_missing`).
    SourceMissing(String),
    Io(String),
    /// The hooks asked to stop (cancel or shutdown).
    Stopped,
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::SourceMissing(m) | RenderError::Io(m) => write!(f, "{m}"),
            RenderError::Stopped => write!(f, "stopped"),
        }
    }
}

/// Called after every block; an `Err` stops the file.
pub trait Hooks {
    fn block_done(&mut self, frames: u64, bytes: u64) -> Result<(), RenderError>;
}

/// Everything the renderer reads: the project as it was at the start and the takes.
pub struct Snapshot {
    pub project: Project,
    pub takes: HashMap<String, TakeJson>,
    pub library_dir: PathBuf,
    /// Takes that are still being recorded: incomplete is fine for them.
    pub running: HashSet<String>,
}

pub fn fade_curve(shape: FadeShape, x: f64) -> f64 {
    match shape {
        FadeShape::Fast => 1.0 - (1.0 - x) * (1.0 - x),
        FadeShape::Slow => x * x,
        FadeShape::Smooth => x * x * (3.0 - 2.0 * x),
        FadeShape::Linear => x,
    }
}

fn lin(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Gain of a clip at the absolute frame `t` (inside the clip): clip gain and fades.
pub fn clip_gain(c: &Clip, t: i64) -> f64 {
    let pos = t - c.start;
    let half = c.dur / 2;
    let fi = c.fade_in.min(half);
    let fo = c.fade_out.min(half);
    let mut g = lin(c.gain_db);
    if fi > 0 && pos < fi {
        g *= fade_curve(c.fade_in_shape, pos as f64 / fi as f64);
    }
    if fo > 0 && pos >= c.dur - fo {
        g *= fade_curve(c.fade_out_shape, (c.dur - pos) as f64 / fo as f64);
    }
    g
}

/// Gain of a range envelope at `t` (1 outside the range).
pub fn env_gain(e: &Env, t: i64) -> f64 {
    if t < e.a || t >= e.b {
        return 1.0;
    }
    let d = e.b - e.a;
    let pos = t - e.a;
    let fi = e.fade_in.min(d / 2);
    let fo = e.fade_out.min(d / 2);
    let mut g = lin(e.gain_db);
    if fi > 0 && pos < fi {
        g *= fade_curve(e.in_shape, pos as f64 / fi as f64);
    }
    if fo > 0 && pos >= d - fo {
        g *= fade_curve(e.out_shape, (d - pos) as f64 / fo as f64);
    }
    g
}

/// The clips of a track that sound in `[a, b)`: not muted, not bad (unless asked for).
pub fn audible_clips<'a>(
    p: &'a Project,
    track: &str,
    a: i64,
    b: i64,
    include_bad: bool,
) -> Vec<&'a Clip> {
    let mut v: Vec<&Clip> = p
        .clips
        .values()
        .filter(|c| c.track_id == track && !c.muted && c.start < b && c.end() > a)
        .filter(|c| include_bad || !is_bad(p, c))
        .collect();
    v.sort_by(|x, y| (x.start, &x.id).cmp(&(y.start, &y.id)));
    v
}

/// Parts of one source channel: (start relative to the take start, frames, path).
type Parts = Vec<(i64, u64, PathBuf)>;

fn parts(snap: &Snapshot, take: &TakeJson, slot: &str, channel: u64) -> Parts {
    let mut f: Vec<_> = take
        .files
        .iter()
        .filter(|f| f.slot == slot && f.channel == channel)
        .collect();
    f.sort_by_key(|f| f.part);
    f.into_iter()
        .map(|f| {
            (
                f.start_index as i64 - take.start_index as i64,
                f.frames,
                snap.library_dir.join(&take.id).join(&f.file),
            )
        })
        .collect()
}

/// Check that everything the file needs can be read (before anything is written).
pub fn preflight(snap: &Snapshot, file: &FilePlan) -> Result<(), RenderError> {
    for c in audible_clips(
        &snap.project,
        &file.track_id,
        file.a,
        file.b,
        file.include_bad,
    ) {
        let Some(take) = snap.takes.get(&c.take_id) else {
            return Err(RenderError::SourceMissing(format!(
                "take '{}' of clip {} is not in the library",
                c.take_id, c.id
            )));
        };
        if !take.complete && !snap.running.contains(&take.id) {
            return Err(RenderError::SourceMissing(format!(
                "take '{}' is not finished",
                c.take_id
            )));
        }
        for s in clip_sources(&snap.project, c) {
            if !file.rows.contains(&(s.row as usize)) {
                continue;
            }
            let ps = parts(snap, take, &s.slot, u64::from(s.channel) + 1);
            if ps.is_empty() || ps.iter().any(|(_, _, p)| !p.is_file()) {
                return Err(RenderError::SourceMissing(format!(
                    "take '{}' has no file for {} channel {}",
                    c.take_id,
                    s.slot,
                    s.channel + 1
                )));
            }
        }
    }
    Ok(())
}

struct Reader<'a> {
    snap: &'a Snapshot,
    parts: HashMap<(String, String, u64), Parts>,
    open: HashMap<PathBuf, (File, u64, i64)>,
    bytes: Vec<u8>,
}

impl<'a> Reader<'a> {
    fn new(snap: &'a Snapshot) -> Self {
        Reader {
            snap,
            parts: HashMap::new(),
            open: HashMap::new(),
            bytes: Vec::new(),
        }
    }

    /// Fill `out` with the channel's samples from `from` (frames from the take start);
    /// what the files do not hold stays silence.
    fn read(
        &mut self,
        take_id: &str,
        slot: &str,
        channel: u64,
        from: i64,
        out: &mut [f32],
    ) -> Result<(), RenderError> {
        out.fill(0.0);
        let key = (take_id.to_string(), slot.to_string(), channel);
        if !self.parts.contains_key(&key) {
            let take = self.snap.takes.get(take_id).ok_or_else(|| {
                RenderError::SourceMissing(format!("take '{take_id}' is not in the library"))
            })?;
            self.parts
                .insert(key.clone(), parts(self.snap, take, slot, channel));
        }
        let n = out.len() as i64;
        for (start, frames, path) in &self.parts[&key] {
            let lo = from.max(*start);
            let hi = (from + n).min(start + *frames as i64);
            if lo >= hi {
                continue;
            }
            if !self.open.contains_key(path) {
                if self.open.len() >= 128 {
                    self.open.clear();
                }
                let info = wav_info(path).map_err(|e| {
                    if path.is_file() {
                        RenderError::Io(e.to_string())
                    } else {
                        RenderError::SourceMissing(e.to_string())
                    }
                })?;
                let f = File::open(path)
                    .map_err(|e| RenderError::Io(format!("{}: {e}", path.display())))?;
                self.open
                    .insert(path.clone(), (f, info.data_offset, info.frames as i64));
            }
            let (f, data_offset, have) = &self.open[path];
            // Frames the header of the file really holds (a file left by a crash or a running
            // take says less than take.json); beyond that: silence.
            let hi = hi.min(start + have);
            if lo >= hi {
                continue;
            }
            let cnt = (hi - lo) as usize;
            self.bytes.resize(cnt * 4, 0);
            f.read_exact_at(&mut self.bytes, data_offset + (lo - start) as u64 * 4)
                .map_err(|e| RenderError::Io(format!("{}: {e}", path.display())))?;
            let dst = &mut out[(lo - from) as usize..(hi - from) as usize];
            for (d, c) in dst.iter_mut().zip(self.bytes.as_chunks::<4>().0) {
                *d = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
            }
        }
        Ok(())
    }
}

/// Render one file to `path` (must not exist). Returns the number of limited samples.
/// On an error the partial file is removed.
pub fn render_file(
    snap: &Snapshot,
    file: &FilePlan,
    path: &Path,
    seed: u64,
    block_frames: usize,
    hooks: &mut dyn Hooks,
) -> Result<u64, RenderError> {
    let l = layout(&file.spec, file.rf64);
    let mut w = OutWriter::create(path, &file.spec, &l, file.dither, seed)
        .map_err(|e| RenderError::Io(format!("{}: {e}", path.display())))?;
    let r = render_into(snap, file, &mut w, block_frames, hooks);
    match r {
        Ok(()) => w
            .finish()
            .map_err(|e| RenderError::Io(format!("{}: {e}", path.display()))),
        Err(e) => {
            drop(w);
            let _ = std::fs::remove_file(path);
            Err(e)
        }
    }
}

fn render_into(
    snap: &Snapshot,
    file: &FilePlan,
    w: &mut OutWriter,
    block_frames: usize,
    hooks: &mut dyn Hooks,
) -> Result<(), RenderError> {
    let p = &snap.project;
    let n = file.rows.len();
    let clips = audible_clips(p, &file.track_id, file.a, file.b, file.include_bad);
    let envs: Vec<&Env> = p
        .envs
        .values()
        .filter(|e| e.a < file.b && e.b > file.a)
        .collect();
    let mut reader = Reader::new(snap);
    let mut buf = vec![vec![0f32; block_frames]; n];
    let mut src = vec![0f32; block_frames];
    let mut t = file.a;
    while t < file.b {
        let len = ((file.b - t) as usize).min(block_frames);
        let t1 = t + len as i64;
        for ch in buf.iter_mut() {
            ch[..len].fill(0.0);
        }
        for c in clips.iter().filter(|c| c.start < t1 && c.end() > t) {
            let (w0, w1) = (t.max(c.start), t1.min(c.end()));
            let cnt = (w1 - w0) as usize;
            let off = (w0 - t) as usize;
            let neutral = c.gain_db == 0.0
                && (c.fade_in.min(c.dur / 2) == 0 || w0 - c.start >= c.fade_in.min(c.dur / 2))
                && (c.fade_out.min(c.dur / 2) == 0 || w1 <= c.end() - c.fade_out.min(c.dur / 2));
            let gains: Option<Vec<f32>> =
                (!neutral).then(|| (w0..w1).map(|x| clip_gain(c, x) as f32).collect());
            for s in clip_sources(p, c) {
                let Some(o) = file.rows.iter().position(|&r| r == s.row as usize) else {
                    continue;
                };
                let from = c.src_offset + (w0 - c.start) - s.offset;
                reader.read(
                    &c.take_id,
                    &s.slot,
                    u64::from(s.channel) + 1,
                    from,
                    &mut src[..cnt],
                )?;
                let dst = &mut buf[o][off..off + cnt];
                match &gains {
                    None => dst.iter_mut().zip(&src[..cnt]).for_each(|(d, s)| *d += s),
                    Some(g) => dst
                        .iter_mut()
                        .zip(&src[..cnt])
                        .zip(g)
                        .for_each(|((d, s), g)| *d += s * g),
                }
            }
        }
        for e in envs.iter().filter(|e| e.a < t1 && e.b > t) {
            let (w0, w1) = (t.max(e.a), t1.min(e.b));
            let g: Vec<f32> = (w0..w1).map(|x| env_gain(e, x) as f32).collect();
            let off = (w0 - t) as usize;
            for ch in buf.iter_mut() {
                for (d, g) in ch[off..off + g.len()].iter_mut().zip(&g) {
                    *d *= g;
                }
            }
        }
        let bytes = w
            .write_block(&buf, len)
            .map_err(|e| RenderError::Io(format!("{}: {e}", w.path().display())))?;
        hooks.block_done(len as u64, bytes)?;
        t = t1;
    }
    Ok(())
}
