//! Changes of a project as deltas, and the undo/redo stack (SPECIFICATION.md 12.7).
//!
//! A [`Delta`] names the objects that changed with their new state (or `None` for "gone").
//! A [`Patch`] holds the delta that undoes a step and the one that redoes it, so undo never
//! touches anything the step did not change (a take recorded since stays where it is).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};

use super::model::{Clip, Env, Group, Marker, Project, TakeMeta, Track};

/// Steps kept (SPECIFICATION.md 12.7).
pub const HISTORY_DEPTH: usize = 200;
/// Steps with the same coalesce key within this time are one step.
pub const COALESCE_WINDOW: Duration = Duration::from_secs(1);

/// Changed objects of one kind: `Some` = now this, `None` = removed.
#[derive(Debug, Clone, PartialEq)]
pub struct Coll<T>(pub BTreeMap<String, Option<T>>);

impl<T> Default for Coll<T> {
    fn default() -> Self {
        Coll(BTreeMap::new())
    }
}

impl<T: Serialize> Serialize for Coll<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let upsert: Vec<&T> = self.0.values().filter_map(Option::as_ref).collect();
        let remove: Vec<&String> = self
            .0
            .iter()
            .filter(|(_, v)| v.is_none())
            .map(|(k, _)| k)
            .collect();
        let mut st = s.serialize_struct("Coll", 2)?;
        st.serialize_field("upsert", &upsert)?;
        st.serialize_field("remove", &remove)?;
        st.end()
    }
}

impl<T> Coll<T> {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<T: Clone + PartialEq> Coll<T> {
    fn diff(before: &BTreeMap<String, T>, after: &BTreeMap<String, T>) -> Coll<T> {
        let mut out = BTreeMap::new();
        for (k, v) in after {
            if before.get(k) != Some(v) {
                out.insert(k.clone(), Some(v.clone()));
            }
        }
        for k in before.keys() {
            if !after.contains_key(k) {
                out.insert(k.clone(), None);
            }
        }
        Coll(out)
    }

    fn apply(&self, map: &mut BTreeMap<String, T>) {
        for (k, v) in &self.0 {
            match v {
                Some(v) => {
                    map.insert(k.clone(), v.clone());
                }
                None => {
                    map.remove(k);
                }
            }
        }
    }

    /// Merge `other` into `self`; where both name an object, `other_wins` decides.
    fn merge(&mut self, other: Coll<T>, other_wins: bool) {
        for (k, v) in other.0 {
            if other_wins || !self.0.contains_key(&k) {
                self.0.insert(k, v);
            }
        }
    }
}

/// Changes to groups, tracks and the rest, and the new order of groups and tracks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Delta {
    pub groups: Coll<Group>,
    pub tracks: Coll<Track>,
    pub takes: Coll<TakeMeta>,
    pub clips: Coll<Clip>,
    pub markers: Coll<Marker>,
    pub envs: Coll<Env>,
    pub group_order: Option<Vec<String>>,
    pub track_order: Option<Vec<String>>,
}

impl Serialize for Delta {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut st = s.serialize_struct("Delta", 7)?;
        macro_rules! field {
            ($name:literal, $v:expr) => {
                if !$v.is_empty() {
                    st.serialize_field($name, &$v)?;
                }
            };
        }
        field!("groups", self.groups);
        field!("tracks", self.tracks);
        field!("takes", self.takes);
        field!("clips", self.clips);
        field!("markers", self.markers);
        field!("envs", self.envs);
        if self.group_order.is_some() || self.track_order.is_some() {
            let order = serde_json::json!({"groups": self.group_order, "tracks": self.track_order});
            let mut o = order;
            if let Some(m) = o.as_object_mut() {
                m.retain(|_, v| !v.is_null());
            }
            st.serialize_field("order", &o)?;
        }
        st.end()
    }
}

fn map_of<T: Clone>(items: &[T], id: impl Fn(&T) -> &str) -> BTreeMap<String, T> {
    items
        .iter()
        .map(|x| (id(x).to_string(), x.clone()))
        .collect()
}

impl Delta {
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
            && self.tracks.is_empty()
            && self.takes.is_empty()
            && self.clips.is_empty()
            && self.markers.is_empty()
            && self.envs.is_empty()
            && self.group_order.is_none()
            && self.track_order.is_none()
    }

    /// What turns `before` into `after`.
    pub fn between(before: &Project, after: &Project) -> Delta {
        Self::build(before, after, false)
    }

    /// What turns `after` back into `before`.
    pub fn undoing(before: &Project, after: &Project) -> Delta {
        Self::build(before, after, true)
    }

    fn build(before: &Project, after: &Project, inverse: bool) -> Delta {
        let f = |b: &Project, a: &Project| Delta::forward(b, a);
        if inverse {
            f(after, before)
        } else {
            f(before, after)
        }
    }

    fn forward(before: &Project, after: &Project) -> Delta {
        let (bg, ag) = (
            map_of(&before.groups, |g| &g.id),
            map_of(&after.groups, |g| &g.id),
        );
        let (bt, at) = (
            map_of(&before.tracks, |g| &g.id),
            map_of(&after.tracks, |g| &g.id),
        );
        let ids = |v: &[Group]| v.iter().map(|g| g.id.clone()).collect::<Vec<_>>();
        let tids = |v: &[Track]| v.iter().map(|g| g.id.clone()).collect::<Vec<_>>();
        Delta {
            groups: Coll::diff(&bg, &ag),
            tracks: Coll::diff(&bt, &at),
            takes: Coll::diff(&before.takes, &after.takes),
            clips: Coll::diff(&before.clips, &after.clips),
            markers: Coll::diff(&before.markers, &after.markers),
            envs: Coll::diff(&before.envs, &after.envs),
            group_order: (ids(&before.groups) != ids(&after.groups)).then(|| ids(&after.groups)),
            track_order: (tids(&before.tracks) != tids(&after.tracks)).then(|| tids(&after.tracks)),
        }
    }

    /// Put the changes into `p`.
    pub fn apply(&self, p: &mut Project) {
        let mut g = map_of(&p.groups, |g| &g.id);
        self.groups.apply(&mut g);
        p.groups = ordered(g, &p.groups, |x| &x.id, self.group_order.as_deref());
        let mut t = map_of(&p.tracks, |g| &g.id);
        self.tracks.apply(&mut t);
        p.tracks = ordered(t, &p.tracks, |x| &x.id, self.track_order.as_deref());
        self.takes.apply(&mut p.takes);
        self.clips.apply(&mut p.clips);
        self.markers.apply(&mut p.markers);
        self.envs.apply(&mut p.envs);
        // A clip whose track is gone cannot be shown or exported.
        let tracks: std::collections::HashSet<&str> =
            p.tracks.iter().map(|t| t.id.as_str()).collect();
        p.clips.retain(|_, c| tracks.contains(c.track_id.as_str()));
    }

    fn merge(&mut self, other: Delta, other_wins: bool) {
        self.groups.merge(other.groups, other_wins);
        self.tracks.merge(other.tracks, other_wins);
        self.takes.merge(other.takes, other_wins);
        self.clips.merge(other.clips, other_wins);
        self.markers.merge(other.markers, other_wins);
        self.envs.merge(other.envs, other_wins);
        if other.group_order.is_some() && (other_wins || self.group_order.is_none()) {
            self.group_order = other.group_order;
        }
        if other.track_order.is_some() && (other_wins || self.track_order.is_none()) {
            self.track_order = other.track_order;
        }
    }

    /// Forget every clip in `ids` (a take was deleted for good).
    fn drop_clips(&mut self, ids: &std::collections::HashSet<String>) {
        self.clips.0.retain(|k, _| !ids.contains(k));
    }
}

/// The items of `map` in the order of `order`; without an order the old sequence stays and
/// new items come last (in id order).
fn ordered<T: Clone>(
    mut map: BTreeMap<String, T>,
    old: &[T],
    id: impl Fn(&T) -> &str,
    order: Option<&[String]>,
) -> Vec<T> {
    let mut out = Vec::with_capacity(map.len());
    if let Some(order) = order {
        for k in order {
            if let Some(v) = map.remove(k) {
                out.push(v);
            }
        }
    } else {
        for o in old {
            if let Some(v) = map.remove(id(o)) {
                out.push(v);
            }
        }
    }
    out.extend(map.into_values());
    out
}

/// One undoable step.
#[derive(Debug, Clone)]
pub struct Patch {
    pub undo: Delta,
    pub redo: Delta,
}

impl Patch {
    pub fn between(before: &Project, after: &Project) -> Patch {
        Patch {
            undo: Delta::undoing(before, after),
            redo: Delta::between(before, after),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.redo.is_empty() && self.undo.is_empty()
    }
}

#[derive(Debug, Clone)]
struct Step {
    patch: Patch,
    key: Option<(String, Instant)>,
}

/// The undo and redo stacks.
#[derive(Debug, Default)]
pub struct History {
    past: Vec<Step>,
    future: Vec<Step>,
}

impl History {
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn clear(&mut self) {
        self.past.clear();
        self.future.clear();
    }

    /// Record a step. A step with the same `key` as the previous one, within
    /// [`COALESCE_WINDOW`], is merged into it (dragging).
    pub fn push(&mut self, patch: Patch, key: Option<&str>, now: Instant) {
        self.future.clear();
        if let (Some(k), Some(last)) = (key, self.past.last_mut()) {
            if let Some((lk, at)) = &last.key {
                if lk == k && now.duration_since(*at) <= COALESCE_WINDOW {
                    last.patch.undo.merge(patch.undo, false);
                    last.patch.redo.merge(patch.redo, true);
                    last.key = Some((k.to_string(), now));
                    return;
                }
            }
        }
        self.past.push(Step {
            patch,
            key: key.map(|k| (k.to_string(), now)),
        });
        if self.past.len() > HISTORY_DEPTH {
            self.past.remove(0);
        }
    }

    /// The delta to apply for one step back; it moves to the redo stack.
    pub fn undo(&mut self) -> Option<Delta> {
        let step = self.past.pop()?;
        let d = step.patch.undo.clone();
        self.future.push(Step { key: None, ..step });
        Some(d)
    }

    pub fn redo(&mut self) -> Option<Delta> {
        let step = self.future.pop()?;
        let d = step.patch.redo.clone();
        self.past.push(Step { key: None, ..step });
        Some(d)
    }

    /// A take was deleted for good: its clips leave every step.
    pub fn forget_take(&mut self, take_id: &str, project: &Project) {
        let mut ids: std::collections::HashSet<String> = project
            .clips
            .values()
            .filter(|c| c.take_id == take_id)
            .map(|c| c.id.clone())
            .collect();
        let steps = self.past.iter().chain(self.future.iter());
        for s in steps {
            for d in [&s.patch.undo, &s.patch.redo] {
                for (k, v) in &d.clips.0 {
                    if v.as_ref().is_some_and(|c| c.take_id == take_id) {
                        ids.insert(k.clone());
                    }
                }
            }
        }
        for s in self.past.iter_mut().chain(self.future.iter_mut()) {
            s.patch.undo.drop_clips(&ids);
            s.patch.redo.drop_clips(&ids);
            s.patch.undo.takes.0.remove(take_id);
            s.patch.redo.takes.0.remove(take_id);
        }
        self.past.retain(|s| !s.patch.is_empty());
        self.future.retain(|s| !s.patch.is_empty());
    }
}
