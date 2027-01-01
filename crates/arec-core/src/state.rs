//! Persistent state under `STATE_DIR`: the input slots (`inputs.json`) and the IS-05
//! connections (`connections.json`, platform contract G9).
//!
//! Origin: `write_atomic`, `check_state_dir`, `load_connections` and `save_connections`
//! follow `src/state.rs` of `LeeO86/mxl-audio-mixer` (MIT), adapted for aRec.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File with the active IS-05 connections.
pub const CONNECTIONS_FILE: &str = "connections.json";
/// File with the input slots.
pub const INPUTS_FILE: &str = "inputs.json";

/// Write `bytes` to `path` atomically (temporary file, fsync, rename).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::File::create(&tmp)
        .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
        .map_err(|e| format!("write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("rename to {}: {e}", path.display()))
}

/// Create `STATE_DIR` and prove it is writable, so a read-only mount fails the start
/// instead of losing every change later.
pub fn check_state_dir(dir: &Path) -> Result<(), String> {
    let probe = dir.join(".write-probe");
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&probe, b"ok"))
        .and_then(|()| std::fs::remove_file(&probe))
        .map_err(|e| format!("{} is not writable: {e}", dir.display()))
}

/// Saved connections; a missing or unreadable file gives an empty list.
pub fn load_connections(path: &Path) -> Vec<mxl_nmos::SavedConnection> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save_connections(
    path: &Path,
    connections: &[mxl_nmos::SavedConnection],
) -> Result<(), String> {
    write_atomic(
        path,
        &serde_json::to_vec_pretty(connections).unwrap_or_default(),
    )
}

/// Current format version of `inputs.json`.
pub const INPUTS_VERSION: u32 = 1;

/// One saved input slot. The key is `in-<number>`; it is created once and never reused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedSlot {
    pub number: u32,
    /// Track name: user-given, or taken from the connected sender.
    #[serde(default)]
    pub name: Option<String>,
    /// The name was given by the user: a new connection does not overwrite it.
    #[serde(default)]
    pub name_user_set: bool,
    /// Armed for recording (SPECIFICATION.md 12.5); older files have no such field.
    #[serde(default)]
    pub armed: bool,
    /// Pass-through switch (SPECIFICATION.md 3.4); on unless the file says otherwise.
    #[serde(default = "default_true")]
    pub thru: bool,
}

fn default_true() -> bool {
    true
}

/// The content of `inputs.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedInputs {
    pub version: u32,
    /// The number the next slot gets. Only ever grows, so a key is never reused.
    pub next_number: u32,
    pub slots: Vec<SavedSlot>,
}

impl Default for SavedInputs {
    fn default() -> Self {
        Self {
            version: INPUTS_VERSION,
            next_number: 1,
            slots: Vec::new(),
        }
    }
}

/// Load `inputs.json`. Missing file: empty. An existing file that cannot be read or is
/// from a newer version is an error (it must not be overwritten silently).
pub fn load_inputs(path: &Path) -> Result<SavedInputs, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(SavedInputs::default()),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    let mut saved: SavedInputs =
        serde_json::from_str(&text).map_err(|e| format!("{} is not valid: {e}", path.display()))?;
    if saved.version > INPUTS_VERSION {
        return Err(format!(
            "{} has version {}, this build knows up to {INPUTS_VERSION}",
            path.display(),
            saved.version
        ));
    }
    // A hand-edited file must not make numbers run backwards.
    let max = saved.slots.iter().map(|s| s.number).max().unwrap_or(0);
    saved.next_number = saved.next_number.max(max.saturating_add(1));
    Ok(saved)
}

pub fn save_inputs(path: &Path, inputs: &SavedInputs) -> Result<(), String> {
    write_atomic(path, &serde_json::to_vec_pretty(inputs).unwrap_or_default())
}

/// `STATE_DIR/<file>`.
pub fn path_in(state_dir: &Path, file: &str) -> PathBuf {
    state_dir.join(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mxl_nmos::{ActiveConnection, Role, SavedConnection};
    use uuid::Uuid;

    #[test]
    fn connections_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join(CONNECTIONS_FILE);
        assert!(load_connections(&path).is_empty());
        let saved = vec![SavedConnection {
            role: Role::Receiver,
            key: "in-1".into(),
            active: ActiveConnection {
                master_enable: true,
                peer_id: Some(Uuid::from_u128(1)),
                mxl_domain_id: Some(Uuid::from_u128(2)),
                mxl_flow_id: Some(Uuid::from_u128(3)),
            },
        }];
        save_connections(&path, &saved).unwrap();
        assert_eq!(load_connections(&path), saved);
    }

    #[test]
    fn inputs_round_trip_and_numbers_never_run_backwards() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(INPUTS_FILE);
        assert_eq!(load_inputs(&path).unwrap(), SavedInputs::default());
        let saved = SavedInputs {
            version: 1,
            next_number: 5,
            slots: vec![SavedSlot {
                number: 3,
                name: Some("Kick".into()),
                name_user_set: true,
                armed: true,
                thru: false,
            }],
        };
        save_inputs(&path, &saved).unwrap();
        assert_eq!(load_inputs(&path).unwrap(), saved);
        // next_number below the highest used number is corrected.
        std::fs::write(
            &path,
            r#"{"version":1,"next_number":1,"slots":[{"number":7}]}"#,
        )
        .unwrap();
        let l = load_inputs(&path).unwrap();
        assert_eq!(l.next_number, 8);
        assert!(!l.slots[0].name_user_set && l.slots[0].name.is_none());
        // Files from before milestone 3 have no `armed`: not armed.
        assert!(!l.slots[0].armed);
    }

    #[test]
    fn broken_or_newer_inputs_file_is_an_error_not_an_empty_list() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(INPUTS_FILE);
        std::fs::write(&path, "{").unwrap();
        assert!(load_inputs(&path).is_err());
        std::fs::write(&path, r#"{"version":99,"next_number":1,"slots":[]}"#).unwrap();
        assert!(load_inputs(&path).unwrap_err().contains("version 99"));
    }

    #[test]
    fn state_dir_must_be_writable() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("config");
        check_state_dir(&dir).unwrap();
        assert!(dir.is_dir() && !dir.join(".write-probe").exists());
        let file = root.path().join("file");
        std::fs::write(&file, "").unwrap();
        assert!(check_state_dir(&file).is_err());
    }
}
