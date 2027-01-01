//! The running take "up to now" (SPECIFICATION.md 9.2, 9.4): its manifest has no file list
//! until the take is closed, so the files are found in the directory and their headers read.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::project::peaks::wav_info;
use crate::takes::{TakeFileJson, TakeJson};

/// `(slot, channel, part)` of a file name `<slot>_<NN>.wav` or `<slot>_<NN>_p<N>.wav`.
fn parse_name(n: &str) -> Option<(String, u64, u64)> {
    let stem = n.strip_suffix(".wav")?;
    let (rest, part) = match stem.rsplit_once("_p") {
        Some((r, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => {
            (r, p.parse().ok()?)
        }
        _ => (stem, 1),
    };
    let (slot, ch) = rest.rsplit_once('_')?;
    Some((slot.to_string(), ch.parse().ok()?, part)).filter(|(s, _, _)| !s.is_empty())
}

/// The `bext` time reference (first frame as a sample index on the platform clock).
fn time_reference(path: &Path) -> Option<u64> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut pos = 12u64;
    loop {
        f.seek(SeekFrom::Start(pos)).ok()?;
        let mut h = [0u8; 8];
        f.read_exact(&mut h).ok()?;
        let size = u64::from(u32::from_le_bytes([h[4], h[5], h[6], h[7]]));
        if &h[0..4] == b"bext" {
            let mut b = [0u8; 346];
            f.seek(SeekFrom::Start(pos + 8)).ok()?;
            f.read_exact(&mut b).ok()?;
            let lo = u32::from_le_bytes(b[338..342].try_into().ok()?);
            let hi = u32::from_le_bytes(b[342..346].try_into().ok()?);
            return Some(u64::from(lo) | u64::from(hi) << 32);
        }
        if &h[0..4] == b"data" || pos > 1 << 20 {
            return None;
        }
        pos += 8 + size + size % 2;
    }
}

/// The running take as far as its files are written (headers are updated about once a second,
/// so this is what a reader can rely on).
pub fn scan_running(library_dir: &Path, id: &str, name: &str, start_index: u64) -> TakeJson {
    let dir = library_dir.join(id);
    let mut files = Vec::new();
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let Some(file) = e.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Some((slot, channel, part)) = parse_name(&file) else {
            continue;
        };
        let path = e.path();
        let (Ok(info), Some(start)) = (wav_info(&path), time_reference(&path)) else {
            continue;
        };
        files.push(TakeFileJson {
            slot,
            channel,
            part,
            file,
            start_index: start,
            frames: info.frames,
        });
    }
    files.sort_by(|a, b| (&a.slot, a.channel, a.part).cmp(&(&b.slot, b.channel, b.part)));
    TakeJson {
        id: id.to_string(),
        name: name.to_string(),
        created_unix: 0,
        complete: false,
        start_index,
        sample_rate: 48_000,
        file_format: String::new(),
        duration_frames: None,
        ring: false,
        good: false,
        recovered: false,
        files,
    }
}

/// Absolute index of the first frame of `slot` in the scanned take.
pub fn slot_start(take: &TakeJson, slot: &str) -> Option<u64> {
    take.files
        .iter()
        .filter(|f| f.slot == slot)
        .map(|f| f.start_index)
        .min()
}

/// Frames of `slot` in the scanned take that all its channels have (from the first frame
/// of the slot on).
pub fn slot_frames(take: &TakeJson, slot: &str) -> u64 {
    let mut per: std::collections::BTreeMap<u64, (i64, u64)> = Default::default();
    for f in take.files.iter().filter(|f| f.slot == slot) {
        let e = per
            .entry(f.channel)
            .or_insert((f.start_index as i64 - take.start_index as i64, 0));
        e.1 += f.frames;
    }
    per.values().map(|(_, n)| *n).min().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_parsed() {
        assert_eq!(parse_name("in-1_02.wav"), Some(("in-1".into(), 2, 1)));
        assert_eq!(parse_name("in-1_02_p3.wav"), Some(("in-1".into(), 2, 3)));
        assert_eq!(parse_name("take.json"), None);
        assert_eq!(parse_name("x.wav"), None);
    }
}
