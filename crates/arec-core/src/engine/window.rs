//! Ring recording (SPECIFICATION.md 3.1): the window of segments and which of them to delete.
//!
//! The decision is a pure function of the segments ([`select_prune`]) and works on sample
//! indexes and byte counts only, so it needs no clock. The disk side (reading the ring takes
//! of the library, deleting segment files, recovering a take after a crash) is in the second
//! half of this module and runs in the writer thread, never in the audio thread.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use super::source::SAMPLE_RATE;

/// Segments are at most this long (seconds). Prototype: `ringSegSec`.
pub const MAX_SEGMENT_SECONDS: u64 = 600;
/// Segments are at least this long (seconds), unless the limit itself is shorter.
pub const MIN_SEGMENT_SECONDS: u64 = 5;
/// Bytes per frame and channel (float32).
pub const BYTES_PER_FRAME: u64 = 4;

/// The limit of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// Frames (48 kHz) of the window.
    Frames(u64),
    /// Bytes of the files of the window.
    Bytes(u64),
}

/// What a ring take runs with; it is fixed when the take starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RingSpec {
    pub limit: Limit,
    /// Segments of takes marked good are not deleted.
    pub protect: bool,
    /// Frames per segment; `None`: the default from the limit ([`default_segment_frames`]).
    pub segment_frames: Option<u64>,
}

impl RingSpec {
    pub fn time(frames: u64, protect: bool) -> Self {
        Self {
            limit: Limit::Frames(frames),
            protect,
            segment_frames: None,
        }
    }

    pub fn size(bytes: u64, protect: bool) -> Self {
        Self {
            limit: Limit::Bytes(bytes),
            protect,
            segment_frames: None,
        }
    }

    /// The segment length in frames for a take that records `channels` channels.
    pub fn resolve_segment_frames(&self, channels: usize) -> u64 {
        if let Some(n) = self.segment_frames {
            return n.max(1);
        }
        let limit_frames = match self.limit {
            Limit::Frames(f) => f,
            Limit::Bytes(b) => b / (BYTES_PER_FRAME * channels.max(1) as u64),
        };
        default_segment_frames(limit_frames)
    }
}

/// `min(600 s, max(5 s, limit/3))`, never longer than the limit (the prototype's rule).
pub fn default_segment_frames(limit_frames: u64) -> u64 {
    let rate = u64::from(SAMPLE_RATE);
    let seg = (limit_frames / 3).clamp(MIN_SEGMENT_SECONDS * rate, MAX_SEGMENT_SECONDS * rate);
    seg.min(limit_frames).max(1)
}

/// Bytes per second of `channels` channels.
pub fn data_rate(channels: usize) -> u64 {
    u64::from(SAMPLE_RATE) * BYTES_PER_FRAME * channels as u64
}

/// The segment number of a file that begins at `file_start`.
pub fn segment_of(file_start: u64, take_start: u64, segment_frames: u64) -> u64 {
    file_start.saturating_sub(take_start) / segment_frames.max(1)
}

/// The first sample index of segment `k`.
pub fn segment_start(take_start: u64, k: u64, segment_frames: u64) -> u64 {
    take_start + k * segment_frames
}

/// A segment of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seg {
    /// Directory name of the take.
    pub take: String,
    pub k: u64,
    pub start_index: u64,
    /// Length on the timeline (the longest file of the segment).
    pub frames: u64,
    pub bytes: u64,
    /// Closed and not protected.
    pub deletable: bool,
}

/// What to delete.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Prune {
    /// `(take, k)` of the segments to delete, oldest first.
    pub delete: Vec<(String, u64)>,
    /// Even after that the window is over the limit (nothing deletable is left).
    pub exceeded: bool,
}

/// The window totals in the unit of the limit.
fn size_of(seg: &Seg, limit: Limit) -> u64 {
    match limit {
        Limit::Frames(_) => seg.frames,
        Limit::Bytes(_) => seg.bytes,
    }
}

fn limit_value(limit: Limit) -> u64 {
    match limit {
        Limit::Frames(v) | Limit::Bytes(v) => v,
    }
}

/// Which segments to delete so that the window plus `reserve` (the part of the running
/// segment that is still to come, in the unit of the limit) stays within the limit. The
/// oldest deletable segment goes first.
pub fn select_prune(segs: &[Seg], limit: Limit, reserve: u64) -> Prune {
    let mut order: Vec<&Seg> = segs.iter().collect();
    order.sort_by(|a, b| (a.start_index, &a.take, a.k).cmp(&(b.start_index, &b.take, b.k)));
    let max = limit_value(limit);
    let mut total: u64 = order.iter().map(|s| size_of(s, limit)).sum::<u64>() + reserve;
    let mut out = Prune::default();
    for s in order {
        if total <= max {
            break;
        }
        if s.deletable {
            total = total.saturating_sub(size_of(s, limit));
            out.delete.push((s.take.clone(), s.k));
        }
    }
    out.exceeded = total > max;
    out
}

// ---- status shared with the API -------------------------------------------------------

/// What the API shows of a ring take that runs (or ran last). Written by the writer thread.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RingStatus {
    /// A ring take is running.
    pub active: bool,
    pub take: Option<String>,
    pub segment_frames: u64,
    /// Segments in the window (the running one included).
    pub segments: u64,
    /// Frames and bytes of the window (the running segment as far as it is written).
    pub window_frames: u64,
    pub window_bytes: u64,
    /// Segments and ring takes deleted since the process started.
    pub pruned_segments: u64,
    pub pruned_takes: u64,
    pub limit_exceeded: bool,
}

/// [`RingStatus`] plus a counter that changes with every evaluation.
#[derive(Default)]
pub struct RingShared {
    status: Mutex<RingStatus>,
    /// Counts segment changes (new segment, pruning); the sampler compares it.
    pub changes: AtomicU64,
}

impl RingShared {
    pub fn get(&self) -> RingStatus {
        self.status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn set(&self, s: RingStatus, announce: bool) {
        *self.status.lock().unwrap_or_else(|p| p.into_inner()) = s;
        if announce {
            self.changes.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn update(&self, f: impl FnOnce(&mut RingStatus)) {
        f(&mut self.status.lock().unwrap_or_else(|p| p.into_inner()));
    }

    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }
}

// ---- the library on disk --------------------------------------------------------------

/// Serialises every read-modify-write of a `take.json` (the writer thread and the API).
static MANIFEST_LOCK: Mutex<()> = Mutex::new(());

/// Read `<dir>/take.json`, let `f` change it, write it back atomically.
pub fn update_manifest(dir: &Path, f: impl FnOnce(&mut serde_json::Value)) -> std::io::Result<()> {
    let _g = MANIFEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let path = dir.join("take.json");
    let text = std::fs::read_to_string(&path)?;
    let mut v: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    f(&mut v);
    write_manifest_value(dir, &v)
}

/// Write a manifest atomically (temporary file, rename).
pub fn write_manifest_value(dir: &Path, v: &serde_json::Value) -> std::io::Result<()> {
    let tmp = dir.join(".take.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(v).unwrap_or_default())?;
    std::fs::rename(&tmp, dir.join("take.json"))
}

/// A file of a ring take as `take.json` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub file: String,
    pub start_index: u64,
    pub frames: u64,
}

/// A complete ring take of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RingTake {
    pub id: String,
    pub dir: PathBuf,
    pub start_index: u64,
    pub segment_frames: u64,
    pub good: bool,
    pub files: Vec<FileEntry>,
}

impl RingTake {
    /// The segments of this take, oldest first. `protect`: a good take is not deletable.
    pub fn segments(&self, protect: bool) -> Vec<Seg> {
        segments_of(
            &self.id,
            self.start_index,
            self.segment_frames,
            &self.files,
            &self.dir,
            |_| true,
            protect && self.good,
        )
    }
}

/// Group `files` into segments. `closed(k)` says whether segment `k` is finished.
pub fn segments_of(
    take: &str,
    take_start: u64,
    seg_frames: u64,
    files: &[FileEntry],
    dir: &Path,
    closed: impl Fn(u64) -> bool,
    protected: bool,
) -> Vec<Seg> {
    let mut by_k: BTreeMap<u64, Seg> = BTreeMap::new();
    for f in files {
        let k = segment_of(f.start_index, take_start, seg_frames);
        let bytes = std::fs::metadata(dir.join(&f.file))
            .map(|m| m.len())
            .unwrap_or(f.frames * BYTES_PER_FRAME);
        let seg = by_k.entry(k).or_insert(Seg {
            take: take.to_string(),
            k,
            start_index: f.start_index,
            frames: 0,
            bytes: 0,
            deletable: false,
        });
        seg.start_index = seg.start_index.min(f.start_index);
        seg.frames = seg.frames.max(f.frames);
        seg.bytes += bytes;
    }
    for (k, seg) in by_k.iter_mut() {
        seg.deletable = closed(*k) && !protected;
    }
    by_k.into_values().collect()
}

/// Parse one `take.json` of a complete ring take.
pub fn parse_ring_take(dir: &Path, text: &str) -> Option<RingTake> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    if !v["ring"].as_bool().unwrap_or(false) || !v["complete"].as_bool().unwrap_or(false) {
        return None;
    }
    let files = v["files"]
        .as_array()?
        .iter()
        .filter_map(|f| {
            Some(FileEntry {
                file: f["file"].as_str()?.to_string(),
                start_index: f["start_index"].as_u64()?,
                frames: f["frames"].as_u64().unwrap_or(0),
            })
        })
        .collect();
    Some(RingTake {
        id: v["id"].as_str()?.to_string(),
        dir: dir.to_path_buf(),
        start_index: v["start_index"].as_u64().unwrap_or(0),
        segment_frames: v["segment_frames"].as_u64().filter(|n| *n > 0)?,
        good: v["good"].as_bool().unwrap_or(false),
        files,
    })
}

/// The complete ring takes of the library except `exclude`.
pub fn ring_takes(library: &Path, exclude: Option<&str>) -> Vec<RingTake> {
    let Ok(entries) = std::fs::read_dir(library) else {
        return Vec::new();
    };
    let mut takes = Vec::new();
    for e in entries.flatten() {
        let dir = e.path();
        if !dir.is_dir() || exclude.is_some_and(|x| e.file_name() == x) {
            continue;
        }
        if let Some(t) = std::fs::read_to_string(dir.join("take.json"))
            .ok()
            .and_then(|text| parse_ring_take(&dir, &text))
        {
            takes.push(t);
        }
    }
    takes.sort_by(|a, b| (a.start_index, &a.id).cmp(&(b.start_index, &b.id)));
    takes
}

/// Delete segment `k` of a ring take: its files go, the manifest is rewritten, and a take
/// without files is removed from the library. Returns `true` when the take was removed.
pub fn delete_segment(take: &RingTake, k: u64) -> std::io::Result<bool> {
    let (mine, rest): (Vec<&FileEntry>, Vec<&FileEntry>) = take
        .files
        .iter()
        .partition(|f| segment_of(f.start_index, take.start_index, take.segment_frames) == k);
    if rest.is_empty() {
        // Only a take with a manifest is a take: the directory goes as a whole.
        std::fs::remove_dir_all(&take.dir)?;
        return Ok(true);
    }
    for f in &mine {
        match std::fs::remove_file(take.dir.join(&f.file)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    let gone: Vec<&str> = mine.iter().map(|f| f.file.as_str()).collect();
    update_manifest(&take.dir, |v| {
        if let Some(a) = v["files"].as_array_mut() {
            a.retain(|f| !f["file"].as_str().is_some_and(|n| gone.contains(&n)));
        }
    })?;
    Ok(false)
}

/// What a WAV file says about itself (enough for the recovery after a crash).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavProbe {
    pub start_index: u64,
    pub frames: u64,
}

/// Read the `bext` time reference and the number of frames of a file written by
/// [`super::wav::WavWriter`]. The frame count is the smaller of the header value (valid up
/// to the last flush) and what the file holds.
pub fn probe_wav(path: &Path) -> std::io::Result<WavProbe> {
    use std::io::Read;
    let bad = |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, m.to_string());
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let mut head = vec![0u8; 4096.min(len as usize)];
    f.read_exact(&mut head)?;
    if head.len() < 12 || &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return Err(bad("not a WAV file"));
    }
    let mut pos = 12usize;
    let mut start_index = None;
    while pos + 8 <= head.len() {
        let id = &head[pos..pos + 4];
        let size = u32::from_le_bytes(head[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = pos + 8;
        if id == b"bext" && body + 346 <= head.len() {
            let lo = u32::from_le_bytes(head[body + 338..body + 342].try_into().unwrap());
            let hi = u32::from_le_bytes(head[body + 342..body + 346].try_into().unwrap());
            start_index = Some((u64::from(hi) << 32) | u64::from(lo));
        }
        if id == b"data" {
            let held = (len.saturating_sub(body as u64)) / BYTES_PER_FRAME;
            let frames = (size as u64 / BYTES_PER_FRAME).min(held);
            return Ok(WavProbe {
                start_index: start_index.ok_or_else(|| bad("no bext chunk"))?,
                frames,
            });
        }
        pos = body + size + size % 2;
    }
    Err(bad("no data chunk"))
}

/// `<slot>_<NN>[_p<N>].wav` into `(slot, channel, part)`.
pub fn parse_file_name(name: &str) -> Option<(String, u32, u32)> {
    let stem = name.strip_suffix(".wav")?;
    let (stem, part) = match stem.rsplit_once("_p") {
        Some((s, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
            (s, p.parse().ok()?)
        }
        _ => (stem, 1),
    };
    let (slot, ch) = stem.rsplit_once('_')?;
    if slot.is_empty() || ch.len() < 2 || !ch.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((slot.to_string(), ch.parse().ok()?, part))
}

/// After a crash: complete the ring takes the library holds without an end (manifest
/// `ring: true`, `complete: false`). Their files are read from the directory, listed in
/// `take.json`, and the take is marked `complete` and `recovered`. Returns the ids.
pub fn recover_ring_takes(library: &Path) -> Vec<String> {
    let mut done = Vec::new();
    let Ok(entries) = std::fs::read_dir(library) else {
        return done;
    };
    for e in entries.flatten() {
        let dir = e.path();
        let Ok(text) = std::fs::read_to_string(dir.join("take.json")) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            continue;
        };
        let id = v["id"].as_str().unwrap_or_default().to_string();
        let dir_name = e.file_name().to_string_lossy().into_owned();
        if !v["ring"].as_bool().unwrap_or(false)
            || v["complete"].as_bool().unwrap_or(false)
            || id != dir_name
        {
            continue;
        }
        let mut files = Vec::new();
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .map(|r| {
                r.flatten()
                    .map(|f| f.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        for name in names {
            let Some((slot, channel, part)) = parse_file_name(&name) else {
                continue;
            };
            match probe_wav(&dir.join(&name)) {
                Ok(p) if p.frames > 0 => files.push(serde_json::json!({
                    "slot": slot, "channel": channel, "part": part, "file": name,
                    "start_index": p.start_index, "frames": p.frames,
                })),
                // Nothing usable in it (empty or broken): not part of the take.
                _ => {
                    let _ = std::fs::remove_file(dir.join(&name));
                }
            }
        }
        files.sort_by_key(|f| {
            (
                f["slot"].as_str().unwrap_or_default().to_string(),
                f["channel"].as_u64().unwrap_or(0),
                f["part"].as_u64().unwrap_or(0),
            )
        });
        let had_files = !files.is_empty();
        if !had_files {
            // A take that never got a sample is not worth keeping.
            let _ = std::fs::remove_dir_all(&dir);
            continue;
        }
        let ok = update_manifest(&dir, |m| {
            m["files"] = serde_json::Value::Array(files);
            m["complete"] = true.into();
            m["recovered"] = true.into();
        });
        if ok.is_ok() {
            done.push(id);
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(take: &str, k: u64, frames: u64, deletable: bool) -> Seg {
        Seg {
            take: take.into(),
            k,
            start_index: k * 1000 + take.bytes().next().unwrap_or(0) as u64 * 1_000_000,
            frames,
            bytes: frames * 8,
            deletable,
        }
    }

    #[test]
    fn default_segment_follows_the_prototype_rule() {
        let r = u64::from(SAMPLE_RATE);
        // 4 h: a third is 80 min, capped at 10 min.
        assert_eq!(default_segment_frames(4 * 3600 * r), 600 * r);
        // 30 min: a third is 10 min.
        assert_eq!(default_segment_frames(1800 * r), 600 * r);
        // 9 min: a third is 3 min.
        assert_eq!(default_segment_frames(540 * r), 180 * r);
        // 1 min: a third is 20 s.
        assert_eq!(default_segment_frames(60 * r), 20 * r);
        // 12 s: a third is below the 5 s floor.
        assert_eq!(default_segment_frames(12 * r), 5 * r);
        // Never longer than the limit.
        assert_eq!(default_segment_frames(3 * r), 3 * r);
    }

    #[test]
    fn a_size_limit_gets_its_segment_from_the_armed_channels() {
        let r = u64::from(SAMPLE_RATE);
        // 100 GB at 2 channels: 100e9 / 8 frames = 3.6 h, so the cap of 10 min applies.
        let s = RingSpec::size(100_000_000_000, true);
        assert_eq!(s.resolve_segment_frames(2), 600 * r);
        // 1 GB at 64 channels: 1e9 / 256 = 3.9 M frames = 81 s, a third is 27 s.
        let s = RingSpec::size(1_000_000_000, true);
        assert_eq!(
            s.resolve_segment_frames(64),
            (1_000_000_000 / 256 / 3).clamp(5 * r, 600 * r)
        );
        let s = RingSpec {
            segment_frames: Some(480),
            ..RingSpec::time(4800, false)
        };
        assert_eq!(s.resolve_segment_frames(1), 480);
    }

    #[test]
    fn nothing_goes_while_the_window_fits() {
        let segs = [seg("a", 0, 100, true), seg("a", 1, 100, true)];
        let p = select_prune(&segs, Limit::Frames(300), 100);
        assert!(p.delete.is_empty());
        assert!(!p.exceeded);
    }

    #[test]
    fn the_oldest_whole_segment_goes_first() {
        let segs = [
            seg("a", 2, 100, true),
            seg("a", 0, 100, true),
            seg("a", 1, 100, true),
            seg("a", 3, 0, false),
        ];
        // 300 frames + 100 still to come against 300: one segment must go.
        let p = select_prune(&segs, Limit::Frames(300), 100);
        assert_eq!(p.delete, [("a".to_string(), 0)]);
        assert!(!p.exceeded);
        // Against 200: two.
        let p = select_prune(&segs, Limit::Frames(200), 100);
        assert_eq!(p.delete, [("a".to_string(), 0), ("a".to_string(), 1)]);
    }

    #[test]
    fn a_byte_limit_counts_bytes() {
        let segs = [seg("a", 0, 100, true), seg("a", 1, 100, true)];
        // 800 bytes each. 1600 + 800 reserve against 2000: the oldest goes.
        let p = select_prune(&segs, Limit::Bytes(2000), 800);
        assert_eq!(p.delete, [("a".to_string(), 0)]);
        let p = select_prune(&segs, Limit::Bytes(2400), 800);
        assert!(p.delete.is_empty());
    }

    #[test]
    fn protected_segments_stay_and_still_count() {
        let segs = [
            seg("good", 0, 100, false),
            seg("good", 1, 100, false),
            seg("plain", 0, 100, true),
            seg("plain", 1, 0, false),
        ];
        // Window 300 + 100 to come against 300: the protected take is older but stays,
        // so the younger closed segment of the other take goes.
        let p = select_prune(&segs, Limit::Frames(300), 100);
        assert_eq!(p.delete, [("plain".to_string(), 0)]);
        assert!(!p.exceeded);
    }

    #[test]
    fn with_nothing_deletable_the_limit_is_exceeded_and_reported() {
        let segs = [seg("good", 0, 100, false), seg("run", 0, 50, false)];
        let p = select_prune(&segs, Limit::Frames(100), 50);
        assert!(p.delete.is_empty());
        assert!(p.exceeded);
    }

    #[test]
    fn the_running_segment_is_never_offered_for_deletion() {
        let segs = [seg("a", 0, 100, true), seg("a", 1, 100, false)];
        let p = select_prune(&segs, Limit::Frames(50), 0);
        assert_eq!(p.delete, [("a".to_string(), 0)]);
        assert!(p.exceeded);
    }

    #[test]
    fn segment_numbers_follow_the_start_index() {
        assert_eq!(segment_of(1000, 1000, 500), 0);
        assert_eq!(segment_of(1499, 1000, 500), 0);
        assert_eq!(segment_of(1500, 1000, 500), 1);
        assert_eq!(segment_of(900, 1000, 500), 0);
        assert_eq!(segment_start(1000, 3, 500), 2500);
    }

    #[test]
    fn file_names_parse_back() {
        assert_eq!(parse_file_name("in-1_01.wav"), Some(("in-1".into(), 1, 1)));
        assert_eq!(
            parse_file_name("in-12_07_p3.wav"),
            Some(("in-12".into(), 7, 3))
        );
        assert_eq!(parse_file_name("a_b_02.wav"), Some(("a_b".into(), 2, 1)));
        assert_eq!(parse_file_name("take.json"), None);
        assert_eq!(parse_file_name("in-1.wav"), None);
    }

    #[test]
    fn ring_takes_are_read_from_manifests_and_grouped_into_segments() {
        let lib = tempfile::tempdir().unwrap();
        let mk = |id: &str, ring: bool, complete: bool, good: bool| {
            let dir = lib.path().join(id);
            std::fs::create_dir_all(&dir).unwrap();
            for n in ["in-1_01.wav", "in-1_01_p2.wav", "in-1_01_p3.wav"] {
                std::fs::write(dir.join(n), vec![0u8; 80]).unwrap();
            }
            let v = serde_json::json!({
                "id": id, "ring": ring, "complete": complete, "good": good,
                "start_index": 1000, "segment_frames": 500,
                "files": [
                    {"slot":"in-1","channel":1,"part":1,"file":"in-1_01.wav","start_index":1000,"frames":500},
                    {"slot":"in-1","channel":1,"part":2,"file":"in-1_01_p2.wav","start_index":1500,"frames":500},
                    {"slot":"in-1","channel":1,"part":3,"file":"in-1_01_p3.wav","start_index":2000,"frames":100},
                ]
            });
            write_manifest_value(&dir, &v).unwrap();
        };
        mk("ring-ok", true, true, false);
        mk("ring-good", true, true, true);
        mk("plain", false, true, false);
        mk("running", true, false, false);
        let takes = ring_takes(lib.path(), None);
        let ids: Vec<&str> = takes.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["ring-good", "ring-ok"]);
        let ok = takes.iter().find(|t| t.id == "ring-ok").unwrap();
        let segs = ok.segments(true);
        assert_eq!(segs.len(), 3);
        assert_eq!(segs[0].frames, 500);
        assert_eq!(segs[0].bytes, 80);
        assert!(segs.iter().all(|s| s.deletable));
        let good = takes.iter().find(|t| t.id == "ring-good").unwrap();
        assert!(good.segments(true).iter().all(|s| !s.deletable));
        assert!(good.segments(false).iter().all(|s| s.deletable));
        assert_eq!(ring_takes(lib.path(), Some("ring-ok")).len(), 1);
    }

    #[test]
    fn deleting_the_last_segment_removes_the_take_and_only_that() {
        let lib = tempfile::tempdir().unwrap();
        let dir = lib.path().join("t");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("in-1_01.wav"), b"x").unwrap();
        std::fs::write(dir.join("in-1_01_p2.wav"), b"x").unwrap();
        let v = serde_json::json!({
            "id": "t", "ring": true, "complete": true, "start_index": 0, "segment_frames": 100,
            "files": [
                {"slot":"in-1","channel":1,"part":1,"file":"in-1_01.wav","start_index":0,"frames":100},
                {"slot":"in-1","channel":1,"part":2,"file":"in-1_01_p2.wav","start_index":100,"frames":100},
            ]
        });
        write_manifest_value(&dir, &v).unwrap();
        let t = ring_takes(lib.path(), None).remove(0);
        assert!(!delete_segment(&t, 0).unwrap());
        assert!(!dir.join("in-1_01.wav").exists());
        assert!(dir.join("in-1_01_p2.wav").exists());
        let left = ring_takes(lib.path(), None).remove(0);
        assert_eq!(left.files.len(), 1);
        assert!(delete_segment(&left, 1).unwrap());
        assert!(!dir.exists());
        assert!(lib.path().exists());
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::super::wav::{WavMeta, WavWriter, DEFAULT_MAX_FILE_BYTES};
    use super::*;

    fn write_part(dir: &Path, name: &str, start: u64, frames: usize) {
        let meta = WavMeta {
            start_index: start,
            channel_name: "x".into(),
            channel_index: 1,
            take_name: "t".into(),
            part: 1,
            unix_seconds: 0,
        };
        let mut w = WavWriter::create(&dir.join(name), &meta, DEFAULT_MAX_FILE_BYTES).unwrap();
        w.write(&vec![0.25f32; frames]).unwrap();
        w.finish().unwrap();
    }

    #[test]
    fn a_take_left_by_a_crash_is_completed_and_its_segments_count_again() {
        let lib = tempfile::tempdir().unwrap();
        let dir = lib.path().join("crashed");
        std::fs::create_dir_all(&dir).unwrap();
        write_part(&dir, "in-1_01.wav", 5_000, 600);
        write_part(&dir, "in-1_01_p2.wav", 5_600, 600);
        write_part(&dir, "in-1_02.wav", 5_000, 600);
        write_part(&dir, "in-1_02_p2.wav", 5_600, 600);
        // An empty part (opened, nothing written) is not kept.
        write_part(&dir, "in-1_01_p3.wav", 6_200, 0);
        // The last part lost its tail: the file is shorter than its header says.
        let cut = dir.join("in-1_02_p2.wav");
        let len = std::fs::metadata(&cut).unwrap().len();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&cut)
            .unwrap()
            .set_len(len - 100 * 4)
            .unwrap();
        let v = serde_json::json!({
            "id": "crashed", "ring": true, "complete": false, "good": false,
            "start_index": 5_000, "segment_frames": 600, "files": [], "created_unix": 1,
        });
        write_manifest_value(&dir, &v).unwrap();
        // A plain take that did not finish is left alone (TODO_ in the specification).
        let plain = lib.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        write_manifest_value(
            &plain,
            &serde_json::json!({"id":"plain","complete":false,"files":[]}),
        )
        .unwrap();

        assert_eq!(recover_ring_takes(lib.path()), ["crashed"]);
        let takes = ring_takes(lib.path(), None);
        assert_eq!(takes.len(), 1);
        let t = &takes[0];
        assert_eq!(t.files.len(), 4);
        let segs = t.segments(true);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0].frames, 600);
        // The cut file counts what it holds.
        let p2 = t.files.iter().find(|f| f.file == "in-1_02_p2.wav").unwrap();
        assert_eq!(p2.frames, 500);
        assert!(!dir.join("in-1_01_p3.wav").exists());
        let m: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("take.json")).unwrap()).unwrap();
        assert_eq!(m["recovered"], true);
        assert_eq!(m["complete"], true);
        // Running it again changes nothing.
        assert!(recover_ring_takes(lib.path()).is_empty());
        let m2: serde_json::Value =
            serde_json::from_slice(&std::fs::read(plain.join("take.json")).unwrap()).unwrap();
        assert_eq!(m2["complete"], false);
    }
}
