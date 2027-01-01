//! Ring recording in the service (SPECIFICATION.md 3.1): the setting, its persistence in
//! `STATE_DIR/ring.json` and the views the API shows. The segments and the deleting are in
//! [`crate::engine::window`].

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::engine::window::{self, RingSpec, RingStatus, BYTES_PER_FRAME};
use crate::engine::SAMPLE_RATE;

/// File with the setting, in `STATE_DIR`.
pub const RING_FILE: &str = "ring.json";
/// Format version of `ring.json`.
pub const RING_VERSION: u32 = 1;
/// Limits of the numbers (proposal, SPECIFICATION.md 3.1): one year, one petabyte.
pub const MAX_MINUTES: u64 = 525_600;
pub const MAX_GB: u64 = 1_000_000;

/// What the limit is measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RingBy {
    Time,
    Size,
}

/// The ring recording setting, as in the prototype (`on`, `by`, `minutes`, `gb`, `protect`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RingSettings {
    pub on: bool,
    pub by: RingBy,
    pub minutes: u64,
    /// 1 GB = 10^9 bytes.
    pub gb: u64,
    pub protect: bool,
}

impl Default for RingSettings {
    fn default() -> Self {
        Self {
            on: false,
            by: RingBy::Time,
            minutes: 240,
            gb: 100,
            protect: true,
        }
    }
}

/// A partial change (`PUT /api/v1/ring`): absent fields stay.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RingPatch {
    pub on: Option<bool>,
    pub by: Option<RingBy>,
    pub minutes: Option<u64>,
    pub gb: Option<u64>,
    pub protect: Option<bool>,
}

impl RingSettings {
    /// Apply `p`; `Err` names the invalid field.
    pub fn apply(&self, p: &RingPatch) -> Result<Self, String> {
        let mut s = *self;
        if let Some(v) = p.on {
            s.on = v;
        }
        if let Some(v) = p.by {
            s.by = v;
        }
        if let Some(v) = p.minutes {
            s.minutes = v;
        }
        if let Some(v) = p.gb {
            s.gb = v;
        }
        if let Some(v) = p.protect {
            s.protect = v;
        }
        s.validate()?;
        Ok(s)
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(1..=MAX_MINUTES).contains(&self.minutes) {
            return Err(format!("minutes must be 1 to {MAX_MINUTES}"));
        }
        if !(1..=MAX_GB).contains(&self.gb) {
            return Err(format!("gb must be 1 to {MAX_GB}"));
        }
        Ok(())
    }

    pub fn limit_frames(&self) -> u64 {
        self.minutes * 60 * u64::from(SAMPLE_RATE)
    }

    pub fn limit_bytes(&self) -> u64 {
        self.gb * 1_000_000_000
    }

    /// The rules for a take that starts now, `None` when ring recording is off.
    pub fn spec(&self) -> Option<RingSpec> {
        self.on.then(|| match self.by {
            RingBy::Time => RingSpec::time(self.limit_frames(), self.protect),
            RingBy::Size => RingSpec::size(self.limit_bytes(), self.protect),
        })
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    #[serde(flatten)]
    settings: RingSettings,
}

/// Load `ring.json`. A missing file gives the defaults; a file that cannot be read or is
/// invalid is an error (the caller logs it and starts with the defaults).
pub fn load(path: &Path) -> Result<RingSettings, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(RingSettings::default()),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    let saved: Saved =
        serde_json::from_str(&text).map_err(|e| format!("{} is not valid: {e}", path.display()))?;
    if saved.version > RING_VERSION {
        return Err(format!(
            "{} has version {}, this build knows up to {RING_VERSION}",
            path.display(),
            saved.version
        ));
    }
    saved
        .settings
        .validate()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(saved.settings)
}

pub fn save(path: &Path, s: &RingSettings) -> Result<(), String> {
    let saved = Saved {
        version: RING_VERSION,
        settings: *s,
    };
    crate::state::write_atomic(path, &serde_json::to_vec_pretty(&saved).unwrap_or_default())
}

/// What `GET /api/v1/ring` and the WebSocket show of a ring take and the window.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RingStatusJson {
    /// A ring take is running.
    pub active: bool,
    pub take_id: Option<String>,
    pub segment_frames: u64,
    pub segments: u64,
    pub window_frames: u64,
    pub window_bytes: u64,
    pub pruned_segments: u64,
    pub pruned_takes: u64,
    /// The window is over the limit and nothing deletable is left.
    pub limit_exceeded: bool,
    /// The limit in both units; the unit that is not the setting is derived from the
    /// data rate (`null` without armed, connected channels).
    pub limit_frames: Option<u64>,
    pub limit_bytes: Option<u64>,
    /// Armed, connected channels x 48000 x 4 bytes.
    pub rate_bytes_per_second: u64,
    /// Frames that fit on the free space at this rate (`null` when unknown).
    pub recordable_frames: Option<u64>,
    pub free_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RingJson {
    pub config: RingSettings,
    pub status: RingStatusJson,
}

/// Build the view. `armed_channels`: channels of armed, connected inputs.
pub fn view(
    cfg: &RingSettings,
    st: &RingStatus,
    armed_channels: u64,
    free_bytes: Option<u64>,
) -> RingJson {
    let rate = window::data_rate(armed_channels as usize);
    let per_frame = BYTES_PER_FRAME * armed_channels;
    let (limit_frames, limit_bytes) = match cfg.by {
        RingBy::Time => (
            Some(cfg.limit_frames()),
            (per_frame > 0).then(|| cfg.limit_frames() * per_frame),
        ),
        RingBy::Size => (
            (per_frame > 0).then(|| cfg.limit_bytes() / per_frame),
            Some(cfg.limit_bytes()),
        ),
    };
    RingJson {
        config: *cfg,
        status: RingStatusJson {
            active: st.active,
            take_id: st.take.clone(),
            segment_frames: st.segment_frames,
            segments: st.segments,
            window_frames: st.window_frames,
            window_bytes: st.window_bytes,
            pruned_segments: st.pruned_segments,
            pruned_takes: st.pruned_takes,
            limit_exceeded: st.limit_exceeded,
            limit_frames,
            limit_bytes,
            rate_bytes_per_second: rate,
            recordable_frames: (per_frame > 0)
                .then(|| free_bytes.map(|f| f / per_frame))
                .flatten(),
            free_bytes,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_prototype() {
        let d = RingSettings::default();
        assert_eq!(
            (d.on, d.by, d.minutes, d.gb, d.protect),
            (false, RingBy::Time, 240, 100, true)
        );
        assert!(d.spec().is_none());
        let v = serde_json::to_value(d).unwrap();
        assert_eq!(v["by"], "time");
        assert_eq!(v["minutes"], 240);
    }

    #[test]
    fn a_patch_changes_only_what_it_names_and_is_checked() {
        let d = RingSettings::default();
        let s = d
            .apply(&RingPatch {
                on: Some(true),
                by: Some(RingBy::Size),
                gb: Some(5),
                ..Default::default()
            })
            .unwrap();
        assert!(s.on && s.by == RingBy::Size && s.gb == 5 && s.minutes == 240 && s.protect);
        assert!(d
            .apply(&RingPatch {
                minutes: Some(0),
                ..Default::default()
            })
            .is_err());
        assert!(d
            .apply(&RingPatch {
                gb: Some(0),
                ..Default::default()
            })
            .is_err());
        assert!(d
            .apply(&RingPatch {
                minutes: Some(MAX_MINUTES + 1),
                ..Default::default()
            })
            .is_err());
    }

    #[test]
    fn the_spec_follows_the_unit() {
        let s = RingSettings {
            on: true,
            minutes: 2,
            ..Default::default()
        };
        let spec = s.spec().unwrap();
        assert_eq!(spec.limit, window::Limit::Frames(2 * 60 * 48_000));
        assert!(spec.protect);
        let s = RingSettings {
            on: true,
            by: RingBy::Size,
            gb: 3,
            protect: false,
            ..Default::default()
        };
        let spec = s.spec().unwrap();
        assert_eq!(spec.limit, window::Limit::Bytes(3_000_000_000));
        assert!(!spec.protect);
    }

    #[test]
    fn the_file_round_trips_and_bad_files_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join(RING_FILE);
        assert_eq!(load(&p).unwrap(), RingSettings::default());
        let s = RingSettings {
            on: true,
            minutes: 7,
            ..Default::default()
        };
        save(&p, &s).unwrap();
        assert_eq!(load(&p).unwrap(), s);
        std::fs::write(&p, "{").unwrap();
        assert!(load(&p).is_err());
        std::fs::write(
            &p,
            r#"{"version":9,"on":false,"by":"time","minutes":1,"gb":1,"protect":true}"#,
        )
        .unwrap();
        assert!(load(&p).unwrap_err().contains("version 9"));
        std::fs::write(
            &p,
            r#"{"version":1,"on":false,"by":"time","minutes":0,"gb":1,"protect":true}"#,
        )
        .unwrap();
        assert!(load(&p).is_err());
    }

    #[test]
    fn the_other_unit_is_derived_from_the_armed_channels() {
        let st = RingStatus::default();
        // 2 channels: 384000 bytes/s. 240 min = 14400 s = 5.5296 GB.
        let v = view(&RingSettings::default(), &st, 2, Some(384_000 * 100));
        assert_eq!(v.status.rate_bytes_per_second, 384_000);
        assert_eq!(v.status.limit_frames, Some(240 * 60 * 48_000));
        assert_eq!(v.status.limit_bytes, Some(240 * 60 * 384_000));
        assert_eq!(v.status.recordable_frames, Some(100 * 48_000));
        let size = RingSettings {
            by: RingBy::Size,
            gb: 1,
            ..Default::default()
        };
        let v = view(&size, &st, 2, None);
        assert_eq!(v.status.limit_bytes, Some(1_000_000_000));
        assert_eq!(v.status.limit_frames, Some(1_000_000_000 / 8));
        assert_eq!(v.status.recordable_frames, None);
        let none = view(&size, &st, 0, Some(10));
        assert_eq!(none.status.limit_frames, None);
        assert_eq!(none.status.rate_bytes_per_second, 0);
    }
}
