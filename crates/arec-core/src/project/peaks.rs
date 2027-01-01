//! Waveform overview data from the WAV files of a take (SPECIFICATION.md 12.7, "Wellenform"):
//! min and max per column, cached as block values (4096 frames) in memory and in
//! `STATE_DIR/peaks/<take>/<file>.pk`.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;

use crate::takes::{TakeFileJson, TakeJson};

/// Frames per cached block.
pub const BLOCK: u64 = 4096;
/// Most columns one request may ask for.
pub const MAX_COLUMNS: usize = 8192;
/// Read size in frames.
const CHUNK: usize = 65_536;
const MAGIC: &[u8; 8] = b"ARECPK01";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeakError {
    Invalid(String),
    NotFound(String),
    /// The take is running or did not finish: its files are not final.
    Incomplete,
    Io(String),
}

impl std::fmt::Display for PeakError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PeakError::Invalid(m) | PeakError::NotFound(m) | PeakError::Io(m) => write!(f, "{m}"),
            PeakError::Incomplete => write!(f, "the take is not finished"),
        }
    }
}

/// The position of the samples in a WAV file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavInfo {
    pub data_offset: u64,
    pub frames: u64,
    /// Length of the file in bytes (the cache is valid for exactly this).
    pub file_len: u64,
}

/// Find `fmt ` and `data` of a mono 32-bit float WAV file. A data size that is too large
/// (a file left by a crash) is cut at the end of the file.
pub fn wav_info(path: &Path) -> Result<WavInfo, PeakError> {
    let io = |e: std::io::Error| PeakError::Io(format!("{}: {e}", path.display()));
    let mut f = File::open(path).map_err(io)?;
    let file_len = f.metadata().map_err(io)?.len();
    let mut head = [0u8; 12];
    f.read_exact(&mut head).map_err(io)?;
    if &head[0..4] != b"RIFF" && &head[0..4] != b"RF64" || &head[8..12] != b"WAVE" {
        return Err(PeakError::Invalid(format!(
            "{} is not a WAV file",
            path.display()
        )));
    }
    let mut pos = 12u64;
    let mut float_mono = false;
    while pos + 8 <= file_len {
        f.seek(SeekFrom::Start(pos)).map_err(io)?;
        let mut h = [0u8; 8];
        f.read_exact(&mut h).map_err(io)?;
        let size = u64::from(u32::from_le_bytes([h[4], h[5], h[6], h[7]]));
        let body = pos + 8;
        match &h[0..4] {
            b"fmt " => {
                let mut b = vec![0u8; size.min(40) as usize];
                f.read_exact(&mut b).map_err(io)?;
                if b.len() >= 16 {
                    let mut tag = u16::from_le_bytes([b[0], b[1]]);
                    // WAVE_FORMAT_EXTENSIBLE: the real format is the first word of the sub-format.
                    if tag == 0xFFFE && b.len() >= 26 {
                        tag = u16::from_le_bytes([b[24], b[25]]);
                    }
                    let ch = u16::from_le_bytes([b[2], b[3]]);
                    let bits = u16::from_le_bytes([b[14], b[15]]);
                    float_mono = tag == 3 && ch == 1 && bits == 32;
                }
            }
            b"data" => {
                if !float_mono {
                    return Err(PeakError::Invalid(format!(
                        "{} is not a mono 32-bit float WAV file",
                        path.display()
                    )));
                }
                let avail = file_len.saturating_sub(body);
                return Ok(WavInfo {
                    data_offset: body,
                    frames: size.min(avail) / 4,
                    file_len,
                });
            }
            _ => {}
        }
        pos = body + size + (size % 2);
    }
    Err(PeakError::Invalid(format!(
        "{} has no audio data",
        path.display()
    )))
}

/// Read `n` frames from `first` of a WAV file into `buf` (cleared first).
fn read_frames(
    f: &mut File,
    info: &WavInfo,
    first: u64,
    n: usize,
    buf: &mut Vec<f32>,
) -> std::io::Result<()> {
    let n = n.min(info.frames.saturating_sub(first) as usize);
    let mut bytes = vec![0u8; n * 4];
    f.seek(SeekFrom::Start(info.data_offset + first * 4))?;
    f.read_exact(&mut bytes)?;
    buf.clear();
    buf.extend(
        bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c)),
    );
    Ok(())
}

/// Min and max per block of [`BLOCK`] frames.
#[derive(Debug, Clone, PartialEq)]
pub struct Blocks {
    pub frames: u64,
    pub min: Vec<f32>,
    pub max: Vec<f32>,
}

fn build_blocks(path: &Path, info: &WavInfo) -> Result<Blocks, PeakError> {
    let io = |e: std::io::Error| PeakError::Io(format!("{}: {e}", path.display()));
    let mut f = File::open(path).map_err(io)?;
    let (mut min, mut max) = (Vec::new(), Vec::new());
    let mut buf = Vec::new();
    let mut at = 0u64;
    let chunk = (BLOCK as usize) * 16;
    while at < info.frames {
        read_frames(&mut f, info, at, chunk, &mut buf).map_err(io)?;
        for b in buf.chunks(BLOCK as usize) {
            let (lo, hi) = b
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &s| {
                    (lo.min(s), hi.max(s))
                });
            min.push(lo);
            max.push(hi);
        }
        at += buf.len() as u64;
        if buf.is_empty() {
            break;
        }
    }
    Ok(Blocks {
        frames: info.frames,
        min,
        max,
    })
}

fn encode(b: &Blocks, file_len: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(32 + b.min.len() * 8);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&file_len.to_le_bytes());
    out.extend_from_slice(&b.frames.to_le_bytes());
    out.extend_from_slice(&(b.min.len() as u64).to_le_bytes());
    for v in b.min.iter().chain(b.max.iter()) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn decode(bytes: &[u8], file_len: u64) -> Option<Blocks> {
    if bytes.len() < 32 || &bytes[0..8] != MAGIC {
        return None;
    }
    let rd = |o: usize| -> Option<u64> {
        Some(u64::from_le_bytes(bytes.get(o..o + 8)?.try_into().ok()?))
    };
    if rd(8)? != file_len {
        return None;
    }
    let frames = rd(16)?;
    let n = rd(24)? as usize;
    if bytes.len() != 32 + n * 8 {
        return None;
    }
    let f =
        |i: usize| f32::from_le_bytes(bytes[32 + i * 4..36 + i * 4].try_into().expect("4 bytes"));
    Some(Blocks {
        frames,
        min: (0..n).map(f).collect(),
        max: (n..2 * n).map(f).collect(),
    })
}

/// The cache of block values.
pub struct PeakCache {
    dir: PathBuf,
    mem: Mutex<HashMap<(String, String), Arc<Blocks>>>,
}

impl PeakCache {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        PeakCache {
            dir: dir.into(),
            mem: Mutex::new(HashMap::new()),
        }
    }

    fn blocks(
        &self,
        take: &str,
        file: &TakeFileJson,
        path: &Path,
        info: &WavInfo,
    ) -> Result<Arc<Blocks>, PeakError> {
        let key = (take.to_string(), file.file.clone());
        if let Some(b) = self.mem.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            if b.frames == info.frames {
                return Ok(b.clone());
            }
        }
        let side = self.dir.join(take).join(format!("{}.pk", file.file));
        let blocks = match std::fs::read(&side)
            .ok()
            .and_then(|b| decode(&b, info.file_len))
        {
            Some(b) => b,
            None => {
                let b = build_blocks(path, info)?;
                // The cache is an extra: a failure to write it is not an error.
                let _ = crate::state::write_atomic(&side, &encode(&b, info.file_len));
                b
            }
        };
        let arc = Arc::new(blocks);
        let mut m = self.mem.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 256 {
            m.clear();
        }
        m.insert(key, arc.clone());
        Ok(arc)
    }

    /// Forget a take (it was deleted).
    pub fn forget(&self, take: &str) {
        self.mem
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|k, _| k.0 != take);
        let _ = std::fs::remove_dir_all(self.dir.join(take));
    }
}

/// The answer of `GET /takes/{id}/peaks`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Peaks {
    pub take_id: String,
    pub slot: String,
    pub channel: u64,
    pub from: i64,
    pub to: i64,
    pub columns: usize,
    pub frames_per_column: f64,
    pub min: Vec<f32>,
    pub max: Vec<f32>,
}

/// The parts of one channel in order, each with its place in the take (frames from its start).
fn parts<'a>(take: &'a TakeJson, slot: &str, channel: u64) -> Vec<(&'a TakeFileJson, i64)> {
    let mut v: Vec<&TakeFileJson> = take
        .files
        .iter()
        .filter(|f| f.slot == slot && f.channel == channel)
        .collect();
    v.sort_by_key(|f| f.part);
    v.into_iter()
        .map(|f| (f, f.start_index as i64 - take.start_index as i64))
        .collect()
}

/// Length of a channel in take time: up to the end of its last part.
pub fn channel_end(take: &TakeJson, slot: &str, channel: u64) -> Option<i64> {
    let p = parts(take, slot, channel);
    let (last, start) = p.last()?;
    Some(start + last.frames as i64)
}

/// Min and max per column for `[from, to)` (frames from the take start) of one channel.
#[allow(clippy::too_many_arguments)]
pub fn columns(
    cache: &PeakCache,
    library_dir: &Path,
    take: &TakeJson,
    slot: &str,
    channel: u64,
    from: Option<i64>,
    to: Option<i64>,
    columns: usize,
) -> Result<Peaks, PeakError> {
    if !take.complete || take.files.is_empty() {
        return Err(PeakError::Incomplete);
    }
    if columns == 0 || columns > MAX_COLUMNS {
        return Err(PeakError::Invalid(format!(
            "columns must be from 1 to {MAX_COLUMNS}"
        )));
    }
    let ps = parts(take, slot, channel);
    if ps.is_empty() {
        return Err(PeakError::NotFound(format!(
            "take {} has no channel {channel} of {slot}",
            take.id
        )));
    }
    let end = channel_end(take, slot, channel).unwrap_or(0);
    let from = from.unwrap_or(0);
    let to = to.unwrap_or(end);
    if from < 0 || to <= from {
        return Err(PeakError::Invalid("the range needs 0 <= from < to".into()));
    }
    let len = (to - from) as u64;
    let col_of =
        |t: i64| -> usize { ((((t - from) as u128) * columns as u128) / len as u128) as usize };
    let col_start =
        |c: usize| -> i64 { from + ((c as u128 * len as u128) / columns as u128) as i64 };
    let mut min = vec![f32::INFINITY; columns];
    let mut max = vec![f32::NEG_INFINITY; columns];
    let mut covered = vec![0u64; columns];
    let fpc = len as f64 / columns as f64;
    let fine = fpc < BLOCK as f64;
    for (file, part_start) in ps {
        let (ps_, pe) = (part_start, part_start + file.frames as i64);
        let (lo, hi) = (from.max(ps_), to.min(pe));
        if lo >= hi {
            continue;
        }
        let path = library_dir.join(&take.id).join(&file.file);
        let info = wav_info(&path)?;
        // The file may hold fewer frames than the manifest says (damaged); what is there counts.
        let avail = ps_ + info.frames as i64;
        let hi = hi.min(avail);
        if lo >= hi {
            continue;
        }
        if fine {
            let io = |e: std::io::Error| PeakError::Io(format!("{}: {e}", path.display()));
            let mut f = File::open(&path).map_err(io)?;
            let mut buf = Vec::new();
            let mut t = lo;
            while t < hi {
                let n = ((hi - t) as usize).min(CHUNK);
                read_frames(&mut f, &info, (t - ps_) as u64, n, &mut buf).map_err(io)?;
                if buf.is_empty() {
                    break;
                }
                for (i, &s) in buf.iter().enumerate() {
                    let c = col_of(t + i as i64).min(columns - 1);
                    min[c] = min[c].min(s);
                    max[c] = max[c].max(s);
                    covered[c] += 1;
                }
                t += buf.len() as i64;
            }
        } else {
            let blocks = cache.blocks(&take.id, file, &path, &info)?;
            let first = ((lo - ps_) as u64 / BLOCK) as usize;
            let last = ((hi - 1 - ps_) as u64 / BLOCK) as usize;
            for b in first..=last.min(blocks.min.len().saturating_sub(1)) {
                let bs = ps_ + (b as u64 * BLOCK) as i64;
                let be = (bs + BLOCK as i64).min(ps_ + blocks.frames as i64);
                let (s0, s1) = (bs.max(lo), be.min(hi));
                if s0 >= s1 {
                    continue;
                }
                let c = col_of(s0).min(columns - 1);
                min[c] = min[c].min(blocks.min[b]);
                max[c] = max[c].max(blocks.max[b]);
                covered[c] += (s1 - s0) as u64;
            }
        }
    }
    for c in 0..columns {
        let want = (col_start(c + 1) - col_start(c)) as u64;
        if covered[c] == 0 {
            min[c] = 0.0;
            max[c] = 0.0;
        } else if covered[c] < want {
            // Part of the column lies outside the file: silence there.
            min[c] = min[c].min(0.0);
            max[c] = max[c].max(0.0);
        }
    }
    Ok(Peaks {
        take_id: take.id.clone(),
        slot: slot.to_string(),
        channel,
        from,
        to,
        columns,
        frames_per_column: fpc,
        min,
        max,
    })
}

/// The highest absolute sample value of a channel in `[from, to)` (frames from the take
/// start). Frames outside the files count as silence. `None` if a file cannot be read.
pub fn peak_in_range(
    library_dir: &Path,
    take: &TakeJson,
    slot: &str,
    channel: u64,
    from: i64,
    to: i64,
) -> Option<f32> {
    let mut peak = 0f32;
    for (file, part_start) in parts(take, slot, channel) {
        let (lo, hi) = (
            from.max(part_start),
            to.min(part_start + file.frames as i64),
        );
        if lo >= hi {
            continue;
        }
        let path = library_dir.join(&take.id).join(&file.file);
        let info = wav_info(&path).ok()?;
        let mut f = File::open(&path).ok()?;
        let mut buf = Vec::new();
        let mut t = lo;
        while t < hi.min(part_start + info.frames as i64) {
            let n = ((hi - t) as usize).min(CHUNK);
            read_frames(&mut f, &info, (t - part_start) as u64, n, &mut buf).ok()?;
            if buf.is_empty() {
                break;
            }
            peak = buf.iter().fold(peak, |p, s| p.max(s.abs()));
            t += buf.len() as i64;
        }
    }
    Some(peak)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::wav::{WavMeta, WavWriter, DEFAULT_MAX_FILE_BYTES};

    /// A take with one slot and two parts of a known ramp: sample i = (i % 1000) / 1000 - 0.5
    /// in part 1 (frames 0..n1), part 2 starts right after.
    fn write_take(root: &Path, start: u64, slot_start: u64, parts: &[Vec<f32>]) -> TakeJson {
        let dir = root.join("t1");
        std::fs::create_dir_all(&dir).unwrap();
        let mut files = Vec::new();
        let mut at = slot_start;
        for (i, samples) in parts.iter().enumerate() {
            let name = if i == 0 {
                "in-1_01.wav".to_string()
            } else {
                format!("in-1_01_p{}.wav", i + 1)
            };
            let meta = WavMeta {
                start_index: at,
                channel_name: "Ch".into(),
                channel_index: 1,
                take_name: "T".into(),
                part: i as u32 + 1,
                unix_seconds: 1_798_761_600,
            };
            let mut w = WavWriter::create(&dir.join(&name), &meta, DEFAULT_MAX_FILE_BYTES).unwrap();
            w.write(samples).unwrap();
            w.finish().unwrap();
            files.push(TakeFileJson {
                slot: "in-1".into(),
                channel: 1,
                part: i as u64 + 1,
                file: name,
                start_index: at,
                frames: samples.len() as u64,
            });
            at += samples.len() as u64;
        }
        TakeJson {
            id: "t1".into(),
            name: "T".into(),
            created_unix: 1,
            complete: true,
            start_index: start,
            sample_rate: 48_000,
            file_format: "wav-float32-mono".into(),
            duration_frames: None,
            ring: false,
            good: false,
            recovered: false,
            files,
        }
    }

    fn ramp(n: usize, f: impl Fn(usize) -> f32) -> Vec<f32> {
        (0..n).map(f).collect()
    }

    #[test]
    fn a_known_file_gives_exact_min_and_max_per_column() {
        let root = tempfile::tempdir().unwrap();
        // 4000 frames: 0..1000 = 0.5, 1000..2000 = -0.25, 2000..4000 = 0.0 except one spike.
        let mut s = ramp(4000, |i| {
            if i < 1000 {
                0.5
            } else if i < 2000 {
                -0.25
            } else {
                0.0
            }
        });
        s[3000] = -0.75;
        let take = write_take(root.path(), 100, 100, &[s]);
        let cache = PeakCache::new(root.path().join("peaks"));
        let p = columns(&cache, root.path(), &take, "in-1", 1, None, None, 4).unwrap();
        assert_eq!((p.from, p.to, p.columns), (0, 4000, 4));
        assert_eq!(p.min, [0.5, -0.25, 0.0, -0.75]);
        assert_eq!(p.max, [0.5, -0.25, 0.0, 0.0]);
        // A window and more columns than frames per column of one: still exact.
        let p = columns(
            &cache,
            root.path(),
            &take,
            "in-1",
            1,
            Some(900),
            Some(1100),
            2,
        )
        .unwrap();
        assert_eq!(
            (p.min.clone(), p.max.clone()),
            (vec![0.5, -0.25], vec![0.5, -0.25])
        );
        assert_eq!(p.frames_per_column, 100.0);
    }

    #[test]
    fn parts_are_joined_and_a_late_start_counts_as_silence() {
        let root = tempfile::tempdir().unwrap();
        // The slot starts 1000 frames after the take; two parts of 1000 frames.
        let take = write_take(
            root.path(),
            100,
            1100,
            &[ramp(1000, |_| 0.5), ramp(1000, |_| -0.5)],
        );
        let cache = PeakCache::new(root.path().join("peaks"));
        let p = columns(
            &cache,
            root.path(),
            &take,
            "in-1",
            1,
            Some(0),
            Some(3000),
            3,
        )
        .unwrap();
        // Column 0 (0..1000): before the file = 0; column 1: part 1; column 2: part 2.
        assert_eq!(p.min, [0.0, 0.5, -0.5]);
        assert_eq!(p.max, [0.0, 0.5, -0.5]);
        // A column that is only partly covered includes silence.
        let p = columns(
            &cache,
            root.path(),
            &take,
            "in-1",
            1,
            Some(500),
            Some(1500),
            1,
        )
        .unwrap();
        assert_eq!((p.min[0], p.max[0]), (0.0, 0.5));
        assert_eq!(channel_end(&take, "in-1", 1), Some(3000));
    }

    #[test]
    fn long_ranges_use_the_cache_and_match_the_direct_reading() {
        let root = tempfile::tempdir().unwrap();
        let n = 100_000;
        let take = write_take(
            root.path(),
            0,
            0,
            &[ramp(n, |i| ((i % 5000) as f32 / 5000.0) - 0.5)],
        );
        let cache = PeakCache::new(root.path().join("peaks"));
        // 10 columns of 10000 frames: the cached path (>= 4096 frames per column).
        let p = columns(&cache, root.path(), &take, "in-1", 1, None, None, 10).unwrap();
        assert!(p.frames_per_column >= BLOCK as f64);
        assert_eq!(p.max.len(), 10);
        for c in 0..10 {
            // Every column holds two full ramps: exact extremes within one block.
            assert!((p.min[c] - (-0.5)).abs() < 1e-6, "{c}: {}", p.min[c]);
            assert!(p.max[c] > 0.49 && p.max[c] < 0.5, "{c}: {}", p.max[c]);
        }
        // The side file exists and a second call (new cache object) reads it.
        assert!(root.path().join("peaks/t1/in-1_01.wav.pk").exists());
        let again = columns(
            &PeakCache::new(root.path().join("peaks")),
            root.path(),
            &take,
            "in-1",
            1,
            None,
            None,
            10,
        )
        .unwrap();
        assert_eq!(again, p);
        // A changed file length invalidates the side file.
        let wav = root.path().join("t1/in-1_01.wav");
        let info = wav_info(&wav).unwrap();
        assert!(decode(
            &std::fs::read(root.path().join("peaks/t1/in-1_01.wav.pk")).unwrap(),
            info.file_len + 1
        )
        .is_none());
        cache.forget("t1");
        assert!(!root.path().join("peaks/t1").exists());
    }

    #[test]
    fn requests_are_checked() {
        let root = tempfile::tempdir().unwrap();
        let take = write_take(root.path(), 0, 0, &[ramp(100, |_| 0.1)]);
        let cache = PeakCache::new(root.path().join("peaks"));
        let run = |slot: &str, ch, from, to, cols| {
            columns(&cache, root.path(), &take, slot, ch, from, to, cols)
        };
        assert!(matches!(
            run("in-1", 1, None, None, 0),
            Err(PeakError::Invalid(_))
        ));
        assert!(matches!(
            run("in-1", 1, None, None, MAX_COLUMNS + 1),
            Err(PeakError::Invalid(_))
        ));
        assert!(matches!(
            run("in-1", 1, Some(50), Some(50), 4),
            Err(PeakError::Invalid(_))
        ));
        assert!(matches!(
            run("in-9", 1, None, None, 4),
            Err(PeakError::NotFound(_))
        ));
        assert!(matches!(
            run("in-1", 2, None, None, 4),
            Err(PeakError::NotFound(_))
        ));
        let mut running = take.clone();
        running.complete = false;
        assert_eq!(
            columns(&cache, root.path(), &running, "in-1", 1, None, None, 4),
            Err(PeakError::Incomplete)
        );
    }

    #[test]
    fn the_peak_of_a_range_is_the_highest_absolute_value() {
        let root = tempfile::tempdir().unwrap();
        let mut s = ramp(2000, |_| 0.1);
        s[1500] = -0.8;
        let take = write_take(root.path(), 10, 10, &[s]);
        assert_eq!(
            peak_in_range(root.path(), &take, "in-1", 1, 0, 2000),
            Some(0.8)
        );
        assert_eq!(
            peak_in_range(root.path(), &take, "in-1", 1, 0, 1000),
            Some(0.1)
        );
        assert_eq!(
            peak_in_range(root.path(), &take, "in-1", 1, 5000, 6000),
            Some(0.0)
        );
    }

    #[test]
    fn a_wav_from_hound_and_one_that_is_not_float_mono() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("h.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&p, spec).unwrap();
        for i in 0..50 {
            w.write_sample(i as f32).unwrap();
        }
        w.finalize().unwrap();
        assert_eq!(wav_info(&p).unwrap().frames, 50);
        let q = dir.path().join("s.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&q, spec).unwrap();
        w.write_sample(1i16).unwrap();
        w.write_sample(1i16).unwrap();
        w.finalize().unwrap();
        assert!(matches!(wav_info(&q), Err(PeakError::Invalid(_))));
        std::fs::write(dir.path().join("x.wav"), b"nope").unwrap();
        assert!(wav_info(&dir.path().join("x.wav")).is_err());
    }
}
