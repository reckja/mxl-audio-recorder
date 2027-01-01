//! The project with its undo history, its revision and its file (SPECIFICATION.md 12.7).

use std::path::Path;
use std::time::Instant;

use crate::state::write_atomic;
use crate::takes::TakeJson;

use super::history::{Delta, History, Patch};
use super::model::*;
use super::ops::{self, check_clips, Op, OpOut, ProjectError, SWATCHES};
use super::source::{slots, Library};

/// File name in `STATE_DIR`.
pub const PROJECT_FILE: &str = "project.json";

/// What a change reports.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub changed: bool,
    pub out: OpOut,
    pub delta: Delta,
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// What the project keeps of an input slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputInfo {
    pub key: String,
    pub name: String,
    /// Format of the connection; `None` while not connected.
    pub format: Option<String>,
    pub nmos_id: Option<String>,
}

pub struct Store {
    pub project: Project,
    history: History,
    revision: u64,
    saved: u64,
}

impl Default for Store {
    fn default() -> Self {
        Self::new(Project::default())
    }
}

impl Store {
    pub fn new(project: Project) -> Store {
        Store {
            project,
            history: History::default(),
            revision: 0,
            saved: 0,
        }
    }

    /// Load `path`. No file: an empty project. A file that cannot be used is moved aside
    /// (`<name>.unreadable-<unix>`) and reported in the second value; it is never overwritten.
    pub fn load(path: &Path) -> (Store, Option<String>) {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Store::default(), None),
            Err(e) => return Self::unreadable(path, format!("cannot read: {e}")),
        };
        let parsed = serde_json::from_str::<ProjectFile>(&text)
            .map_err(|e| e.to_string())
            .and_then(Project::from_file);
        match parsed {
            Ok(p) => (Store::new(p), None),
            Err(e) => Self::unreadable(path, e),
        }
    }

    fn unreadable(path: &Path, why: String) -> (Store, Option<String>) {
        let unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let mut name = path
            .file_name()
            .map(|n| n.to_os_string())
            .unwrap_or_default();
        name.push(format!(".unreadable-{unix}"));
        let aside = path.with_file_name(name);
        let moved = std::fs::rename(path, &aside);
        let msg = match moved {
            Ok(()) => format!(
                "{} is not usable ({why}); moved to {}",
                path.display(),
                aside.display()
            ),
            Err(e) => format!(
                "{} is not usable ({why}); it could not be moved aside: {e}",
                path.display()
            ),
        };
        (Store::default(), Some(msg))
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }

    /// Changed since the last [`Store::mark_saved`].
    pub fn dirty(&self) -> bool {
        self.revision != self.saved
    }

    /// The file content and the revision it holds.
    pub fn snapshot(&self) -> (u64, ProjectFile) {
        (self.revision, self.project.to_file())
    }

    pub fn mark_saved(&mut self, revision: u64) {
        self.saved = revision;
    }

    /// Write the project file atomically.
    pub fn write(path: &Path, file: &ProjectFile) -> Result<(), String> {
        write_atomic(
            path,
            &serde_json::to_vec_pretty(file).map_err(|e| e.to_string())?,
        )
    }

    fn outcome(&self, changed: bool, out: OpOut, delta: Delta) -> Outcome {
        Outcome {
            changed,
            out,
            delta,
            revision: self.revision,
            can_undo: self.history.can_undo(),
            can_redo: self.history.can_redo(),
        }
    }

    /// Run a command. Undoable ones become a step (same `coalesce` key within a second:
    /// one step). Nothing changes if the command or the check of the result fails.
    pub fn apply(
        &mut self,
        op: &Op,
        lib: &dyn Library,
        coalesce: Option<&str>,
        now: Instant,
    ) -> Result<Outcome, ProjectError> {
        let mut w = self.project.clone();
        let out = ops::run(&mut w, op, lib)?;
        check_clips(&self.project, &w, lib)?;
        let patch = Patch::between(&self.project, &w);
        if patch.is_empty() {
            return Ok(self.outcome(false, out, Delta::default()));
        }
        let delta = patch.redo.clone();
        self.project = w;
        self.revision += 1;
        if op.undoable() {
            self.history.push(patch, coalesce, now);
        }
        Ok(self.outcome(true, out, delta))
    }

    pub fn undo(&mut self) -> Outcome {
        match self.history.undo() {
            Some(d) => self.step(d),
            None => self.outcome(false, OpOut::default(), Delta::default()),
        }
    }

    pub fn redo(&mut self) -> Outcome {
        match self.history.redo() {
            Some(d) => self.step(d),
            None => self.outcome(false, OpOut::default(), Delta::default()),
        }
    }

    fn step(&mut self, d: Delta) -> Outcome {
        let before = self.project.clone();
        d.apply(&mut self.project);
        // What really changed (objects that are gone are skipped by `apply`).
        let delta = Delta::between(&before, &self.project);
        self.revision += 1;
        self.outcome(true, OpOut::default(), delta)
    }

    /// Replace the project (import). Undo and redo are cleared.
    pub fn replace(&mut self, p: Project) {
        self.project = p;
        self.history.clear();
        self.revision += 1;
    }

    /// Bring the tracks in line with the inputs (not a step). Returns the change.
    pub fn sync_inputs(&mut self, inputs: &[InputInfo]) -> Option<Delta> {
        let before = self.project.clone();
        let p = &mut self.project;
        if !inputs.is_empty() && p.groups.is_empty() {
            let id = p.new_id("g");
            p.groups.push(Group {
                id,
                name: "Gruppe 1".into(),
                color: SWATCHES[0].into(),
                collapsed: false,
            });
        }
        for i in inputs {
            match p.tracks.iter().position(|t| t.id == i.key) {
                Some(pos) => {
                    let old_format = p.tracks[pos].format.clone();
                    if let Some(f) = i.format.as_ref().filter(|f| **f != old_format) {
                        // Clips keep the format they were recorded in.
                        for c in p.clips.values_mut().filter(|c| c.track_id == i.key) {
                            let rec = c.fmt.clone().unwrap_or_else(|| old_format.clone());
                            c.fmt = (rec != *f).then_some(rec);
                        }
                        let t = &mut p.tracks[pos];
                        t.format = f.clone();
                        if f == "mono" {
                            t.expanded = false;
                        }
                    }
                    let t = &mut p.tracks[pos];
                    t.name = i.name.clone();
                    t.nmos_id = i.nmos_id.clone();
                }
                None => {
                    let gid = p.groups[0].id.clone();
                    p.tracks.push(Track {
                        id: i.key.clone(),
                        name: i.name.clone(),
                        format: i.format.clone().unwrap_or_else(|| "mono".into()),
                        nmos_id: i.nmos_id.clone(),
                        group_id: gid,
                        color: None,
                        mute: false,
                        solo: false,
                        expanded: false,
                        folded: false,
                        height: None,
                    });
                }
            }
        }
        // A track of a removed input stays while it has clips.
        let keys: std::collections::HashSet<&str> = inputs.iter().map(|i| i.key.as_str()).collect();
        let used: std::collections::HashSet<String> =
            p.clips.values().map(|c| c.track_id.clone()).collect();
        p.tracks
            .retain(|t| keys.contains(t.id.as_str()) || used.contains(&t.id));
        self.finish_system(before)
    }

    fn finish_system(&mut self, before: Project) -> Option<Delta> {
        let delta = Delta::between(&before, &self.project);
        if delta.is_empty() {
            return None;
        }
        self.revision += 1;
        Some(delta)
    }

    /// Put the clips of a finished take on the timeline (not a step); the clips it
    /// overwrites are cut out as one undo step (12.7). `None`: nothing to do.
    pub fn place_take(&mut self, take: &TakeJson, now: Instant) -> Option<Delta> {
        if !take.complete
            || take.files.is_empty()
            || self.project.clips.values().any(|c| c.take_id == take.id)
        {
            return None;
        }
        let before = self.project.clone();
        let mut w = before.clone();
        let mut fresh = Vec::new();
        for (slot, channels, ext) in slots(take) {
            let Some(track) = w.track(&slot).cloned() else {
                continue;
            };
            let c = ops::base_clip(
                &mut w,
                &take.id,
                &track,
                channels,
                &ext,
                take.start_index as i64,
            );
            let (a, b) = (c.start, c.end());
            let mids = ops::split_out(&mut w, a, b, &|x: &Clip| x.track_id == slot);
            for m in mids {
                w.clips.remove(&m);
            }
            fresh.push(c);
        }
        if fresh.is_empty() {
            return None;
        }
        let carve = Patch::between(&before, &w);
        for c in fresh {
            w.clips.insert(c.id.clone(), c);
        }
        if !carve.is_empty() {
            self.history.push(carve, None, now);
        }
        self.project = w;
        self.finish_system(before)
    }

    /// A take was deleted from the library: its clips and properties go, also from the undo
    /// steps.
    pub fn forget_take(&mut self, take_id: &str) -> Option<Delta> {
        self.history.forget_take(take_id, &self.project);
        let before = self.project.clone();
        self.project.clips.retain(|_, c| c.take_id != take_id);
        self.project.takes.remove(take_id);
        self.project
            .markers
            .retain(|_, m| m.take_id.as_deref() != Some(take_id));
        self.finish_system(before)
    }
}
