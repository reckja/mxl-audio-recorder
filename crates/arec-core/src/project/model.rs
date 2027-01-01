//! The data model of the project (SPECIFICATION.md 12.7): groups, tracks, clips, markers,
//! range envelopes and take properties. Field names follow the UI prototype
//! (`web/src/types.ts`, `web/src/project.ts`); times are frames (samples at 48 kHz).

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

/// `format` value of a project file.
pub const PROJECT_FORMAT: &str = "arec-project";
/// Version of the project file this build writes and reads.
pub const PROJECT_VERSION: u32 = 1;
/// Most channels over all tracks (SPECIFICATION.md 2).
pub const MAX_CHANNELS: usize = 64;
/// Clip gain limits in dB (proposal, 12.7).
pub const GAIN_MIN_DB: f64 = -48.0;
pub const GAIN_MAX_DB: f64 = 12.0;

/// Channels of a format id (SPECIFICATION.md 2.1): `mono`, `stereo`, `3.0`, `4.0`, `amb1`,
/// `5.1`, `7.1`, `5.1.4`, `7.1.4`, and `n<N>` for N from 5 to 64 except 6, 8, 10, 12.
pub fn format_channels(id: &str) -> Option<usize> {
    Some(match id {
        "mono" => 1,
        "stereo" => 2,
        "3.0" => 3,
        "4.0" | "amb1" => 4,
        "5.1" => 6,
        "7.1" => 8,
        "5.1.4" => 10,
        "7.1.4" => 12,
        other => {
            let n: usize = other.strip_prefix('n')?.parse().ok()?;
            if other != format!("n{n}") || !(5..=MAX_CHANNELS).contains(&n) {
                return None;
            }
            if matches!(n, 6 | 8 | 10 | 12) {
                return None;
            }
            n
        }
    })
}

/// A colour: `#rrggbb`.
pub fn is_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FadeShape {
    Fast,
    #[default]
    Linear,
    Slow,
    Smooth,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: String,
    pub name: String,
    pub color: String,
    #[serde(default)]
    pub collapsed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    /// The input slot key, `in-<n>`.
    pub id: String,
    pub name: String,
    /// Format id; the last known one while the input is not connected.
    pub format: String,
    #[serde(default)]
    pub nmos_id: Option<String>,
    pub group_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default)]
    pub mute: bool,
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub expanded: bool,
    #[serde(default)]
    pub folded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

impl Track {
    pub fn channels(&self) -> usize {
        format_channels(&self.format).unwrap_or(1)
    }
}

/// Properties of a take kept by the project (the audio and `take.json` belong to the library).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TakeMeta {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub note: String,
    /// Default status of the clips of the take (SPECIFICATION.md 5.1).
    #[serde(default)]
    pub bad: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// A single source channel of a clip that was moved out of its block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipSrc {
    pub track_id: String,
    pub ch: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    /// Ignored when a clip is pasted.
    #[serde(default)]
    pub id: String,
    pub track_id: String,
    pub take_id: String,
    /// Position on the timeline (absolute sample index).
    pub start: i64,
    pub dur: i64,
    /// Offset into the take (relative to the take's start index).
    #[serde(default)]
    pub src_offset: i64,
    #[serde(default)]
    pub gain_db: f64,
    /// Where the source sits in the synchronous state: `start - src_offset`.
    #[serde(default)]
    pub ref_align: i64,
    /// Time offset per channel in frames (single-channel shift).
    #[serde(default)]
    pub ch_offset: Vec<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub muted: bool,
    /// Good/bad per clip; `None` = the take's status applies (5.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bad: Option<bool>,
    #[serde(default)]
    pub fade_in: i64,
    #[serde(default)]
    pub fade_out: i64,
    #[serde(default)]
    pub fade_in_shape: FadeShape,
    #[serde(default)]
    pub fade_out_shape: FadeShape,
    /// Format the clip was recorded in, if the track has another one now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fmt: Option<String>,
    /// Channels (0-based) that were moved out of the block one by one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ch_taken: Vec<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src: Option<ClipSrc>,
    /// The virtual clip of the running take (not part of the project).
    #[serde(default, skip_serializing_if = "is_false")]
    pub live: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Clip {
    pub fn end(&self) -> i64 {
        self.start + self.dur
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    pub id: String,
    pub t: i64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take_id: Option<String>,
}

/// A gain and fade over a time range, without cutting (SPECIFICATION.md 4.1, 6.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Env {
    pub id: String,
    pub a: i64,
    pub b: i64,
    #[serde(default)]
    pub gain_db: f64,
    #[serde(default)]
    pub fade_in: i64,
    #[serde(default)]
    pub fade_out: i64,
    #[serde(default)]
    pub in_shape: FadeShape,
    #[serde(default)]
    pub out_shape: FadeShape,
}

/// The project in memory. Groups and tracks keep their order; the rest is keyed by id.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Project {
    pub next_id: u64,
    pub groups: Vec<Group>,
    pub tracks: Vec<Track>,
    pub takes: BTreeMap<String, TakeMeta>,
    pub clips: BTreeMap<String, Clip>,
    pub markers: BTreeMap<String, Marker>,
    pub envs: BTreeMap<String, Env>,
}

/// The file / JSON form of a project (`GET /project` adds `revision` and the flags).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFile {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub next_id: u64,
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub takes: Vec<TakeMeta>,
    #[serde(default)]
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    #[serde(default)]
    pub envs: Vec<Env>,
}

/// The number at the end of an id (`clip1042` -> 1042), 0 if there is none.
fn tail_number(id: &str) -> u64 {
    let digits: String = id
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits.parse().unwrap_or(0)
}

impl Project {
    pub fn to_file(&self) -> ProjectFile {
        let mut clips: Vec<Clip> = self.clips.values().cloned().collect();
        clips.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
        let mut markers: Vec<Marker> = self.markers.values().cloned().collect();
        markers.sort_by(|a, b| (a.t, &a.id).cmp(&(b.t, &b.id)));
        ProjectFile {
            format: PROJECT_FORMAT.into(),
            version: PROJECT_VERSION,
            next_id: self.next_id,
            groups: self.groups.clone(),
            tracks: self.tracks.clone(),
            takes: self.takes.values().cloned().collect(),
            clips,
            markers,
            envs: self.envs.values().cloned().collect(),
        }
    }

    /// Build a project from a file and check it (see [`Project::validate`]).
    pub fn from_file(f: ProjectFile) -> Result<Project, String> {
        if f.format != PROJECT_FORMAT {
            return Err(format!(
                "format is '{}', expected '{PROJECT_FORMAT}'",
                f.format
            ));
        }
        if f.version == 0 || f.version > PROJECT_VERSION {
            return Err(format!(
                "project version {} is not supported (this build knows {PROJECT_VERSION})",
                f.version
            ));
        }
        let mut p = Project {
            next_id: f.next_id,
            groups: f.groups,
            tracks: f.tracks,
            ..Default::default()
        };
        for t in f.takes {
            if p.takes.insert(t.id.clone(), t).is_some() {
                return Err("duplicate take id".into());
            }
        }
        for c in f.clips {
            let id = c.id.clone();
            if p.clips.insert(id.clone(), c).is_some() {
                return Err(format!("duplicate clip id {id}"));
            }
        }
        for m in f.markers {
            let id = m.id.clone();
            if p.markers.insert(id.clone(), m).is_some() {
                return Err(format!("duplicate marker id {id}"));
            }
        }
        for e in f.envs {
            let id = e.id.clone();
            if p.envs.insert(id.clone(), e).is_some() {
                return Err(format!("duplicate envelope id {id}"));
            }
        }
        let max = p
            .groups
            .iter()
            .map(|g| tail_number(&g.id))
            .chain(p.clips.keys().map(|k| tail_number(k)))
            .chain(p.markers.keys().map(|k| tail_number(k)))
            .chain(p.envs.keys().map(|k| tail_number(k)))
            .max()
            .unwrap_or(0);
        p.next_id = p.next_id.max(max);
        p.validate()?;
        Ok(p)
    }

    /// A fresh id `<prefix><n>` that no object uses.
    pub fn new_id(&mut self, prefix: &str) -> String {
        loop {
            self.next_id += 1;
            let id = format!("{prefix}{}", self.next_id);
            let used = match prefix {
                "g" => self.groups.iter().any(|g| g.id == id),
                "clip" => self.clips.contains_key(&id),
                "m" => self.markers.contains_key(&id),
                _ => self.envs.contains_key(&id),
            };
            if !used {
                return id;
            }
        }
    }

    pub fn track(&self, id: &str) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// Channels of the clip's format: its own `fmt`, else the track's format.
    pub fn clip_channels(&self, c: &Clip) -> usize {
        c.fmt
            .as_deref()
            .and_then(format_channels)
            .or_else(|| self.track(&c.track_id).map(Track::channels))
            .unwrap_or(1)
    }

    /// Structure and limits of the whole project (import and load). Checks what does not
    /// need the library; the source bounds are checked where the library is known.
    pub fn validate(&self) -> Result<(), String> {
        let mut seen = HashSet::new();
        for g in &self.groups {
            if !seen.insert(("g", g.id.as_str())) || g.id.is_empty() {
                return Err(format!("group id '{}' is empty or used twice", g.id));
            }
            if !is_color(&g.color) {
                return Err(format!("group {}: color must be #rrggbb", g.id));
            }
        }
        let mut total = 0;
        for t in &self.tracks {
            if !seen.insert(("t", t.id.as_str())) || t.id.is_empty() {
                return Err(format!("track id '{}' is empty or used twice", t.id));
            }
            let Some(n) = format_channels(&t.format) else {
                return Err(format!("track {}: unknown format '{}'", t.id, t.format));
            };
            if !self.groups.iter().any(|g| g.id == t.group_id) {
                return Err(format!(
                    "track {}: group '{}' does not exist",
                    t.id, t.group_id
                ));
            }
            if t.color.as_deref().is_some_and(|c| !is_color(c)) {
                return Err(format!("track {}: color must be #rrggbb", t.id));
            }
            total += n;
        }
        if total > MAX_CHANNELS {
            return Err(format!(
                "the tracks have {total} channels, at most {MAX_CHANNELS} are allowed"
            ));
        }
        for (k, t) in &self.takes {
            if k != &t.id || t.id.is_empty() {
                return Err(format!("take '{k}': id does not match"));
            }
            if t.color.as_deref().is_some_and(|c| !is_color(c)) {
                return Err(format!("take {k}: color must be #rrggbb"));
            }
        }
        for (k, c) in &self.clips {
            if k != &c.id || c.id.is_empty() {
                return Err(format!("clip '{k}': id does not match"));
            }
            self.validate_clip_shape(c)?;
        }
        for (k, m) in &self.markers {
            if k != &m.id || m.t < 0 {
                return Err(format!("marker '{k}': id or time is invalid"));
            }
        }
        for (k, e) in &self.envs {
            if k != &e.id || e.a < 0 || e.b <= e.a {
                return Err(format!("envelope '{k}': range is invalid"));
            }
        }
        Ok(())
    }

    /// What can be checked on one clip without the library (12.7, rules).
    pub fn validate_clip_shape(&self, c: &Clip) -> Result<(), String> {
        let id = &c.id;
        let Some(track) = self.track(&c.track_id) else {
            return Err(format!("clip {id}: track '{}' does not exist", c.track_id));
        };
        if let Some(f) = &c.fmt {
            if format_channels(f).is_none() {
                return Err(format!("clip {id}: unknown format '{f}'"));
            }
        }
        let n = self.clip_channels(c);
        if c.ch_offset.len() != n {
            return Err(format!(
                "clip {id}: chOffset needs {n} entries, it has {}",
                c.ch_offset.len()
            ));
        }
        let rows = track.channels() as u32;
        if c.ch_taken
            .iter()
            .any(|&k| k as usize >= n.max(rows as usize))
        {
            return Err(format!(
                "clip {id}: chTaken names a channel that does not exist"
            ));
        }
        if c.start < 0 || c.dur < 1 || c.src_offset < 0 {
            return Err(format!(
                "clip {id}: start, dur or srcOffset is out of range"
            ));
        }
        if !c.gain_db.is_finite() || !(GAIN_MIN_DB..=GAIN_MAX_DB).contains(&c.gain_db) {
            return Err(format!(
                "clip {id}: gainDb must be between {GAIN_MIN_DB} and {GAIN_MAX_DB}"
            ));
        }
        if c.fade_in < 0 || c.fade_out < 0 {
            return Err(format!("clip {id}: fades must not be negative"));
        }
        if c.color.as_deref().is_some_and(|x| !is_color(x)) {
            return Err(format!("clip {id}: color must be #rrggbb"));
        }
        Ok(())
    }
}
