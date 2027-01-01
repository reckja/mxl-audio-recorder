//! The commands that change a project (SPECIFICATION.md 12.7). Each command works on a
//! copy of the project; the store turns the difference into an undo step after
//! [`check_clips`] accepted it.

use std::collections::{BTreeSet, HashSet};

use serde::{Deserialize, Deserializer};

use super::model::*;
use super::source::{channel_extent, clip_sources, slots, Library};

/// Split pieces and overlaps shorter than this are ignored (10 ms).
pub const EPS_FRAMES: i64 = 480;
/// Shortest clip a trim leaves (50 ms).
pub const MIN_CLIP_FRAMES: i64 = 2400;
/// Colours offered to new groups.
pub const SWATCHES: [&str; 8] = [
    "#3fb6a8", "#c0569b", "#8a7bd8", "#5aa469", "#4f8fd6", "#d1a23a", "#d9694f", "#8b98a8",
];
const MAX_NAME_CHARS: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectError {
    Invalid(String),
    NotFound(String),
    Conflict { code: &'static str, message: String },
}

impl ProjectError {
    pub fn invalid(m: impl Into<String>) -> Self {
        ProjectError::Invalid(m.into())
    }
    pub fn not_found(m: impl Into<String>) -> Self {
        ProjectError::NotFound(m.into())
    }
    pub fn conflict(code: &'static str, m: impl Into<String>) -> Self {
        ProjectError::Conflict {
            code,
            message: m.into(),
        }
    }
}

impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProjectError::Invalid(m) | ProjectError::NotFound(m) => write!(f, "{m}"),
            ProjectError::Conflict { code, message } => write!(f, "{code}: {message}"),
        }
    }
}

type R<T> = Result<T, ProjectError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Group,
    #[default]
    Block,
    Channel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Edge {
    Start,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RangeOp {
    Mute,
    Delete,
    Cut,
    Copy,
    Duplicate,
    Normalize,
}

/// Present (also as `null`) or absent: `Some(None)` is `null`.
pub fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// Changes of clips (`POST /project/clips/patch`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClipPatch {
    pub gain_db: Option<f64>,
    pub muted: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    pub bad: Option<Option<bool>>,
    #[serde(default, deserialize_with = "present")]
    pub color: Option<Option<String>>,
    pub fade_in: Option<i64>,
    pub fade_out: Option<i64>,
    pub fade_in_shape: Option<FadeShape>,
    pub fade_out_shape: Option<FadeShape>,
    pub ch_offset: Option<Vec<i64>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    CreateGroup {
        name: Option<String>,
        color: Option<String>,
    },
    UpdateGroup {
        id: String,
        name: Option<String>,
        color: Option<String>,
        index: Option<usize>,
    },
    CollapseGroup {
        id: String,
        collapsed: bool,
    },
    DeleteGroup {
        id: String,
    },
    UpdateTrack {
        id: String,
        group_id: Option<String>,
        index: Option<usize>,
        color: Option<Option<String>>,
        height: Option<Option<u32>>,
    },
    TrackFlags {
        id: String,
        mute: Option<bool>,
        solo: Option<bool>,
        expanded: Option<bool>,
        folded: Option<bool>,
    },
    Split {
        ids: Vec<String>,
        at: i64,
        level: Level,
    },
    Delete {
        ids: Vec<String>,
        level: Level,
    },
    Duplicate {
        ids: Vec<String>,
        level: Level,
    },
    Move {
        ids: Vec<String>,
        delta: i64,
        copy: bool,
        level: Level,
    },
    Drop {
        id: String,
        start: i64,
        track_id: String,
        ch: Option<u32>,
        to_row: Option<u32>,
        copy: bool,
    },
    Trim {
        id: String,
        edge: Edge,
        to: i64,
        level: Level,
    },
    Patch {
        ids: Vec<String>,
        level: Level,
        patch: ClipPatch,
    },
    Sync {
        id: String,
    },
    Paste {
        clips: Vec<Clip>,
        at: i64,
    },
    Range {
        op: RangeOp,
        a: i64,
        b: i64,
        track_ids: Option<Vec<String>>,
    },
    EnvSet {
        a: i64,
        b: i64,
        gain_db: Option<f64>,
        fade_in: Option<i64>,
        fade_out: Option<i64>,
        in_shape: Option<FadeShape>,
        out_shape: Option<FadeShape>,
    },
    EnvDelete {
        id: String,
    },
    AddMarker {
        t: i64,
        name: Option<String>,
        take_id: Option<String>,
    },
    UpdateMarker {
        id: String,
        t: Option<i64>,
        name: Option<String>,
    },
    DeleteMarker {
        id: String,
    },
    TakeMeta {
        id: String,
        name: Option<Option<String>>,
        note: Option<String>,
        bad: Option<bool>,
        color: Option<Option<String>>,
    },
    TakeInsert {
        id: String,
        at: i64,
        track_ids: Option<Vec<String>>,
    },
    TakeRemove {
        id: String,
    },
}

impl Op {
    /// Undo steps (everything except the flags that do not count as editing).
    pub fn undoable(&self) -> bool {
        !matches!(self, Op::TrackFlags { .. } | Op::CollapseGroup { .. })
    }

    /// Refused in show mode (10, 12.7). Marker add and rename, mute, solo and folding stay.
    pub fn locked_in_show(&self) -> bool {
        !matches!(
            self,
            Op::AddMarker { .. }
                | Op::TrackFlags { .. }
                | Op::CollapseGroup { .. }
                | Op::UpdateMarker { t: None, .. }
        )
    }
}

/// What a command reports besides the change itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OpOut {
    pub created: Vec<String>,
    /// Pieces taken out by `cut` and `copy` (range), as clips.
    pub removed: Vec<Clip>,
    pub clamped: bool,
}

pub fn validate_name(name: &str) -> R<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(ProjectError::invalid("the name must not be empty"));
    }
    if n.chars().count() > MAX_NAME_CHARS {
        return Err(ProjectError::invalid(format!(
            "the name is longer than {MAX_NAME_CHARS} characters"
        )));
    }
    if n.chars().any(char::is_control) {
        return Err(ProjectError::invalid(
            "the name must not contain control characters",
        ));
    }
    Ok(n.to_string())
}

fn check_color(c: &str) -> R<()> {
    if is_color(c) {
        Ok(())
    } else {
        Err(ProjectError::invalid("a color must look like #rrggbb"))
    }
}

fn track_color(p: &Project, track_id: &str) -> Option<String> {
    let t = p.track(track_id)?;
    t.color.clone().or_else(|| {
        p.groups
            .iter()
            .find(|g| g.id == t.group_id)
            .map(|g| g.color.clone())
    })
}

fn clamp_fades(c: &mut Clip) {
    let half = c.dur / 2;
    c.fade_in = c.fade_in.clamp(0, half);
    c.fade_out = c.fade_out.clamp(0, half);
}

fn get<'a>(p: &'a Project, id: &str) -> R<&'a Clip> {
    if id.starts_with("live-") {
        return Err(ProjectError::conflict(
            "clip_recording",
            "the clip is being recorded; it can be edited after the stop",
        ));
    }
    p.clips
        .get(id)
        .ok_or_else(|| ProjectError::not_found(format!("there is no clip {id}")))
}

/// The clips a command works on: the named ones; at level `group` also the clips of the
/// same take and group that overlap them in time (6.1).
fn expand(p: &Project, ids: &[String], level: Level) -> R<Vec<String>> {
    if ids.is_empty() {
        return Err(ProjectError::invalid("clipIds must not be empty"));
    }
    let mut out: BTreeSet<String> = BTreeSet::new();
    for id in ids {
        let c = get(p, id)?;
        out.insert(id.clone());
        if level == Level::Group {
            let group = p.track(&c.track_id).map(|t| t.group_id.as_str());
            for o in p.clips.values() {
                if o.take_id == c.take_id
                    && p.track(&o.track_id).map(|t| t.group_id.as_str()) == group
                    && o.start < c.end()
                    && o.end() > c.start
                {
                    out.insert(o.id.clone());
                }
            }
        }
    }
    Ok(out.into_iter().collect())
}

/// Bit set of the rows of a track a clip occupies.
pub fn row_mask(p: &Project, c: &Clip) -> u64 {
    let rows = p.track(&c.track_id).map(|t| t.channels()).unwrap_or(1);
    let all = if rows >= 64 {
        u64::MAX
    } else {
        (1u64 << rows) - 1
    };
    let taken = c
        .ch_taken
        .iter()
        .filter(|&&k| (k as usize) < 64)
        .fold(0u64, |m, &k| m | (1u64 << k));
    all & !taken
}

/// Rules of dropping a clip on another track or row (6.2). `None` = allowed.
pub fn drop_rule(
    p: &Project,
    c: &Clip,
    ch: Option<u32>,
    to: &str,
    to_row: Option<u32>,
) -> Option<String> {
    let from = p.track(&c.track_id)?;
    let Some(to) = p.track(to) else {
        return Some("cannot drop: the target track does not exist".into());
    };
    let ffmt = c.fmt.clone().unwrap_or_else(|| from.format.clone());
    let mono = ch.is_some() || ffmt == "mono" || c.src.is_some();
    if c.fmt.as_deref().is_some_and(|f| f != from.format) && to.id != from.id {
        return Some(format!(
            "cannot drop: the clip was recorded as {ffmt}, the track is {} now",
            from.format
        ));
    }
    if to.id == from.id {
        if let (Some(r), Some(k)) = (to_row, ch) {
            if r != k {
                return Some("cannot drop: a channel belongs to its own row".into());
            }
        }
        return None;
    }
    if let Some(r) = to_row {
        if !mono {
            return Some("cannot drop: block clips belong on a block track, not in one row".into());
        }
        if r as usize >= to.channels() {
            return Some("cannot drop: the target row does not exist".into());
        }
        return None;
    }
    if mono && to.format != "mono" {
        return Some(
            "cannot drop: mono clips and single channels go on mono tracks or into a row".into(),
        );
    }
    if !mono && to.format != from.format {
        return Some(format!(
            "cannot drop: block clips only go on blocks of the same format ({})",
            from.format
        ));
    }
    None
}

fn new_clip_from(p: &mut Project, c: &Clip) -> Clip {
    let mut n = c.clone();
    n.id = p.new_id("clip");
    n
}

/// Cut `[a, b)` out of the clips that match `filter`: the clips are divided, the pieces inside
/// come back as ids (they stay in the project). Pieces shorter than [`EPS_FRAMES`] at the edges
/// are not made.
pub(crate) fn split_out(
    p: &mut Project,
    a: i64,
    b: i64,
    filter: &dyn Fn(&Clip) -> bool,
) -> Vec<String> {
    let ids: Vec<String> = p
        .clips
        .values()
        .filter(|c| filter(c) && c.end() > a + EPS_FRAMES && c.start < b - EPS_FRAMES)
        .map(|c| c.id.clone())
        .collect();
    let mut mids = Vec::new();
    for id in ids {
        let Some(orig) = p.clips.get(&id).cloned() else {
            continue;
        };
        let ia = if a <= orig.start + EPS_FRAMES {
            orig.start
        } else {
            a
        };
        let ib = if b >= orig.end() - EPS_FRAMES {
            orig.end()
        } else {
            b
        };
        let mut spans = Vec::new();
        if orig.start < ia {
            spans.push((orig.start, ia, false));
        }
        spans.push((ia, ib, true));
        if ib < orig.end() {
            spans.push((ib, orig.end(), false));
        }
        let last = spans.len() - 1;
        for (i, (s, e, mid)) in spans.into_iter().enumerate() {
            let mut piece = orig.clone();
            if i > 0 {
                piece.id = p.new_id("clip");
            }
            piece.start = s;
            piece.dur = e - s;
            piece.src_offset = orig.src_offset + (s - orig.start);
            if i > 0 {
                piece.fade_in = 0;
            }
            if i < last {
                piece.fade_out = 0;
            }
            clamp_fades(&mut piece);
            if mid {
                mids.push(piece.id.clone());
            }
            p.clips.insert(piece.id.clone(), piece);
        }
    }
    mids
}

/// Copies of the parts of the clips inside `[a, b)` (nothing changes in the project).
fn pieces_in(p: &Project, a: i64, b: i64, filter: &dyn Fn(&Clip) -> bool) -> Vec<Clip> {
    let mut out = Vec::new();
    for c in p.clips.values() {
        if !filter(c) || c.end() <= a + EPS_FRAMES || c.start >= b - EPS_FRAMES {
            continue;
        }
        let mut piece = c.clone();
        let ia = a.max(c.start);
        let ib = b.min(c.end());
        piece.start = ia;
        piece.dur = ib - ia;
        piece.src_offset = c.src_offset + (ia - c.start);
        if ia > c.start {
            piece.fade_in = 0;
        }
        if ib < c.end() {
            piece.fade_out = 0;
        }
        clamp_fades(&mut piece);
        out.push(piece);
    }
    out
}

fn env_fix(e: &mut Env) {
    let len = e.b - e.a;
    e.fade_in = e.fade_in.clamp(0, len);
    e.fade_out = e.fade_out.clamp(0, len - e.fade_in);
}

fn move_track(p: &mut Project, id: &str, group_id: &str, index: Option<usize>) {
    let Some(pos) = p.tracks.iter().position(|t| t.id == id) else {
        return;
    };
    let mut t = p.tracks.remove(pos);
    t.group_id = group_id.to_string();
    let in_group: Vec<usize> = p
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, x)| x.group_id == group_id)
        .map(|(i, _)| i)
        .collect();
    let at = match index {
        Some(i) if i < in_group.len() => in_group[i],
        _ => match in_group.last() {
            Some(&l) => l + 1,
            None => p.tracks.len(),
        },
    };
    p.tracks.insert(at, t);
}

/// Run `op` on `w`. Everything the command needs from the library goes through `lib`.
pub fn run(w: &mut Project, op: &Op, lib: &dyn Library) -> R<OpOut> {
    let mut out = OpOut::default();
    match op {
        Op::CreateGroup { name, color } => {
            let n = w.groups.len();
            let name = match name {
                Some(n) => validate_name(n)?,
                None => format!("Gruppe {}", n + 1),
            };
            let color = match color {
                Some(c) => {
                    check_color(c)?;
                    c.clone()
                }
                None => SWATCHES[n % SWATCHES.len()].to_string(),
            };
            let id = w.new_id("g");
            w.groups.push(Group {
                id: id.clone(),
                name,
                color,
                collapsed: false,
            });
            out.created.push(id);
        }
        Op::UpdateGroup {
            id,
            name,
            color,
            index,
        } => {
            let pos = w
                .groups
                .iter()
                .position(|g| &g.id == id)
                .ok_or_else(|| ProjectError::not_found(format!("there is no group {id}")))?;
            if let Some(n) = name {
                w.groups[pos].name = validate_name(n)?;
            }
            if let Some(c) = color {
                check_color(c)?;
                w.groups[pos].color = c.clone();
            }
            if let Some(i) = index {
                let g = w.groups.remove(pos);
                w.groups.insert((*i).min(w.groups.len()), g);
            }
        }
        Op::CollapseGroup { id, collapsed } => {
            let g = w
                .groups
                .iter_mut()
                .find(|g| &g.id == id)
                .ok_or_else(|| ProjectError::not_found(format!("there is no group {id}")))?;
            g.collapsed = *collapsed;
        }
        Op::DeleteGroup { id } => {
            if !w.groups.iter().any(|g| &g.id == id) {
                return Err(ProjectError::not_found(format!("there is no group {id}")));
            }
            if w.tracks.iter().any(|t| &t.group_id == id) {
                return Err(ProjectError::conflict(
                    "group_not_empty",
                    "the group still has tracks; move them first",
                ));
            }
            w.groups.retain(|g| &g.id != id);
        }
        Op::UpdateTrack {
            id,
            group_id,
            index,
            color,
            height,
        } => {
            let t = w
                .track(id)
                .cloned()
                .ok_or_else(|| ProjectError::not_found(format!("there is no track {id}")))?;
            if let Some(c) = color.as_ref().and_then(|c| c.as_ref()) {
                check_color(c)?;
            }
            if let Some(g) = group_id {
                if !w.groups.iter().any(|x| &x.id == g) {
                    return Err(ProjectError::not_found(format!("there is no group {g}")));
                }
            }
            if group_id.is_some() || index.is_some() {
                let g = group_id.clone().unwrap_or(t.group_id.clone());
                move_track(w, id, &g, *index);
            }
            let tr = w
                .tracks
                .iter_mut()
                .find(|x| &x.id == id)
                .expect("track exists");
            if let Some(c) = color {
                tr.color = c.clone();
            }
            if let Some(h) = height {
                tr.height = *h;
            }
        }
        Op::TrackFlags {
            id,
            mute,
            solo,
            expanded,
            folded,
        } => {
            let t = w
                .tracks
                .iter_mut()
                .find(|x| &x.id == id)
                .ok_or_else(|| ProjectError::not_found(format!("there is no track {id}")))?;
            if let Some(v) = mute {
                t.mute = *v;
            }
            if let Some(v) = solo {
                t.solo = *v;
            }
            if let Some(v) = expanded {
                t.expanded = *v && t.format != "mono";
            }
            if let Some(v) = folded {
                t.folded = *v;
            }
        }
        Op::Split { ids, at, level } => {
            for id in expand(w, ids, *level)? {
                let c = w.clips[&id].clone();
                if c.start + EPS_FRAMES < *at && *at + EPS_FRAMES < c.end() {
                    let mut right = new_clip_from(w, &c);
                    right.start = *at;
                    right.src_offset = c.src_offset + (*at - c.start);
                    right.dur = c.end() - *at;
                    right.fade_in = 0;
                    clamp_fades(&mut right);
                    let left = w.clips.get_mut(&id).expect("clip exists");
                    left.dur = *at - c.start;
                    left.fade_out = 0;
                    clamp_fades(left);
                    out.created.push(right.id.clone());
                    w.clips.insert(right.id.clone(), right);
                }
            }
        }
        Op::Delete { ids, level } => {
            for id in expand(w, ids, *level)? {
                w.clips.remove(&id);
            }
        }
        Op::Duplicate { ids, level } => {
            let set: Vec<Clip> = expand(w, ids, *level)?
                .iter()
                .map(|i| w.clips[i].clone())
                .collect();
            let t0 = set.iter().map(|c| c.start).min().unwrap_or(0);
            let t1 = set.iter().map(Clip::end).max().unwrap_or(0);
            let span = t1 - t0;
            for c in set {
                let mut n = new_clip_from(w, &c);
                n.start += span;
                n.ref_align += span;
                out.created.push(n.id.clone());
                w.clips.insert(n.id.clone(), n);
            }
        }
        Op::Move {
            ids,
            delta,
            copy,
            level,
        } => {
            let set = expand(w, ids, *level)?;
            let min_start = set.iter().map(|i| w.clips[i].start).min().unwrap_or(0);
            let d = (*delta).max(-min_start);
            out.clamped = d != *delta;
            for id in set {
                let c = w.clips[&id].clone();
                let keep_sync = *level == Level::Group;
                if *copy {
                    let mut n = new_clip_from(w, &c);
                    n.start += d;
                    if keep_sync {
                        n.ref_align += d;
                    }
                    out.created.push(n.id.clone());
                    w.clips.insert(n.id.clone(), n);
                } else {
                    let m = w.clips.get_mut(&id).expect("clip exists");
                    m.start += d;
                    if keep_sync {
                        m.ref_align += d;
                    }
                }
            }
        }
        Op::Drop {
            id,
            start,
            track_id,
            ch,
            to_row,
            copy,
        } => {
            let c = get(w, id)?.clone();
            let to = w
                .track(track_id)
                .cloned()
                .ok_or_else(|| ProjectError::not_found(format!("there is no track {track_id}")))?;
            let from = w
                .track(&c.track_id)
                .cloned()
                .ok_or_else(|| ProjectError::not_found("the clip's track is gone"))?;
            if let Some(m) = drop_rule(w, &c, *ch, &to.id, *to_row) {
                return Err(ProjectError::conflict("drop_refused", m));
            }
            let start = (*start).max(0);
            let n_to = to.channels();
            let color = c.color.clone().or_else(|| track_color(w, &from.id));
            if to.id == from.id {
                let m = w.clips.get_mut(id).expect("clip exists");
                m.start = start;
                if let (Some(r), true) = (to_row, m.src.is_some()) {
                    m.ch_taken = (0..n_to as u32).filter(|k| k != r).collect();
                }
                return Ok(out);
            }
            if let Some(r) = *to_row {
                let home = c
                    .src
                    .as_ref()
                    .is_some_and(|s| s.track_id == to.id && s.ch == r);
                let origin = home
                    .then(|| {
                        w.clips
                            .values()
                            .find(|o| {
                                o.track_id == to.id
                                    && o.take_id == c.take_id
                                    && o.ch_taken.contains(&r)
                            })
                            .map(|o| o.id.clone())
                    })
                    .flatten();
                if let Some(oid) = origin {
                    let o = w.clips.get_mut(&oid).expect("origin exists");
                    o.ch_taken.retain(|k| *k != r);
                    if let Some(slot) = o.ch_offset.get_mut(r as usize) {
                        *slot = start - o.start;
                    }
                    if !*copy {
                        w.clips.remove(id);
                    }
                    out.created.push(oid);
                } else {
                    let mut n = new_clip_from(w, &c);
                    n.track_id = to.id.clone();
                    n.start = start;
                    n.ref_align = start - c.src_offset;
                    n.ch_offset = vec![0; n_to];
                    n.color = color;
                    n.fmt = None;
                    n.ch_taken = (0..n_to as u32).filter(|k| *k != r).collect();
                    let src_track = c
                        .src
                        .as_ref()
                        .map(|s| s.track_id.clone())
                        .unwrap_or(from.id.clone());
                    let src_ch = ch.or(c.src.as_ref().map(|s| s.ch)).unwrap_or(0);
                    n.src = Some(ClipSrc {
                        track_id: src_track,
                        ch: src_ch,
                    });
                    if let Some(k) = ch {
                        if !*copy {
                            w.clips.get_mut(id).expect("clip exists").ch_taken.push(*k);
                        }
                    } else if !*copy {
                        w.clips.remove(id);
                    }
                    out.created.push(n.id.clone());
                    w.clips.insert(n.id.clone(), n);
                }
            } else if let Some(k) = *ch {
                let mut n = new_clip_from(w, &c);
                n.track_id = to.id.clone();
                n.start = start;
                n.ch_offset = vec![0];
                n.ch_taken = Vec::new();
                n.color = color;
                n.fmt = None;
                n.src = Some(c.src.clone().unwrap_or(ClipSrc {
                    track_id: from.id.clone(),
                    ch: k,
                }));
                n.ref_align = start - c.src_offset;
                if !*copy {
                    w.clips.get_mut(id).expect("clip exists").ch_taken.push(k);
                }
                out.created.push(n.id.clone());
                w.clips.insert(n.id.clone(), n);
            } else if *copy {
                let mut n = new_clip_from(w, &c);
                n.track_id = to.id.clone();
                n.start = start;
                n.ref_align = start - c.src_offset;
                n.ch_offset = vec![0; n_to];
                n.ch_taken = Vec::new();
                n.color = color;
                out.created.push(n.id.clone());
                w.clips.insert(n.id.clone(), n);
            } else {
                let m = w.clips.get_mut(id).expect("clip exists");
                m.track_id = to.id.clone();
                m.start = start;
                m.ref_align = start - m.src_offset;
                m.ch_offset = vec![0; n_to];
                m.ch_taken = Vec::new();
                m.color = color;
            }
        }
        Op::Trim {
            id,
            edge,
            to,
            level,
        } => {
            let set = expand(w, std::slice::from_ref(id), *level)?;
            let c = w.clips[id].clone();
            // Limits the source sets (from the library; unknown take: no source limit).
            let mut lo = i64::MIN;
            let mut hi = i64::MAX;
            let mut bounds = Vec::new();
            for sid in &set {
                let x = &w.clips[sid];
                bounds.push((sid.clone(), source_bounds(w, x, lib)?));
            }
            let want;
            let got;
            match edge {
                Edge::Start => {
                    want = *to - c.start;
                    for (sid, b) in &bounds {
                        let x = &w.clips[sid];
                        lo = lo
                            .max(b.map_or(-x.src_offset, |b| b.0 - x.src_offset))
                            .max(-x.start);
                        hi = hi.min(x.dur - MIN_CLIP_FRAMES);
                    }
                    got = want.clamp(lo, hi.max(lo));
                    for sid in &set {
                        let x = w.clips.get_mut(sid).expect("clip exists");
                        x.start += got;
                        x.dur -= got;
                        x.src_offset += got;
                        clamp_fades(x);
                    }
                }
                Edge::End => {
                    want = *to - c.end();
                    for (sid, b) in &bounds {
                        let x = &w.clips[sid];
                        lo = lo.max(MIN_CLIP_FRAMES - x.dur);
                        if let Some(b) = b {
                            hi = hi.min(b.1 - (x.src_offset + x.dur));
                        }
                    }
                    got = want.clamp(lo, hi.max(lo));
                    for sid in &set {
                        let x = w.clips.get_mut(sid).expect("clip exists");
                        x.dur += got;
                        clamp_fades(x);
                    }
                }
            }
            out.clamped = got != want;
        }
        Op::Patch { ids, level, patch } => {
            for id in expand(w, ids, *level)? {
                let c = w.clips.get_mut(&id).expect("clip exists");
                if let Some(g) = patch.gain_db {
                    c.gain_db = g;
                }
                if let Some(m) = patch.muted {
                    c.muted = m;
                }
                if let Some(b) = patch.bad {
                    c.bad = b;
                }
                if let Some(col) = &patch.color {
                    c.color = col.clone();
                }
                if let Some(f) = patch.fade_in {
                    c.fade_in = f;
                }
                if let Some(f) = patch.fade_out {
                    c.fade_out = f;
                }
                if let Some(s) = patch.fade_in_shape {
                    c.fade_in_shape = s;
                }
                if let Some(s) = patch.fade_out_shape {
                    c.fade_out_shape = s;
                }
                if let Some(o) = &patch.ch_offset {
                    c.ch_offset = o.clone();
                }
                if patch.fade_in.is_some() || patch.fade_out.is_some() {
                    if c.fade_in < 0 || c.fade_out < 0 {
                        return Err(ProjectError::invalid("fades must not be negative"));
                    }
                    clamp_fades(c);
                }
            }
        }
        Op::Sync { id } => {
            get(w, id)?;
            let c = w.clips.get_mut(id).expect("clip exists");
            c.start = c.ref_align + c.src_offset;
            c.ch_offset = vec![0; c.ch_offset.len()];
        }
        Op::Paste { clips, at } => {
            for c in clips {
                if lib.take(&c.take_id).is_none()
                    && !w.clips.values().any(|o| o.take_id == c.take_id)
                {
                    return Err(ProjectError::conflict(
                        "take_missing",
                        format!("there is no take {}", c.take_id),
                    ));
                }
            }
            let usable: Vec<&Clip> = clips
                .iter()
                .filter(|c| w.track(&c.track_id).is_some())
                .collect();
            if usable.is_empty() {
                return Err(ProjectError::not_found(
                    "none of the tracks of the clips exists",
                ));
            }
            let t0 = usable.iter().map(|c| c.start).min().unwrap_or(0);
            let shift = *at - t0;
            for c in usable {
                let mut n = c.clone();
                n.live = false;
                n.id = w.new_id("clip");
                n.start += shift;
                n.ref_align += shift;
                out.created.push(n.id.clone());
                w.clips.insert(n.id.clone(), n);
            }
        }
        Op::Range {
            op,
            a,
            b,
            track_ids,
        } => {
            if *a < 0 || b <= a {
                return Err(ProjectError::invalid("the range needs 0 <= a < b"));
            }
            let tracks: Option<HashSet<String>> =
                track_ids.as_ref().map(|v| v.iter().cloned().collect());
            let filter = |c: &Clip| tracks.as_ref().is_none_or(|t| t.contains(&c.track_id));
            match op {
                RangeOp::Copy => out.removed = pieces_in(w, *a, *b, &filter),
                RangeOp::Duplicate => {
                    let shift = *b - *a;
                    for mut c in pieces_in(w, *a, *b, &filter) {
                        c.id = w.new_id("clip");
                        c.start += shift;
                        out.created.push(c.id.clone());
                        w.clips.insert(c.id.clone(), c);
                    }
                }
                RangeOp::Delete | RangeOp::Cut => {
                    let mids = split_out(w, *a, *b, &filter);
                    for id in mids {
                        if let Some(c) = w.clips.remove(&id) {
                            if *op == RangeOp::Cut {
                                out.removed.push(c);
                            }
                        }
                    }
                }
                RangeOp::Mute => {
                    for id in split_out(w, *a, *b, &filter) {
                        if let Some(c) = w.clips.get_mut(&id) {
                            c.muted = true;
                            out.created.push(id);
                        }
                    }
                }
                RangeOp::Normalize => {
                    for id in split_out(w, *a, *b, &filter) {
                        let c = w.clips[&id].clone();
                        let mut peak = 0f32;
                        for s in clip_sources(w, &c) {
                            let p = lib
                                .peak(
                                    &c.take_id,
                                    &s.slot,
                                    s.channel,
                                    c.src_offset,
                                    c.src_offset + c.dur,
                                )
                                .ok_or_else(|| {
                                    ProjectError::conflict(
                                        "audio_unavailable",
                                        format!("the audio of clip {id} cannot be read"),
                                    )
                                })?;
                            peak = peak.max(p);
                        }
                        if peak <= 0.0 {
                            continue;
                        }
                        let db = -0.1 - 20.0 * f64::from(peak).log10();
                        let m = w.clips.get_mut(&id).expect("clip exists");
                        m.gain_db = ((db * 10.0).round() / 10.0).clamp(GAIN_MIN_DB, GAIN_MAX_DB);
                        m.muted = false;
                        out.created.push(id);
                    }
                    if out.created.is_empty() {
                        return Err(ProjectError::not_found(
                            "there is no clip with sound in the range",
                        ));
                    }
                }
            }
        }
        Op::EnvSet {
            a,
            b,
            gain_db,
            fade_in,
            fade_out,
            in_shape,
            out_shape,
        } => {
            if *a < 0 || b <= a {
                return Err(ProjectError::invalid("the range needs 0 <= a < b"));
            }
            let existing = w
                .envs
                .values()
                .find(|e| e.a == *a && e.b == *b)
                .map(|e| e.id.clone());
            let id = match existing {
                Some(id) => id,
                None => {
                    let id = w.new_id("env");
                    w.envs.insert(
                        id.clone(),
                        Env {
                            id: id.clone(),
                            a: *a,
                            b: *b,
                            gain_db: 0.0,
                            fade_in: 0,
                            fade_out: 0,
                            in_shape: FadeShape::Linear,
                            out_shape: FadeShape::Linear,
                        },
                    );
                    out.created.push(id.clone());
                    id
                }
            };
            let e = w.envs.get_mut(&id).expect("envelope exists");
            if let Some(g) = gain_db {
                if !g.is_finite() || !(GAIN_MIN_DB..=GAIN_MAX_DB).contains(g) {
                    return Err(ProjectError::invalid(format!(
                        "gainDb must be between {GAIN_MIN_DB} and {GAIN_MAX_DB}"
                    )));
                }
                e.gain_db = (g * 10.0).round() / 10.0;
            }
            if fade_in.is_some_and(|f| f < 0) || fade_out.is_some_and(|f| f < 0) {
                return Err(ProjectError::invalid("fades must not be negative"));
            }
            if let Some(f) = fade_in {
                e.fade_in = *f;
            }
            if let Some(f) = fade_out {
                e.fade_out = *f;
            }
            if let Some(s) = in_shape {
                e.in_shape = *s;
            }
            if let Some(s) = out_shape {
                e.out_shape = *s;
            }
            env_fix(e);
        }
        Op::EnvDelete { id } => {
            w.envs
                .remove(id)
                .ok_or_else(|| ProjectError::not_found(format!("there is no envelope {id}")))?;
        }
        Op::AddMarker { t, name, take_id } => {
            if *t < 0 {
                return Err(ProjectError::invalid("t must not be negative"));
            }
            let name = match name {
                Some(n) => validate_name(n)?,
                None => format!("Marker {}", w.markers.len() + 1),
            };
            let id = w.new_id("m");
            w.markers.insert(
                id.clone(),
                Marker {
                    id: id.clone(),
                    t: *t,
                    name,
                    take_id: take_id.clone(),
                },
            );
            out.created.push(id);
        }
        Op::UpdateMarker { id, t, name } => {
            let name = name.as_deref().map(validate_name).transpose()?;
            let m = w
                .markers
                .get_mut(id)
                .ok_or_else(|| ProjectError::not_found(format!("there is no marker {id}")))?;
            if let Some(t) = t {
                if *t < 0 {
                    return Err(ProjectError::invalid("t must not be negative"));
                }
                m.t = *t;
            }
            if let Some(n) = name {
                m.name = n;
            }
        }
        Op::DeleteMarker { id } => {
            w.markers
                .remove(id)
                .ok_or_else(|| ProjectError::not_found(format!("there is no marker {id}")))?;
        }
        Op::TakeMeta {
            id,
            name,
            note,
            bad,
            color,
        } => {
            lib.take(id)
                .ok_or_else(|| ProjectError::not_found(format!("there is no take {id}")))?;
            let mut meta = w.takes.get(id).cloned().unwrap_or(TakeMeta {
                id: id.clone(),
                ..Default::default()
            });
            if let Some(n) = name {
                meta.name = n.as_deref().map(validate_name).transpose()?;
            }
            if let Some(n) = note {
                if n.chars().count() > 1024 || n.chars().any(|c| c.is_control() && c != '\n') {
                    return Err(ProjectError::invalid(
                        "the note is too long or has control characters",
                    ));
                }
                meta.note = n.clone();
            }
            if let Some(c) = color {
                if let Some(c) = c {
                    check_color(c)?;
                }
                meta.color = c.clone();
            }
            if let Some(b) = bad {
                meta.bad = *b;
                // The take's switch sets all its clips (5.1).
                for c in w.clips.values_mut().filter(|c| &c.take_id == id) {
                    c.bad = None;
                }
            }
            w.takes.insert(id.clone(), meta);
        }
        Op::TakeInsert { id, at, track_ids } => {
            if *at < 0 {
                return Err(ProjectError::invalid("at must not be negative"));
            }
            let take = lib.take(id).ok_or_else(|| {
                ProjectError::conflict("take_missing", format!("there is no take {id}"))
            })?;
            if !take.complete || take.files.is_empty() {
                return Err(ProjectError::conflict(
                    "take_incomplete",
                    "the take has no finished files",
                ));
            }
            let mut any = false;
            for (slot, channels, ext) in slots(&take) {
                if track_ids.as_ref().is_some_and(|t| !t.contains(&slot)) {
                    continue;
                }
                let Some(track) = w.track(&slot).cloned() else {
                    continue;
                };
                any = true;
                let mut c = base_clip(w, &take.id, &track, channels, &ext, take.start_index as i64);
                c.start = *at + ext.start;
                c.ref_align = *at;
                out.created.push(c.id.clone());
                w.clips.insert(c.id.clone(), c);
            }
            if !any {
                return Err(ProjectError::conflict(
                    "tracks_missing",
                    "none of the tracks of the take exists",
                ));
            }
        }
        Op::TakeRemove { id } => {
            let ids: Vec<String> = w
                .clips
                .values()
                .filter(|c| &c.take_id == id)
                .map(|c| c.id.clone())
                .collect();
            if ids.is_empty() {
                return Err(ProjectError::not_found(format!(
                    "take {id} has no clips on the timeline"
                )));
            }
            for i in ids {
                w.clips.remove(&i);
            }
        }
    }
    Ok(out)
}

/// A clip for one recorded slot, at the slot's own place in the take.
pub fn base_clip(
    w: &mut Project,
    take_id: &str,
    track: &Track,
    channels: u32,
    ext: &super::source::Extent,
    take_start: i64,
) -> Clip {
    let fmt =
        (track.channels() as u32 != channels).then(|| crate::control::format_id(channels as u16));
    Clip {
        id: w.new_id("clip"),
        track_id: track.id.clone(),
        take_id: take_id.to_string(),
        start: take_start + ext.start,
        dur: ext.frames,
        src_offset: ext.start,
        gain_db: 0.0,
        ref_align: take_start,
        ch_offset: vec![0; channels as usize],
        color: None,
        muted: false,
        bad: None,
        fade_in: 0,
        fade_out: 0,
        fade_in_shape: FadeShape::Linear,
        fade_out_shape: FadeShape::Linear,
        fmt,
        ch_taken: Vec::new(),
        src: None,
        live: false,
    }
}

/// The range of the source a clip may use: `[lo, hi)` in take frames, over all its source
/// channels. `None` if the take is not in the library (no limit then).
fn source_bounds(p: &Project, c: &Clip, lib: &dyn Library) -> R<Option<(i64, i64)>> {
    let Some(take) = lib.take(&c.take_id) else {
        return Ok(None);
    };
    if !take.complete || take.files.is_empty() {
        return Err(ProjectError::conflict(
            "take_incomplete",
            format!("take {} has no finished files", c.take_id),
        ));
    }
    let mut lo = i64::MIN;
    let mut hi = i64::MAX;
    for s in clip_sources(p, c) {
        let e = channel_extent(&take, &s.slot, u64::from(s.channel) + 1).ok_or_else(|| {
            ProjectError::invalid(format!(
                "take {} has no channel {} of {}",
                c.take_id,
                s.channel + 1,
                s.slot
            ))
        })?;
        lo = lo.max(e.start);
        hi = hi.min(e.end());
    }
    Ok(Some((lo, hi)))
}

type Geometry<'a> = (
    &'a str,
    &'a str,
    i64,
    i64,
    i64,
    &'a [u32],
    &'a Option<ClipSrc>,
    &'a Option<String>,
);

fn geometry(c: &Clip) -> Geometry<'_> {
    (
        &c.track_id,
        &c.take_id,
        c.start,
        c.dur,
        c.src_offset,
        &c.ch_taken,
        &c.src,
        &c.fmt,
    )
}

/// Check the clips a command changed or made (12.7, rules): shape, the source limits and
/// overlaps. Clips whose place did not change are not checked for overlaps.
pub fn check_clips(before: &Project, after: &Project, lib: &dyn Library) -> R<()> {
    let changed: Vec<&Clip> = after
        .clips
        .values()
        .filter(|c| before.clips.get(&c.id) != Some(*c))
        .collect();
    for c in &changed {
        after
            .validate_clip_shape(c)
            .map_err(ProjectError::Invalid)?;
        let moved = before
            .clips
            .get(&c.id)
            .is_none_or(|b| geometry(b) != geometry(c));
        if !moved {
            continue;
        }
        if let Some((lo, hi)) = source_bounds(after, c, lib)? {
            if c.src_offset < lo || c.src_offset + c.dur > hi {
                return Err(ProjectError::invalid(format!(
                    "clip {} reaches outside the recorded audio ({lo}..{hi} frames of the take)",
                    c.id
                )));
            }
        }
        let mask = row_mask(after, c);
        for o in after.clips.values() {
            if o.id != c.id
                && o.track_id == c.track_id
                && o.start < c.end()
                && o.end() > c.start
                && row_mask(after, o) & mask != 0
            {
                return Err(ProjectError::conflict(
                    "target_busy",
                    format!("clip {} would overlap clip {} on the track", c.id, o.id),
                ));
            }
        }
    }
    Ok(())
}
