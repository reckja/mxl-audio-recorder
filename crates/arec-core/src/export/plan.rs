//! From an export request to the list of files (SPECIFICATION.md 9.1, 9.3): sections,
//! tracks, names, metadata and sizes, all known before anything is rendered.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::project::{Clip, Project, Track};

use super::wavout::{self, BitDepth, IxmlInfo, OutSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Dither {
    #[default]
    Tpdf,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Split {
    #[default]
    Track,
    Channel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Container {
    #[default]
    Auto,
    Rf64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MarkerMode {
    #[default]
    None,
    Cue,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RangeSpec {
    All,
    Free { a: i64, b: i64 },
    Selection { a: i64, b: i64 },
    Markers { from: String, to: String },
    Sections { markers: Option<Vec<String>> },
}

fn d24() -> u64 {
    24
}
fn yes() -> bool {
    true
}

/// The body of `POST /api/v1/exports` (SPECIFICATION.md 9.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExportRequest {
    #[serde(default)]
    pub tracks: Option<Vec<String>>,
    #[serde(default)]
    pub group_id: Option<String>,
    pub range: RangeSpec,
    #[serde(default = "d24")]
    pub bit_depth: u64,
    #[serde(default)]
    pub dither: Dither,
    #[serde(default)]
    pub split: Split,
    #[serde(default)]
    pub container: Container,
    #[serde(default)]
    pub markers: MarkerMode,
    #[serde(default)]
    pub include_bad: bool,
    #[serde(default = "yes")]
    pub apply_mute_solo: bool,
    #[serde(default = "yes")]
    pub include_running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    Invalid(String),
    NothingToExport(String),
}

/// One output file.
#[derive(Debug, Clone)]
pub struct FilePlan {
    pub name: String,
    pub track_id: String,
    pub section: String,
    /// Range on the timeline, `a` inclusive, `b` exclusive (absolute frames).
    pub a: i64,
    pub b: i64,
    /// Rows (channels) of the track in the file, in file order.
    pub rows: Vec<usize>,
    pub spec: OutSpec,
    pub rf64: bool,
    pub bytes: u64,
    pub dither: bool,
    pub include_bad: bool,
}

impl FilePlan {
    pub fn frames(&self) -> u64 {
        (self.b - self.a) as u64
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skipped {
    pub track: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub files: Vec<FilePlan>,
    pub skipped: Vec<Skipped>,
}

impl Plan {
    pub fn total_frames(&self) -> u64 {
        self.files.iter().map(FilePlan::frames).sum()
    }

    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}

/// Settings of the planner.
#[derive(Debug, Clone, Copy)]
pub struct PlanCfg {
    pub rf64_threshold: u64,
    pub unix_seconds: u64,
}

/// A file name part: allowed `A-Z a-z 0-9 ä ö ü Ä Ö Ü _ . -`, everything else becomes `_`.
pub fn safe_name(n: &str) -> String {
    let s: String = n
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "äöüÄÖÜ_.-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    // runs of replaced characters become one `_` (the prototype replaces a run)
    let mut out = String::new();
    let mut prev_us = false;
    for (orig, c) in n.chars().zip(s.chars()) {
        let replaced = c == '_' && orig != '_';
        if replaced && prev_us {
            continue;
        }
        prev_us = c == '_';
        out.push(c);
    }
    let out = out.trim_start_matches('.').to_string();
    if out.is_empty() {
        "_".into()
    } else {
        out
    }
}

/// Seconds with at most 3 decimals, no trailing zeros.
fn secs(frames: i64) -> String {
    let ms = (frames as f64 / 48.0).round() as i64;
    let (w, f) = (ms / 1000, ms % 1000);
    if f == 0 {
        format!("{w}")
    } else {
        format!("{w}.{f:03}").trim_end_matches('0').to_string()
    }
}

/// Channel names of a format (SPECIFICATION.md 2.1, 9.3).
pub fn channel_names(format: &str) -> Vec<String> {
    let names: &[&str] = match format {
        "mono" => &["M"],
        "stereo" => &["L", "R"],
        "3.0" => &["L", "R", "C"],
        "4.0" => &["L", "R", "Ls", "Rs"],
        "amb1" => &["W", "Y", "Z", "X"],
        "5.1" => &["L", "R", "C", "LFE", "Ls", "Rs"],
        "7.1" => &["L", "R", "C", "LFE", "Lss", "Rss", "Lrs", "Rrs"],
        "5.1.4" => &["L", "R", "C", "LFE", "Ls", "Rs", "H1", "H2", "H3", "H4"],
        "7.1.4" => &[
            "L", "R", "C", "LFE", "Lss", "Rss", "Lrs", "Rrs", "H1", "H2", "H3", "H4",
        ],
        other => {
            let n = crate::project::format_channels(other).unwrap_or(1);
            return (1..=n).map(|i| i.to_string()).collect();
        }
    };
    names.iter().map(|s| s.to_string()).collect()
}

/// `WAVE_FORMAT_EXTENSIBLE` channel mask (SPECIFICATION.md 9.3).
pub fn channel_mask(format: &str) -> u32 {
    match format {
        "3.0" => 0x7,
        "4.0" => 0x33,
        "5.1" => 0x3F,
        _ => 0,
    }
}

/// Tracks that sound: with solo only the soloed ones, else all without mute.
fn audible(p: &Project, t: &Track) -> Result<(), &'static str> {
    if p.tracks.iter().any(|x| x.solo) {
        if t.solo {
            Ok(())
        } else {
            Err("not_soloed")
        }
    } else if t.mute {
        Err("muted")
    } else {
        Ok(())
    }
}

/// `true` if the clip is excluded for being bad (clip status, else the take's, 5.1).
pub fn is_bad(p: &Project, c: &Clip) -> bool {
    c.bad
        .unwrap_or_else(|| p.takes.get(&c.take_id).is_some_and(|t| t.bad))
}

struct Section {
    name: String,
    a: i64,
    b: i64,
}

fn sections(
    p: &Project,
    req: &ExportRequest,
    tracks: &[&Track],
) -> Result<(Vec<Section>, bool), PlanError> {
    let invalid = |m: String| PlanError::Invalid(m);
    let mut sorted: Vec<_> = p.markers.values().collect();
    sorted.sort_by(|x, y| (x.t, &x.id).cmp(&(y.t, &y.id)));
    let marker = |id: &str| {
        p.markers
            .get(id)
            .ok_or_else(|| invalid(format!("there is no marker '{id}'")))
    };
    Ok(match &req.range {
        RangeSpec::All => {
            let ids: HashSet<&str> = tracks.iter().map(|t| t.id.as_str()).collect();
            let clips = p
                .clips
                .values()
                .filter(|c| ids.contains(c.track_id.as_str()) && !c.muted);
            let a = clips.clone().map(|c| c.start).min();
            let b = clips.map(Clip::end).max();
            match (a, b) {
                (Some(a), Some(b)) => (
                    vec![Section {
                        name: "Session".into(),
                        a,
                        b,
                    }],
                    false,
                ),
                _ => {
                    return Err(PlanError::NothingToExport(
                        "the chosen tracks have no clips".into(),
                    ))
                }
            }
        }
        RangeSpec::Free { a, b } | RangeSpec::Selection { a, b } => {
            if *a < 0 || b <= a {
                return Err(invalid("range needs 0 <= a < b".into()));
            }
            let name = if matches!(req.range, RangeSpec::Free { .. }) {
                format!("Zeit_{}-{}s", secs(*a), secs(*b))
            } else {
                "Bereich".into()
            };
            (vec![Section { name, a: *a, b: *b }], false)
        }
        RangeSpec::Markers { from, to } => {
            let (f, t) = (marker(from)?, marker(to)?);
            if t.t <= f.t {
                return Err(invalid("the second marker must be after the first".into()));
            }
            (
                vec![Section {
                    name: safe_name(&f.name),
                    a: f.t,
                    b: t.t,
                }],
                true,
            )
        }
        RangeSpec::Sections { markers } => {
            let next = |t: i64| sorted.iter().find(|m| m.t > t).map(|m| m.t);
            let starts: Vec<_> = match markers {
                Some(ids) => ids
                    .iter()
                    .map(|id| marker(id))
                    .collect::<Result<Vec<_>, _>>()?,
                None => sorted
                    .iter()
                    .copied()
                    .filter(|m| next(m.t).is_some())
                    .collect(),
            };
            let mut out = Vec::new();
            for m in starts {
                let Some(b) = next(m.t) else {
                    return Err(invalid(format!("marker '{}' has no marker after it", m.id)));
                };
                out.push(Section {
                    name: safe_name(&m.name),
                    a: m.t,
                    b,
                });
            }
            if out.is_empty() {
                return Err(PlanError::NothingToExport("there is no section".into()));
            }
            (out, true)
        }
    })
}

/// Plan the files of an export (validation included, SPECIFICATION.md 9.4).
pub fn make_plan(p: &Project, req: &ExportRequest, cfg: PlanCfg) -> Result<Plan, PlanError> {
    let depth = BitDepth::from_bits(req.bit_depth)
        .ok_or_else(|| PlanError::Invalid("bitDepth must be 16, 24 or 32".into()))?;
    if req.tracks.is_some() && req.group_id.is_some() {
        return Err(PlanError::Invalid(
            "tracks and groupId exclude each other".into(),
        ));
    }
    let chosen: Vec<&Track> = if let Some(ids) = &req.tracks {
        for id in ids {
            if p.track(id).is_none() {
                return Err(PlanError::Invalid(format!("there is no track '{id}'")));
            }
        }
        p.tracks.iter().filter(|t| ids.contains(&t.id)).collect()
    } else if let Some(g) = &req.group_id {
        if !p.groups.iter().any(|x| &x.id == g) {
            return Err(PlanError::Invalid(format!("there is no group '{g}'")));
        }
        p.tracks.iter().filter(|t| &t.group_id == g).collect()
    } else {
        p.tracks.iter().collect()
    };

    let mut skipped = Vec::new();
    let mut tracks = Vec::new();
    for t in chosen {
        match if req.apply_mute_solo {
            audible(p, t)
        } else {
            Ok(())
        } {
            Ok(()) => tracks.push(t),
            Err(reason) => skipped.push(Skipped {
                track: t.id.clone(),
                reason: reason.to_string(),
            }),
        }
    }
    if tracks.is_empty() {
        return Err(PlanError::NothingToExport("no audible track".into()));
    }
    let (secs_list, named) = sections(p, req, &tracks)?;
    let single_unnamed = secs_list.len() == 1 && !named;

    let mut used: HashSet<String> = HashSet::new();
    let mut files = Vec::new();
    for s in &secs_list {
        for t in &tracks {
            let names = channel_names(&t.format);
            let row_sets: Vec<Vec<usize>> = match req.split {
                Split::Track => vec![(0..names.len()).collect()],
                Split::Channel => (0..names.len()).map(|r| vec![r]).collect(),
            };
            for rows in row_sets {
                let mut stem = if single_unnamed {
                    safe_name(&t.name)
                } else {
                    format!("{}_{}", s.name, safe_name(&t.name))
                };
                if req.split == Split::Channel {
                    stem = format!("{stem}_{}", safe_name(&names[rows[0]]));
                }
                let mut name = format!("{stem}.wav");
                let mut n = 1;
                while !used.insert(name.to_lowercase()) {
                    n += 1;
                    name = format!("{stem}_{n}.wav");
                }
                let track_names: Vec<String> = rows
                    .iter()
                    .map(|&r| {
                        if names.len() == 1 {
                            t.name.clone()
                        } else {
                            format!("{} {}", t.name, names[r])
                        }
                    })
                    .collect();
                let mut user = vec![("AREC_TRACK_FORMAT".to_string(), t.format.clone())];
                if t.format == "amb1" {
                    user.push(("AREC_AMBISONICS_ORDER".into(), "1".into()));
                    user.push(("AREC_AMBISONICS_CHANNEL_ORDER".into(), "ACN W Y Z X".into()));
                    user.push(("AREC_AMBISONICS_NORMALIZATION".into(), "SN3D".into()));
                }
                let cues = if req.markers == MarkerMode::Cue {
                    let mut m: Vec<_> = p
                        .markers
                        .values()
                        .filter(|m| m.t >= s.a && m.t <= s.b)
                        .collect();
                    m.sort_by(|x, y| (x.t, &x.id).cmp(&(y.t, &y.id)));
                    m.into_iter()
                        .map(|m| ((m.t - s.a) as u64, m.name.clone()))
                        .collect()
                } else {
                    Vec::new()
                };
                let mut spec = OutSpec {
                    channels: rows.len() as u16,
                    depth,
                    frames: (s.b - s.a) as u64,
                    channel_mask: if rows.len() == names.len() {
                        channel_mask(&t.format)
                    } else {
                        0
                    },
                    time_reference: s.a as u64,
                    unix_seconds: cfg.unix_seconds,
                    description: format!("{} {}", s.name, t.name),
                    ixml: String::new(),
                    cues,
                };
                spec.ixml = wavout::ixml(&IxmlInfo {
                    tape: &s.name,
                    note: &format!("aRec export, track {}", t.id),
                    bits: depth.bits(),
                    track_names: &track_names,
                    user: &user,
                });
                let rf64 =
                    wavout::needs_rf64(&spec, req.container == Container::Rf64, cfg.rf64_threshold);
                let bytes = wavout::layout(&spec, rf64).total;
                files.push(FilePlan {
                    name,
                    track_id: t.id.clone(),
                    section: s.name.clone(),
                    a: s.a,
                    b: s.b,
                    rows,
                    spec,
                    rf64,
                    bytes,
                    dither: req.dither == Dither::Tpdf,
                    include_bad: req.include_bad,
                });
            }
        }
    }
    Ok(Plan { files, skipped })
}
