//! The take library: `LIBRARY_DIR/<take-id>/take.json` (written by the engine) as the
//! API shows it (SPECIFICATION.md 12.2, `take`), and final deletion (5.2).

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use crate::engine::TakeId;

/// One file of a take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeFileJson {
    pub slot: String,
    pub channel: u64,
    pub part: u64,
    pub file: String,
    pub start_index: u64,
    pub frames: u64,
}

/// A take as the API shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeJson {
    pub id: String,
    pub name: String,
    pub created_unix: u64,
    pub complete: bool,
    pub start_index: u64,
    pub sample_rate: u64,
    pub file_format: String,
    /// Longest channel in frames (parts added up); `None` while the take is not complete.
    pub duration_frames: Option<u64>,
    /// Recorded as a ring take (SPECIFICATION.md 3.1): its oldest segments may be deleted.
    pub ring: bool,
    /// Take status "good" (5.1, take level); protects ring segments when `protect` is on.
    pub good: bool,
    /// Completed after a crash (ring takes only).
    pub recovered: bool,
    pub files: Vec<TakeFileJson>,
}

/// Parse the content of a `take.json`. `None` when it is not a take manifest.
pub fn parse_manifest(text: &str) -> Option<TakeJson> {
    let v: Value = serde_json::from_str(text).ok()?;
    let id = v["id"].as_str()?.to_string();
    let complete = v["complete"].as_bool().unwrap_or(false);
    let files: Vec<TakeFileJson> = v["files"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|f| {
                    Some(TakeFileJson {
                        slot: f["slot"].as_str()?.to_string(),
                        channel: f["channel"].as_u64()?,
                        part: f["part"].as_u64().unwrap_or(1),
                        file: f["file"].as_str()?.to_string(),
                        start_index: f["start_index"].as_u64().unwrap_or(0),
                        frames: f["frames"].as_u64().unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let duration_frames = (complete && !files.is_empty()).then(|| {
        let mut per_channel: BTreeMap<(&str, u64), u64> = BTreeMap::new();
        for f in &files {
            *per_channel.entry((f.slot.as_str(), f.channel)).or_default() += f.frames;
        }
        per_channel.values().copied().max().unwrap_or(0)
    });
    Some(TakeJson {
        id,
        name: v["name"].as_str().unwrap_or_default().to_string(),
        created_unix: v["created_unix"].as_u64().unwrap_or(0),
        complete,
        start_index: v["start_index"].as_u64().unwrap_or(0),
        sample_rate: v["sample_rate"].as_u64().unwrap_or(48_000),
        file_format: v["file_format"].as_str().unwrap_or_default().to_string(),
        duration_frames,
        ring: v["ring"].as_bool().unwrap_or(false),
        good: v["good"].as_bool().unwrap_or(false),
        recovered: v["recovered"].as_bool().unwrap_or(false),
        files,
    })
}

/// One take by id. `None` for an invalid id, a missing directory or an unreadable manifest.
pub fn read(library_dir: &Path, id: &str) -> Option<TakeJson> {
    TakeId::new(id).ok()?;
    let text = std::fs::read_to_string(library_dir.join(id).join("take.json")).ok()?;
    let take = parse_manifest(&text)?;
    // The directory name is the identity; a manifest that says otherwise is not trusted.
    (take.id == id).then_some(take)
}

/// All takes, oldest first (by creation time, then id). Directories without a valid
/// manifest are skipped.
pub fn list(library_dir: &Path) -> Vec<TakeJson> {
    let mut takes: Vec<TakeJson> = std::fs::read_dir(library_dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_dir())
                .filter_map(|e| read(library_dir, e.file_name().to_str()?))
                .collect()
        })
        .unwrap_or_default();
    takes.sort_by(|a, b| (a.created_unix, &a.id).cmp(&(b.created_unix, &b.id)));
    takes
}

/// Set the take status "good" (take level, 5.1). `Ok(false)`: there is no such take.
pub fn set_good(library_dir: &Path, id: &str, good: bool) -> std::io::Result<bool> {
    if read(library_dir, id).is_none() {
        return Ok(false);
    }
    crate::engine::window::update_manifest(&library_dir.join(id), |m| m["good"] = good.into())?;
    Ok(true)
}

/// Delete a take for good (no trash). `Ok(false)`: there is no such take. Only a
/// directory with a valid manifest is removed, never anything else in the library.
pub fn delete(library_dir: &Path, id: &str) -> std::io::Result<bool> {
    if read(library_dir, id).is_none() {
        return Ok(false);
    }
    std::fs::remove_dir_all(library_dir.join(id))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_take(root: &Path, id: &str, created: u64, complete: bool) {
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let files = if complete {
            serde_json::json!([
                {"slot":"in-1","channel":1,"part":1,"file":"in-1_01.wav","start_index":100,"frames":4000},
                {"slot":"in-1","channel":1,"part":2,"file":"in-1_01_p2.wav","start_index":4100,"frames":1000},
                {"slot":"in-2","channel":1,"part":1,"file":"in-2_01.wav","start_index":100,"frames":4500}
            ])
        } else {
            serde_json::json!([])
        };
        let body = serde_json::json!({
            "format_version": 1, "id": id, "name": format!("Name {id}"),
            "sample_rate": 48000, "file_format": "wav-float32-mono",
            "start_index": 100, "created_unix": created, "complete": complete, "files": files,
        });
        std::fs::write(dir.join("take.json"), body.to_string()).unwrap();
        std::fs::write(dir.join("in-1_01.wav"), b"x").unwrap();
    }

    #[test]
    fn a_manifest_becomes_a_take_with_its_duration() {
        let dir = tempfile::tempdir().unwrap();
        write_take(dir.path(), "a", 10, true);
        let t = read(dir.path(), "a").unwrap();
        assert_eq!((t.id.as_str(), t.name.as_str()), ("a", "Name a"));
        assert!(t.complete);
        // Parts add up per channel (4000 + 1000); the longest channel counts.
        assert_eq!(t.duration_frames, Some(5000));
        assert_eq!(t.files.len(), 3);
        assert_eq!(t.files[1].part, 2);
        let json = serde_json::to_value(&t).unwrap();
        assert_eq!(json["createdUnix"], 10);
        assert_eq!(json["files"][0]["startIndex"], 100);
    }

    #[test]
    fn a_take_that_did_not_finish_has_no_duration() {
        let dir = tempfile::tempdir().unwrap();
        write_take(dir.path(), "a", 10, false);
        let t = read(dir.path(), "a").unwrap();
        assert!(!t.complete);
        assert_eq!(t.duration_frames, None);
        assert!(t.files.is_empty());
    }

    #[test]
    fn the_list_is_oldest_first_and_skips_what_is_not_a_take() {
        let dir = tempfile::tempdir().unwrap();
        write_take(dir.path(), "b", 20, true);
        write_take(dir.path(), "a", 30, true);
        write_take(dir.path(), "c", 20, true);
        std::fs::create_dir_all(dir.path().join("empty")).unwrap();
        std::fs::create_dir_all(dir.path().join("broken")).unwrap();
        std::fs::write(dir.path().join("broken").join("take.json"), "{").unwrap();
        std::fs::write(dir.path().join("file.txt"), "x").unwrap();
        // A manifest that names another id is not trusted.
        write_take(dir.path(), "liar", 1, true);
        std::fs::rename(dir.path().join("liar"), dir.path().join("other")).unwrap();
        let ids: Vec<String> = list(dir.path()).into_iter().map(|t| t.id).collect();
        assert_eq!(ids, ["b", "c", "a"]);
        assert!(list(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn invalid_ids_never_leave_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("lib");
        write_take(&lib, "a", 1, true);
        write_take(dir.path(), "outside", 1, true);
        for bad in ["..", "../outside", "a/../../outside", "", "a b"] {
            assert!(read(&lib, bad).is_none(), "{bad}");
            assert!(!delete(&lib, bad).unwrap(), "{bad}");
        }
        assert!(dir.path().join("outside").join("take.json").exists());
    }

    #[test]
    fn good_is_kept_in_the_manifest() {
        let dir = tempfile::tempdir().unwrap();
        write_take(dir.path(), "a", 1, true);
        assert!(!read(dir.path(), "a").unwrap().good);
        assert!(set_good(dir.path(), "a", true).unwrap());
        let t = read(dir.path(), "a").unwrap();
        assert!(t.good && !t.ring);
        assert_eq!(t.files.len(), 3, "the rest of the manifest is kept");
        assert!(!set_good(dir.path(), "missing", true).unwrap());
        assert!(!set_good(dir.path(), "..", true).unwrap());
    }

    #[test]
    fn delete_is_final_and_only_for_takes() {
        let dir = tempfile::tempdir().unwrap();
        write_take(dir.path(), "a", 1, true);
        std::fs::create_dir_all(dir.path().join("notes")).unwrap();
        assert!(delete(dir.path(), "a").unwrap());
        assert!(!dir.path().join("a").exists());
        assert!(!delete(dir.path(), "a").unwrap());
        // A directory without a manifest is not touched.
        assert!(!delete(dir.path(), "notes").unwrap());
        assert!(dir.path().join("notes").exists());
    }
}
