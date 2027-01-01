//! Where the audio of a clip comes from: the files of a take, and what the project asks
//! of the library (SPECIFICATION.md 12.7).

use std::path::PathBuf;

use crate::takes::{self, TakeJson};

use super::model::{Clip, Project};

/// The part of the library the project needs.
pub trait Library {
    /// A take of the library. `None` if there is none.
    fn take(&self, id: &str) -> Option<TakeJson>;

    /// Highest absolute sample value of source channel `channel` (0-based) of `slot` in
    /// `[from, to)` (frames relative to the take's start). `None` if it cannot be read.
    fn peak(
        &self,
        _take_id: &str,
        _slot: &str,
        _channel: u32,
        _from: i64,
        _to: i64,
    ) -> Option<f32> {
        None
    }
}

/// The library on disk: `LIBRARY_DIR/<take-id>/`.
pub struct DirLibrary {
    pub dir: PathBuf,
}

impl Library for DirLibrary {
    fn take(&self, id: &str) -> Option<TakeJson> {
        takes::read(&self.dir, id)
    }

    fn peak(&self, take_id: &str, slot: &str, channel: u32, from: i64, to: i64) -> Option<f32> {
        let take = takes::read(&self.dir, take_id)?;
        super::peaks::peak_in_range(&self.dir, &take, slot, u64::from(channel) + 1, from, to)
    }
}

/// Where the data of one channel sits in the take's own time (frames from the take start).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Extent {
    pub start: i64,
    pub frames: i64,
}

impl Extent {
    pub fn end(&self) -> i64 {
        self.start + self.frames
    }
}

/// Extent of `channel` (1-based, as in the file name) of `slot`: the parts add up, the
/// first part sets the start. `None` if the take has no such file.
pub fn channel_extent(take: &TakeJson, slot: &str, channel: u64) -> Option<Extent> {
    let mut parts: Vec<_> = take
        .files
        .iter()
        .filter(|f| f.slot == slot && f.channel == channel)
        .collect();
    if parts.is_empty() {
        return None;
    }
    parts.sort_by_key(|f| f.part);
    let first = parts[0].start_index as i64 - take.start_index as i64;
    let frames: u64 = parts.iter().map(|f| f.frames).sum();
    Some(Extent {
        start: first,
        frames: frames as i64,
    })
}

/// The slots of a take with their channel count and the extent over all their channels.
pub fn slots(take: &TakeJson) -> Vec<(String, u32, Extent)> {
    let mut keys: Vec<&str> = take.files.iter().map(|f| f.slot.as_str()).collect();
    keys.sort_unstable();
    keys.dedup();
    keys.into_iter()
        .filter_map(|slot| {
            let channels = take
                .files
                .iter()
                .filter(|f| f.slot == slot)
                .map(|f| f.channel)
                .max()?;
            let mut lo = i64::MAX;
            let mut hi = i64::MIN;
            for ch in 1..=channels {
                if let Some(e) = channel_extent(take, slot, ch) {
                    lo = lo.min(e.start);
                    hi = hi.max(e.end());
                }
            }
            (lo <= hi).then_some((
                slot.to_string(),
                channels as u32,
                Extent {
                    start: lo,
                    frames: hi - lo,
                },
            ))
        })
        .collect()
}

/// One source channel of a clip (SPECIFICATION.md 12.7, `sources[]`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ChannelSource {
    /// Input slot of the recording.
    pub slot: String,
    /// Channel in the slot, 0-based (file `<slot>_<NN>.wav`, NN = channel + 1).
    pub channel: u32,
    /// Row on the clip's track the channel plays on, 0-based.
    pub row: u32,
    /// Time offset of this channel in frames (`chOffset`).
    pub offset: i64,
}

/// The source channels of a clip, in row order.
pub fn clip_sources(p: &Project, c: &Clip) -> Vec<ChannelSource> {
    let rows = p.track(&c.track_id).map(|t| t.channels()).unwrap_or(1) as u32;
    let offset = |row: u32| c.ch_offset.get(row as usize).copied().unwrap_or(0);
    if let Some(src) = &c.src {
        // A single channel; on a block track it sits in the one row not taken.
        let row = (0..rows).find(|r| !c.ch_taken.contains(r)).unwrap_or(0);
        return vec![ChannelSource {
            slot: src.track_id.clone(),
            channel: src.ch,
            row,
            offset: offset(row),
        }];
    }
    let n = p.clip_channels(c) as u32;
    (0..n)
        .filter(|ch| !c.ch_taken.contains(ch))
        .map(|ch| ChannelSource {
            slot: c.track_id.clone(),
            channel: ch,
            row: ch,
            offset: offset(ch),
        })
        .collect()
}

/// A [`Library`] that reads each take once per command.
pub struct Cached<'a> {
    inner: &'a dyn Library,
    takes: std::cell::RefCell<std::collections::HashMap<String, Option<TakeJson>>>,
}

impl<'a> Cached<'a> {
    pub fn new(inner: &'a dyn Library) -> Self {
        Cached {
            inner,
            takes: Default::default(),
        }
    }
}

impl Library for Cached<'_> {
    fn take(&self, id: &str) -> Option<TakeJson> {
        self.takes
            .borrow_mut()
            .entry(id.to_string())
            .or_insert_with(|| self.inner.take(id))
            .clone()
    }

    fn peak(&self, take_id: &str, slot: &str, channel: u32, from: i64, to: i64) -> Option<f32> {
        self.inner.peak(take_id, slot, channel, from, to)
    }
}
