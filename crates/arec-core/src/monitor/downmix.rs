//! Stereo downmix for monitoring (SPECIFICATION.md 8.1): ITU-R BS.775 by default, and a
//! preset in the format of the MXL Audio Mixer (AMX): one matrix per pair of formats,
//! `gains_db[output channel][input channel]`, muted cells as the string `"-inf"`.
//!
//! Origin: the preset format, `Db` and the reference matrices are adapted from aPlay
//! (`src/downmix.rs` of `reckja/mxl-audio-player`, MIT, itself derived from the MXL Audio
//! Mixer, MIT, Copyright (c) 2026 Adrian Hilber); the engine coupling is left out and the
//! layouts follow SPECIFICATION.md 2.1 (4.0 Quadro added, `TODO_` for the height order).
//!
//! BS.775 as applied here: centre and surrounds at -3 dB, height channels at -6 dB, LFE
//! left out. Mono and stereo are never downmixed; a preset entry for them is stored but not
//! applied (8.1.2).

use serde::{Deserialize, Serialize};

const K: f32 = std::f32::consts::FRAC_1_SQRT_2;
const H: f32 = 0.5;

/// Channel counts that have a downmix (3.0, 4.0 Quadro, 5.1, 7.1, 5.1.4, 7.1.4).
pub const DOWNMIX_CHANNELS: [usize; 6] = [3, 4, 6, 8, 10, 12];

/// A gain in dB: a number, or the string `"-inf"` for muted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Db(pub f64);

impl Db {
    pub fn linear(self) -> f32 {
        if self.0 == f64::NEG_INFINITY {
            0.0
        } else {
            10f64.powf(self.0 / 20.0) as f32
        }
    }

    fn of(lin: f32) -> Self {
        if lin <= 0.0 {
            Self(f64::NEG_INFINITY)
        } else {
            Self(20.0 * f64::from(lin).log10())
        }
    }
}

impl Serialize for Db {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.0 == f64::NEG_INFINITY {
            s.serialize_str("-inf")
        } else {
            s.serialize_f64(self.0)
        }
    }
}

impl<'de> Deserialize<'de> for Db {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum V {
            N(f64),
            S(String),
        }
        match V::deserialize(d)? {
            V::N(n) => Ok(Self(n)),
            V::S(s) if s.eq_ignore_ascii_case("-inf") => Ok(Self(f64::NEG_INFINITY)),
            V::S(s) => Err(serde::de::Error::custom(format!(
                "gain {s:?}: a number in dB or \"-inf\""
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Matrix {
    pub from: String,
    pub to: String,
    /// `[output channel (to)][input channel (from)]`
    pub gains_db: Vec<Vec<Db>>,
}

/// A downmix preset as the mixer exports it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Downmix {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// Kept for the round trip; the monitor does not normalise.
    #[serde(default)]
    pub normalise: bool,
    #[serde(default = "reference")]
    pub rules: String,
    #[serde(default)]
    pub matrices: Vec<Matrix>,
}

fn reference() -> String {
    "reference".into()
}

/// Channel count of a preset format name (`mono`, `stereo`, `3.0`, `5.1`, `7.1`, `5.1.4`,
/// `7.1.4`). `4.0` (Quadro) is not a preset format (SPECIFICATION.md 8.1, `TODO_`).
pub fn channels_of(format: &str) -> Option<usize> {
    Some(match format {
        "mono" => 1,
        "stereo" => 2,
        "3.0" => 3,
        "5.1" => 6,
        "7.1" => 8,
        "5.1.4" => 10,
        "7.1.4" => 12,
        _ => return None,
    })
}

/// BS.775 gains (linear) of `n` channels into left and right; `None` for a channel count
/// without a defined layout. Orders (2.1): 3.0 `L R C`; 4.0 `L R Ls Rs`; 5.1 `L R C LFE Ls Rs`;
/// 7.1 `L R C LFE Lss Rss Lrs Rrs`; 5.1.4 `L R C LFE Ls Rs Ltf Rtf Ltr Rtr`; 7.1.4
/// `L R C LFE Lss Rss Lrs Rrs Ltf Rtf Ltr Rtr` (the height order is `TODO_` in 2.1; left and
/// right alternate here).
pub fn reference_rows(n: usize) -> Option<(Vec<f32>, Vec<f32>)> {
    let (l, r): (&[f32], &[f32]) = match n {
        1 => (&[1.0], &[1.0]),
        2 => (&[1.0, 0.0], &[0.0, 1.0]),
        3 => (&[1.0, 0.0, K], &[0.0, 1.0, K]),
        4 => (&[1.0, 0.0, K, 0.0], &[0.0, 1.0, 0.0, K]),
        6 => (&[1.0, 0.0, K, 0.0, K, 0.0], &[0.0, 1.0, K, 0.0, 0.0, K]),
        8 => (
            &[1.0, 0.0, K, 0.0, K, 0.0, K, 0.0],
            &[0.0, 1.0, K, 0.0, 0.0, K, 0.0, K],
        ),
        10 => (
            &[1.0, 0.0, K, 0.0, K, 0.0, H, 0.0, H, 0.0],
            &[0.0, 1.0, K, 0.0, 0.0, K, 0.0, H, 0.0, H],
        ),
        12 => (
            &[1.0, 0.0, K, 0.0, K, 0.0, K, 0.0, H, 0.0, H, 0.0],
            &[0.0, 1.0, K, 0.0, 0.0, K, 0.0, K, 0.0, H, 0.0, H],
        ),
        _ => return None,
    };
    Some((l.to_vec(), r.to_vec()))
}

/// The reference preset (what applies where a preset has no matrix).
pub fn defaults() -> Downmix {
    let formats = ["mono", "stereo", "3.0", "5.1", "7.1", "5.1.4", "7.1.4"];
    let matrices = formats
        .iter()
        .filter_map(|f| {
            let (l, r) = reference_rows(channels_of(f)?)?;
            Some(Matrix {
                from: (*f).into(),
                to: "stereo".into(),
                gains_db: vec![
                    l.into_iter().map(Db::of).collect(),
                    r.into_iter().map(Db::of).collect(),
                ],
            })
        })
        .collect();
    Downmix {
        id: "reference".into(),
        name: "Reference (ITU-R BS.775)".into(),
        normalise: false,
        rules: reference(),
        matrices,
    }
}

/// The gains the mixing thread uses: left and right rows per channel count.
#[derive(Debug, Clone, PartialEq)]
pub struct Gains {
    rows: Vec<(usize, Vec<f32>, Vec<f32>)>,
}

impl Gains {
    /// BS.775 only.
    pub fn reference() -> Self {
        Self::from(&defaults())
    }

    /// Left and right gains for a block of `channels` (3 or more). `None`: no downmix is
    /// defined for that many channels.
    pub fn rows(&self, channels: usize) -> Option<(&[f32], &[f32])> {
        self.rows
            .iter()
            .find(|(n, _, _)| *n == channels)
            .map(|(_, l, r)| (l.as_slice(), r.as_slice()))
    }
}

impl From<&Downmix> for Gains {
    /// The reference first, then the matrices of the preset over it.
    fn from(d: &Downmix) -> Self {
        let mut rows: Vec<(usize, Vec<f32>, Vec<f32>)> = DOWNMIX_CHANNELS
            .iter()
            .filter_map(|&n| reference_rows(n).map(|(l, r)| (n, l, r)))
            .collect();
        for m in &d.matrices {
            if m.to != "stereo" {
                continue;
            }
            let Some(n) = channels_of(&m.from).filter(|n| *n >= 3) else {
                continue;
            };
            if m.gains_db.len() != 2 {
                continue;
            }
            let row = |i: usize| m.gains_db[i].iter().map(|g| g.linear()).collect::<Vec<_>>();
            if let Some(slot) = rows.iter_mut().find(|(c, _, _)| *c == n) {
                *slot = (n, row(0), row(1));
            }
        }
        Self { rows }
    }
}

impl Downmix {
    /// Accept a preset, or the mixer's whole settings: `{"presets": [...], "settings":
    /// {"downmix_set": id}}` (the preset with that id, else the first).
    pub fn from_json(v: serde_json::Value) -> Result<Self, String> {
        let preset = match v.get("presets").and_then(|p| p.as_array()) {
            Some(list) => {
                let want = v
                    .pointer("/settings/downmix_set")
                    .and_then(|s| s.as_str())
                    .unwrap_or("");
                list.iter()
                    .find(|p| p.get("id").and_then(|i| i.as_str()) == Some(want))
                    .or_else(|| list.first())
                    .cloned()
                    .ok_or("no preset in the file")?
            }
            None => v,
        };
        let d: Self = serde_json::from_value(preset).map_err(|e| e.to_string())?;
        d.validate()?;
        Ok(d)
    }

    pub fn validate(&self) -> Result<(), String> {
        for m in &self.matrices {
            let from =
                channels_of(&m.from).ok_or_else(|| format!("unknown format {:?}", m.from))?;
            let to = channels_of(&m.to).ok_or_else(|| format!("unknown format {:?}", m.to))?;
            if m.gains_db.len() != to || m.gains_db.iter().any(|r| r.len() != from) {
                return Err(format!(
                    "{} to {}: {to} rows of {from} gains each",
                    m.from, m.to
                ));
            }
            let bad = m
                .gains_db
                .iter()
                .flatten()
                .any(|g| g.0.is_nan() || g.0 == f64::INFINITY || g.0 > 24.0);
            if bad {
                return Err(format!(
                    "{} to {}: gains are -inf or up to +24 dB",
                    m.from, m.to
                ));
            }
        }
        Ok(())
    }

    pub fn gains(&self) -> Gains {
        Gains::from(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AMX: &str = r#"{"id":"parametric","name":"BS.775","normalise":false,"rules":"reference","matrices":[
      {"from":"7.1.4","to":"stereo","gains_db":[
        [0.0,"-inf",-3.0102999566398116,"-inf",-6.0205999132796215,"-inf",-6.0205999132796215,"-inf",-3.0102999566398116,"-inf",-6.0205999132796215,"-inf"],
        ["-inf",0.0,-3.0102999566398116,"-inf","-inf",-6.0205999132796215,"-inf",-6.0205999132796215,"-inf",-3.0102999566398116,"-inf",-6.0205999132796215]]}]}"#;

    fn db(x: f32) -> f32 {
        20.0 * x.log10()
    }

    #[test]
    fn bs775_centre_and_surrounds_are_minus_3_db_and_the_lfe_is_left_out() {
        for n in [3, 4, 6, 8] {
            let (l, r) = reference_rows(n).unwrap();
            assert_eq!(l[0], 1.0);
            assert_eq!(r[1], 1.0);
            assert_eq!(l[1], 0.0);
            assert_eq!(r[0], 0.0);
            // every other channel that reaches an ear is at -3 dB (-3.0103)
            for g in l[2..].iter().chain(&r[2..]).filter(|g| **g != 0.0) {
                assert!((db(*g) + 3.0103).abs() < 1e-3, "{n}: {}", db(*g));
            }
        }
        // 5.1: L R C LFE Ls Rs. Centre to both, surrounds to their side, LFE nowhere.
        let (l, r) = reference_rows(6).unwrap();
        assert_eq!(l, vec![1.0, 0.0, K, 0.0, K, 0.0]);
        assert_eq!(r, vec![0.0, 1.0, K, 0.0, 0.0, K]);
        assert_eq!((l[3], r[3]), (0.0, 0.0), "LFE");
        // 3.0 and 4.0 Quadro
        assert_eq!(reference_rows(3).unwrap().0, vec![1.0, 0.0, K]);
        let (l, r) = reference_rows(4).unwrap();
        assert_eq!(l, vec![1.0, 0.0, K, 0.0]);
        assert_eq!(r, vec![0.0, 1.0, 0.0, K]);
    }

    #[test]
    fn heights_are_minus_6_db_and_the_lfe_is_left_out_in_the_immersive_formats() {
        // 7.1.4: L R C LFE Lss Rss Lrs Rrs Ltf Rtf Ltr Rtr
        let (l, r) = reference_rows(12).unwrap();
        assert_eq!((l[3], r[3]), (0.0, 0.0), "LFE");
        for i in [8, 10] {
            assert!((db(l[i]) + 6.0206).abs() < 1e-3, "left heights");
            assert_eq!(r[i], 0.0);
        }
        for i in [9, 11] {
            assert!((db(r[i]) + 6.0206).abs() < 1e-3, "right heights");
            assert_eq!(l[i], 0.0);
        }
        for i in [4, 6] {
            assert!((db(l[i]) + 3.0103).abs() < 1e-3, "side and rear surrounds");
        }
        // 5.1.4: L R C LFE Ls Rs Ltf Rtf Ltr Rtr
        let (l, r) = reference_rows(10).unwrap();
        assert_eq!((l[3], r[3]), (0.0, 0.0));
        assert_eq!((l[6], l[8], r[7], r[9]), (H, H, H, H));
        assert_eq!((l[7], l[9], r[6], r[8]), (0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn channel_counts_without_a_layout_have_no_downmix() {
        assert!(reference_rows(5).is_none());
        assert!(reference_rows(16).is_none());
        let g = Gains::reference();
        assert!(g.rows(5).is_none());
        assert!(g.rows(2).is_none(), "stereo is not downmixed");
        assert!(g.rows(1).is_none(), "mono is not downmixed");
        let (l, r) = g.rows(6).unwrap();
        assert_eq!((l.len(), r.len()), (6, 6));
    }

    #[test]
    fn the_defaults_are_valid_and_round_trip() {
        let d = defaults();
        d.validate().unwrap();
        assert_eq!(d.matrices.len(), 7, "mono stereo 3.0 5.1 7.1 5.1.4 7.1.4");
        let back: Downmix = serde_json::from_str(&serde_json::to_string(&d).unwrap()).unwrap();
        assert_eq!(back.matrices.len(), d.matrices.len());
        assert_eq!(back.matrices[0].gains_db[0][0].linear(), 1.0);
        // the reference preset applied as a preset is the reference
        assert_eq!(d.gains(), Gains::reference());
    }

    #[test]
    fn a_preset_of_the_mixer_loads_and_its_gains_are_linear() {
        let d = Downmix::from_json(serde_json::from_str(AMX).unwrap()).unwrap();
        assert_eq!((d.id.as_str(), d.matrices.len()), ("parametric", 1));
        let g = &d.matrices[0].gains_db[0];
        assert_eq!(g[1].linear(), 0.0, "-inf is silent");
        assert!((g[2].linear() - K).abs() < 1e-6);
        assert!((g[4].linear() - 0.5).abs() < 1e-6);
        let whole = serde_json::json!({"presets":[{"id":"a","name":"A"},serde_json::from_str::<serde_json::Value>(AMX).unwrap()],"settings":{"downmix_set":"parametric"}});
        assert_eq!(Downmix::from_json(whole).unwrap().id, "parametric");
    }

    #[test]
    fn a_preset_replaces_only_its_own_matrices() {
        let d = Downmix::from_json(serde_json::from_str(AMX).unwrap()).unwrap();
        let g = d.gains();
        // 7.1.4 is from the preset: surrounds at -6 dB instead of the reference -3 dB
        let (l, _) = g.rows(12).unwrap();
        assert!((l[4] - 0.5).abs() < 1e-6);
        // 5.1 stays BS.775
        let (l, _) = g.rows(6).unwrap();
        assert!((l[4] - K).abs() < 1e-6);
    }

    #[test]
    fn mono_and_stereo_entries_are_stored_but_not_applied() {
        let mut d = defaults();
        let m = d.matrices.iter_mut().find(|m| m.from == "stereo").unwrap();
        m.gains_db[0][0] = Db(-6.0);
        d.validate().unwrap();
        assert_eq!(d.gains(), Gains::reference());
    }

    #[test]
    fn an_edited_preset_survives_export_and_import_unchanged() {
        let mut d = defaults();
        d.id = "mine".into();
        d.name = "Mine".into();
        let m = d.matrices.iter_mut().find(|m| m.from == "5.1").unwrap();
        m.gains_db[0][3] = Db(-6.0);
        m.gains_db[1][2] = Db(f64::NEG_INFINITY);
        let text = serde_json::to_string_pretty(&d).unwrap();
        assert!(text.contains("\"-inf\""), "muted cells are the string -inf");
        let back = Downmix::from_json(serde_json::from_str(&text).unwrap()).unwrap();
        assert_eq!(back, d);
        let (l, r) = d.gains().rows(6).unwrap().clone_rows();
        assert!(
            (l[3] - 0.501_187).abs() < 1e-5,
            "LFE into the left ear at -6 dB"
        );
        assert_eq!(r[2], 0.0);
    }

    #[test]
    fn gains_that_are_too_loud_or_not_numbers_are_refused() {
        let bad = |g: &str| {
            let s = format!(
                r#"{{"matrices":[{{"from":"mono","to":"stereo","gains_db":[[{g}],[0]]}}]}}"#
            );
            Downmix::from_json(serde_json::from_str(&s).unwrap()).is_err()
        };
        assert!(bad("24.5"));
        assert!(bad("\"inf\""));
        assert!(bad("\"loud\""));
        assert!(!bad("24"));
        assert!(!bad("\"-INF\""));
    }

    #[test]
    fn wrong_presets_are_refused() {
        let bad = |s: &str| Downmix::from_json(serde_json::from_str(s).unwrap()).is_err();
        assert!(bad(
            r#"{"matrices":[{"from":"9.9","to":"stereo","gains_db":[[0],[0]]}]}"#
        ));
        assert!(bad(
            r#"{"matrices":[{"from":"4.0","to":"stereo","gains_db":[[0,0,0,0],[0,0,0,0]]}]}"#
        ));
        assert!(bad(
            r#"{"matrices":[{"from":"5.1","to":"stereo","gains_db":[[0],[0]]}]}"#
        ));
        assert!(bad(
            r#"{"matrices":[{"from":"mono","to":"stereo","gains_db":[["x"],[0]]}]}"#
        ));
        assert!(bad(r#"{"presets":[]}"#));
    }

    /// Test helper: owned copies of the two rows.
    trait CloneRows {
        fn clone_rows(self) -> (Vec<f32>, Vec<f32>);
    }

    impl CloneRows for (&[f32], &[f32]) {
        fn clone_rows(self) -> (Vec<f32>, Vec<f32>) {
            (self.0.to_vec(), self.1.to_vec())
        }
    }
}
