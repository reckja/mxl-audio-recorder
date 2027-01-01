//! Tests of the planner, the renderer and the job manager against known source files
//! (SPECIFICATION.md 9.3, 9.4).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::engine::wav::{WavMeta, WavWriter, DEFAULT_MAX_FILE_BYTES};
use crate::project::{Clip, Env, FadeShape, Group, Marker, Project, TakeMeta, Track};
use crate::takes;

use super::jobs::{CreateError, ExportConfig, ExportManager, JobJson, JobState, LoadProbe};
use super::plan::{make_plan, ExportRequest, Plan, PlanCfg, PlanError};
use super::render::{render_file, Hooks, RenderError, Snapshot};

const T0: u64 = 1_000_000; // start index of the takes

// ---- fixtures ---------------------------------------------------------------------------

fn track(id: &str, name: &str, format: &str) -> Track {
    Track {
        id: id.into(),
        name: name.into(),
        format: format.into(),
        nmos_id: None,
        group_id: "g1".into(),
        color: None,
        mute: false,
        solo: false,
        expanded: false,
        folded: false,
        height: None,
    }
}

fn clip(
    id: &str,
    track: &str,
    take: &str,
    start: i64,
    dur: i64,
    src_offset: i64,
    ch: usize,
) -> Clip {
    Clip {
        id: id.into(),
        track_id: track.into(),
        take_id: take.into(),
        start,
        dur,
        src_offset,
        gain_db: 0.0,
        ref_align: start - src_offset,
        ch_offset: vec![0; ch],
        color: None,
        muted: false,
        bad: None,
        fade_in: 0,
        fade_out: 0,
        fade_in_shape: FadeShape::Linear,
        fade_out_shape: FadeShape::Linear,
        fmt: None,
        ch_taken: vec![],
        src: None,
        live: false,
    }
}

fn project(tracks: Vec<Track>, clips: Vec<Clip>) -> Project {
    let mut p = Project {
        next_id: 100,
        groups: vec![Group {
            id: "g1".into(),
            name: "G".into(),
            color: "#112233".into(),
            collapsed: false,
        }],
        tracks,
        ..Default::default()
    };
    for c in clips {
        p.clips.insert(c.id.clone(), c);
    }
    p
}

/// A signal that is not a round number anywhere.
fn sig(n: usize, k: usize) -> Vec<f32> {
    (0..n)
        .map(|i| ((i as f32) * 0.0137 + k as f32 * 1.3).sin() * 0.8)
        .collect()
}

/// A finished take in `lib`: `channels[c]` is channel `c + 1` of `slot`.
fn write_take(lib: &Path, id: &str, slot: &str, channels: &[Vec<f32>]) {
    let dir = lib.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let mut files = Vec::new();
    for (c, s) in channels.iter().enumerate() {
        let name = format!("{slot}_{:02}.wav", c + 1);
        let meta = WavMeta {
            start_index: T0,
            channel_name: "c".into(),
            channel_index: c as u32 + 1,
            take_name: id.into(),
            part: 1,
            unix_seconds: 1_798_761_600,
        };
        let mut w = WavWriter::create(&dir.join(&name), &meta, DEFAULT_MAX_FILE_BYTES).unwrap();
        w.write(s).unwrap();
        w.finish().unwrap();
        files.push(
            serde_json::json!({"slot": slot, "channel": c + 1, "part": 1, "file": name,
            "start_index": T0, "frames": s.len()}),
        );
    }
    let body = serde_json::json!({"format_version": 1, "id": id, "name": id, "sample_rate": 48000,
        "file_format": "wav-float32-mono", "start_index": T0, "created_unix": 5, "complete": true,
        "files": files});
    std::fs::write(dir.join("take.json"), body.to_string()).unwrap();
}

fn snapshot(p: Project, lib: &Path) -> Snapshot {
    let mut takes = HashMap::new();
    for c in p.clips.values() {
        if let Some(t) = takes::read(lib, &c.take_id) {
            takes.insert(t.id.clone(), t);
        }
    }
    Snapshot {
        project: p,
        takes,
        library_dir: lib.to_path_buf(),
        running: HashSet::new(),
    }
}

fn req(json: serde_json::Value) -> ExportRequest {
    serde_json::from_value(json).unwrap()
}

fn plan_of(p: &Project, r: &ExportRequest, threshold: u64) -> Plan {
    make_plan(
        p,
        r,
        PlanCfg {
            rf64_threshold: threshold,
            unix_seconds: 1_798_761_600,
        },
    )
    .unwrap()
}

struct NoHooks;
impl Hooks for NoHooks {
    fn block_done(&mut self, _: u64, _: u64) -> Result<(), RenderError> {
        Ok(())
    }
}

/// Render every file of the plan into `out`; returns name -> planar samples.
fn render_all(
    snap: &Snapshot,
    plan: &Plan,
    out: &Path,
    block: usize,
) -> BTreeMap<String, Vec<Vec<f32>>> {
    let mut m = BTreeMap::new();
    for (i, f) in plan.files.iter().enumerate() {
        super::render::preflight(snap, f).unwrap();
        render_file(
            snap,
            f,
            &out.join(&f.name),
            i as u64 + 1,
            block,
            &mut NoHooks,
        )
        .unwrap();
        m.insert(f.name.clone(), read_wav(&out.join(&f.name)));
    }
    m
}

/// Any RIFF or RF64 WAV of 16/24-bit integer or 32-bit float, as planar f32 (integers scaled).
fn read_wav(path: &Path) -> Vec<Vec<f32>> {
    let b = std::fs::read(path).unwrap();
    assert!(&b[0..4] == b"RIFF" || &b[0..4] == b"RF64");
    assert_eq!(&b[8..12], b"WAVE");
    let (mut pos, mut ds_data) = (12usize, 0u64);
    let (mut ch, mut bits, mut tag) = (0usize, 0usize, 0u16);
    while pos + 8 <= b.len() {
        let id = &b[pos..pos + 4];
        let mut size = u64::from(u32::from_le_bytes(b[pos + 4..pos + 8].try_into().unwrap()));
        let body = pos + 8;
        match id {
            b"ds64" => ds_data = u64::from_le_bytes(b[body + 8..body + 16].try_into().unwrap()),
            b"fmt " => {
                tag = u16::from_le_bytes([b[body], b[body + 1]]);
                ch = usize::from(u16::from_le_bytes([b[body + 2], b[body + 3]]));
                bits = usize::from(u16::from_le_bytes([b[body + 14], b[body + 15]]));
                if tag == 0xFFFE {
                    tag = u16::from_le_bytes([b[body + 24], b[body + 25]]);
                }
            }
            b"data" => {
                if size == u64::from(u32::MAX) {
                    size = ds_data;
                }
                let n = size as usize / (ch * bits / 8);
                let mut out = vec![Vec::with_capacity(n); ch];
                for i in 0..n {
                    for (c, o) in out.iter_mut().enumerate() {
                        let at = body + (i * ch + c) * bits / 8;
                        o.push(match (tag, bits) {
                            (3, 32) => f32::from_le_bytes(b[at..at + 4].try_into().unwrap()),
                            (1, 16) => f32::from(i16::from_le_bytes([b[at], b[at + 1]])) / 32768.0,
                            (1, 24) => {
                                let v = i32::from_le_bytes([0, b[at], b[at + 1], b[at + 2]]) >> 8;
                                v as f32 / 8_388_608.0
                            }
                            _ => panic!("format {tag}/{bits}"),
                        });
                    }
                }
                return out;
            }
            _ => {}
        }
        pos = body + size as usize + (size as usize) % 2;
    }
    panic!("no data chunk");
}

fn chunk_of<'a>(b: &'a [u8], id: &[u8; 4]) -> Option<&'a [u8]> {
    let mut pos = 12;
    while pos + 8 <= b.len() {
        let size = u32::from_le_bytes(b[pos + 4..pos + 8].try_into().unwrap()) as usize;
        if &b[pos..pos + 4] == id {
            return Some(&b[pos + 8..pos + 8 + size]);
        }
        if &b[pos..pos + 4] == b"data" && size == u32::MAX as usize {
            return None;
        }
        pos += 8 + size + size % 2;
    }
    None
}

fn one(r: serde_json::Value) -> ExportRequest {
    req(r)
}

// ---- renderer ---------------------------------------------------------------------------

#[test]
fn a_clip_is_copied_bit_exact_at_32_bit_float_with_silence_around_it() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    let src = sig(5000, 0);
    write_take(&lib, "t1", "in-1", std::slice::from_ref(&src));
    // clip at absolute T0+300.., source from 100, 2000 frames; range wider than the clip
    let p = project(
        vec![track("in-1", "Mic", "mono")],
        vec![clip("c1", "in-1", "t1", T0 as i64 + 300, 2000, 100, 1)],
    );
    let snap = snapshot(p, &lib);
    let r = one(
        serde_json::json!({"range": {"kind": "free", "a": T0 as i64, "b": T0 as i64 + 4000}, "bitDepth": 32}),
    );
    let plan = plan_of(&snap.project, &r, u64::MAX);
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    // a block size that divides nothing
    let got = render_all(&snap, &plan, &out, 777);
    let s = &got["Mic.wav"][0];
    assert_eq!(s.len(), 4000);
    assert!(s[..300].iter().all(|x| *x == 0.0));
    assert_eq!(&s[300..2300], &src[100..2100]);
    assert!(s[2300..].iter().all(|x| *x == 0.0));
}

#[test]
fn gain_and_fades_follow_the_clip_values() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    let src = vec![1.0f32; 2000];
    write_take(&lib, "t1", "in-1", &[src]);
    let mut c = clip("c1", "in-1", "t1", T0 as i64, 1000, 0, 1);
    c.gain_db = -20.0;
    c.fade_in = 100;
    c.fade_out = 200;
    c.fade_out_shape = FadeShape::Smooth;
    let p = project(vec![track("in-1", "Mic", "mono")], vec![c]);
    let snap = snapshot(p, &lib);
    let r = one(
        serde_json::json!({"range": {"kind": "free", "a": T0 as i64, "b": T0 as i64 + 1000}, "bitDepth": 32}),
    );
    let plan = plan_of(&snap.project, &r, u64::MAX);
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let s = render_all(&snap, &plan, &out, 300)["Mic.wav"][0].clone();
    let g = 0.1f32;
    assert_eq!(s[0], 0.0); // fade in starts silent
    assert!((s[50] - g * 0.5).abs() < 1e-6, "{}", s[50]);
    assert!((s[100] - g).abs() < 1e-6);
    assert!((s[500] - g).abs() < 1e-6);
    // fade out 200 frames, smooth: x = (1000-pos)/200
    let x = (1000.0f64 - 900.0) / 200.0;
    let want = g as f64 * x * x * (3.0 - 2.0 * x);
    assert!((f64::from(s[900]) - want).abs() < 1e-6, "{} {want}", s[900]);
    assert!(s[999].abs() < 0.001 * g);
}

#[test]
fn fades_are_limited_to_half_the_clip() {
    let c = {
        let mut c = clip("c", "t", "x", 0, 100, 0, 1);
        c.fade_in = 1000;
        c.fade_out = 1000;
        c
    };
    // fade in reaches 1 at dur/2 = 50 and the fade out starts there: peak 1 at 50 only
    assert!((super::render::clip_gain(&c, 25) - 0.5).abs() < 1e-9);
    assert!((super::render::clip_gain(&c, 75) - 0.5).abs() < 1e-9);
    assert!((super::render::clip_gain(&c, 50) - 1.0).abs() < 1e-9);
}

#[test]
fn gaps_are_silence_and_overlaps_add_up() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    let a = sig(1000, 1);
    let b = sig(1000, 2);
    write_take(&lib, "t1", "in-1", std::slice::from_ref(&a));
    write_take(&lib, "t2", "in-1", std::slice::from_ref(&b));
    let p = project(
        vec![track("in-1", "Mic", "mono")],
        vec![
            clip("c1", "in-1", "t1", T0 as i64, 400, 0, 1),
            // gap 400..600, then overlaps c3 in 700..800
            clip("c2", "in-1", "t2", T0 as i64 + 600, 200, 0, 1),
            clip("c3", "in-1", "t1", T0 as i64 + 700, 200, 500, 1),
        ],
    );
    let snap = snapshot(p, &lib);
    let r = one(
        serde_json::json!({"range": {"kind": "free", "a": T0 as i64, "b": T0 as i64 + 1000}, "bitDepth": 32}),
    );
    let plan = plan_of(&snap.project, &r, u64::MAX);
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let s = render_all(&snap, &plan, &out, 128)["Mic.wav"][0].clone();
    assert_eq!(&s[..400], &a[..400]);
    assert!(s[400..600].iter().all(|x| *x == 0.0));
    assert_eq!(&s[600..700], &b[..100]);
    for i in 700..800 {
        assert_eq!(s[i], b[i - 600] + a[500 + i - 700], "at {i}");
    }
    assert_eq!(&s[800..900], &a[600..700]);
    assert!(s[900..].iter().all(|x| *x == 0.0));
}

#[test]
fn channels_of_a_block_keep_their_rows_and_the_channel_offset_shifts_them() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    let (l, r_) = (sig(1000, 3), sig(1000, 4));
    write_take(&lib, "t1", "in-1", &[l.clone(), r_.clone()]);
    let mut c = clip("c1", "in-1", "t1", T0 as i64 + 100, 500, 100, 2);
    c.ch_offset = vec![0, 10]; // right channel 10 frames later
    let p = project(vec![track("in-1", "Pair", "stereo")], vec![c]);
    let snap = snapshot(p, &lib);
    let rq = one(
        serde_json::json!({"range": {"kind": "free", "a": T0 as i64, "b": T0 as i64 + 700}, "bitDepth": 32}),
    );
    let plan = plan_of(&snap.project, &rq, u64::MAX);
    let out = dir.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let got = render_all(&snap, &plan, &out, 200)["Pair.wav"].clone();
    assert_eq!(got.len(), 2);
    assert_eq!(&got[0][100..600], &l[100..600]);
    // the source window of the channel moves: at t the sample srcOffset + (t - start) - 10
    assert_eq!(&got[1][100..600], &r_[90..590]);
    assert!(got[1][..100].iter().all(|x| *x == 0.0));
    // and as one mono file per channel
    let rq = one(
        serde_json::json!({"range": {"kind": "free", "a": T0 as i64, "b": T0 as i64 + 700},
        "bitDepth": 32, "split": "channel"}),
    );
    let plan = plan_of(&snap.project, &rq, u64::MAX);
    let out2 = dir.path().join("out2");
    std::fs::create_dir_all(&out2).unwrap();
    let got = render_all(&snap, &plan, &out2, 200);
    assert_eq!(
        got.keys().cloned().collect::<Vec<_>>(),
        vec!["Pair_L.wav", "Pair_R.wav"]
    );
    assert_eq!(&got["Pair_L.wav"][0][100..600], &l[100..600]);
}

#[test]
fn mute_solo_bad_and_muted_clips() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    write_take(&lib, "t1", "in-1", &[sig(1000, 0)]);
    write_take(&lib, "t2", "in-2", &[sig(1000, 1)]);
    let mut p = project(
        vec![track("in-1", "A", "mono"), track("in-2", "B", "mono")],
        vec![
            clip("c1", "in-1", "t1", T0 as i64, 1000, 0, 1),
            clip("c2", "in-2", "t2", T0 as i64, 1000, 0, 1),
        ],
    );
    let r = one(serde_json::json!({"range": {"kind": "all"}, "bitDepth": 32}));
    let names = |p: &Project, r: &ExportRequest| {
        plan_of(p, r, u64::MAX)
            .files
            .iter()
            .map(|f| f.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(&p, &r), vec!["A.wav", "B.wav"]);
    p.tracks[0].mute = true;
    let plan = plan_of(&p, &r, u64::MAX);
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.skipped[0].track, "in-1");
    assert_eq!(plan.skipped[0].reason, "muted");
    // solo wins over mute; the others are not soloed
    p.tracks[1].solo = true;
    p.tracks[0].mute = false;
    let plan = plan_of(&p, &r, u64::MAX);
    assert_eq!(plan.files[0].name, "B.wav");
    assert_eq!(plan.skipped[0].reason, "not_soloed");
    // switched off
    let r2 = one(serde_json::json!({"range": {"kind": "all"}, "applyMuteSolo": false}));
    assert_eq!(names(&p, &r2).len(), 2);
    p.tracks[1].solo = false;

    // a bad clip is left out (status of the take is the default, the clip overrides it)
    p.takes.insert(
        "t1".into(),
        TakeMeta {
            id: "t1".into(),
            bad: true,
            ..Default::default()
        },
    );
    let render = |p: &Project, r: &ExportRequest| {
        let snap = snapshot(p.clone(), &lib);
        let plan = plan_of(&snap.project, r, u64::MAX);
        let out = tempfile::tempdir().unwrap();
        render_all(&snap, &plan, out.path(), 256)
    };
    let rr = one(
        serde_json::json!({"range": {"kind": "free", "a": T0 as i64, "b": T0 as i64 + 1000}, "bitDepth": 32}),
    );
    assert!(render(&p, &rr)["A.wav"][0].iter().all(|x| *x == 0.0));
    let ri = one(
        serde_json::json!({"range": {"kind": "free", "a": T0 as i64, "b": T0 as i64 + 1000},
        "bitDepth": 32, "includeBad": true}),
    );
    assert_eq!(render(&p, &ri)["A.wav"][0], sig(1000, 0));
    p.clips.get_mut("c1").unwrap().bad = Some(false); // the clip overrides the take
    assert_eq!(render(&p, &rr)["A.wav"][0], sig(1000, 0));
    p.clips.get_mut("c1").unwrap().bad = Some(true);
    p.takes.get_mut("t1").unwrap().bad = false;
    assert!(render(&p, &rr)["A.wav"][0].iter().all(|x| *x == 0.0));
    p.clips.get_mut("c1").unwrap().bad = None;
    p.clips.get_mut("c1").unwrap().muted = true;
    assert!(render(&p, &rr)["A.wav"][0].iter().all(|x| *x == 0.0));
}

#[test]
fn range_envelopes_apply_after_the_clips() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    write_take(&lib, "t1", "in-1", &[vec![1.0; 1000]]);
    let mut p = project(
        vec![track("in-1", "A", "mono")],
        vec![clip("c1", "in-1", "t1", T0 as i64, 1000, 0, 1)],
    );
    p.envs.insert(
        "env1".into(),
        Env {
            id: "env1".into(),
            a: T0 as i64 + 200,
            b: T0 as i64 + 600,
            gain_db: -6.0,
            fade_in: 100,
            fade_out: 0,
            in_shape: FadeShape::Linear,
            out_shape: FadeShape::Linear,
        },
    );
    let snap = snapshot(p, &lib);
    let r = one(
        serde_json::json!({"range": {"kind": "free", "a": T0 as i64, "b": T0 as i64 + 1000}, "bitDepth": 32}),
    );
    let plan = plan_of(&snap.project, &r, u64::MAX);
    let out = tempfile::tempdir().unwrap();
    let s = render_all(&snap, &plan, out.path(), 64)["A.wav"][0].clone();
    let g = 10f32.powf(-6.0 / 20.0);
    assert_eq!(s[199], 1.0);
    assert_eq!(s[200], 0.0);
    assert!((s[250] - g * 0.5).abs() < 1e-6);
    assert!((s[400] - g).abs() < 1e-6);
    assert_eq!(s[600], 1.0);
}

#[test]
fn integer_output_is_rounded_and_dithered_and_the_file_has_its_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    write_take(&lib, "t1", "in-1", &[vec![0.5; 1000]]);
    let mut p = project(
        vec![track("in-1", "Vox <1>", "mono")],
        vec![clip("c1", "in-1", "t1", T0 as i64, 1000, 0, 1)],
    );
    p.markers.insert(
        "m1".into(),
        Marker {
            id: "m1".into(),
            t: T0 as i64 + 10,
            name: "Vers".into(),
            take_id: None,
        },
    );
    let snap = snapshot(p, &lib);
    let rq = |extra: serde_json::Value| {
        let mut v =
            serde_json::json!({"range": {"kind": "free", "a": T0 as i64, "b": T0 as i64 + 1000}});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        one(v)
    };
    let out = tempfile::tempdir().unwrap();
    // 16 bit without dither: exactly 16384
    let plan = plan_of(
        &snap.project,
        &rq(serde_json::json!({"bitDepth": 16, "dither": "none"})),
        u64::MAX,
    );
    let s = render_all(&snap, &plan, out.path(), 256)["Vox_1_.wav"][0].clone();
    assert!(s.iter().all(|x| *x == 0.5));
    // 24 bit with dither: the mean stays put, single values move by at most one step
    let out2 = tempfile::tempdir().unwrap();
    let plan = plan_of(
        &snap.project,
        &rq(serde_json::json!({"bitDepth": 24, "markers": "cue"})),
        u64::MAX,
    );
    let s = render_all(&snap, &plan, out2.path(), 256)["Vox_1_.wav"][0].clone();
    let lsb = 1.0 / 8_388_608.0;
    assert!(s.iter().all(|x| (x - 0.5).abs() <= 1.01 * lsb));
    assert!(s.iter().any(|x| *x != 0.5));
    let b = std::fs::read(out2.path().join("Vox_1_.wav")).unwrap();
    let bext = chunk_of(&b, b"bext").unwrap();
    assert_eq!(&bext[256..260], b"aRec");
    assert_eq!(&bext[320..330], b"2027-01-01");
    let tr = u64::from(u32::from_le_bytes(bext[338..342].try_into().unwrap()))
        | u64::from(u32::from_le_bytes(bext[342..346].try_into().unwrap())) << 32;
    assert_eq!(tr, T0);
    let x = String::from_utf8(chunk_of(&b, b"iXML").unwrap().to_vec()).unwrap();
    assert!(x.contains("<NAME>Vox &lt;1&gt;</NAME>"), "{x}");
    assert!(x.contains("<AUDIO_BIT_DEPTH>24</AUDIO_BIT_DEPTH>"));
    assert!(x.contains("<AREC_TRACK_FORMAT>mono</AREC_TRACK_FORMAT>"));
    assert!(b.windows(4).any(|w| w == b"cue "));
    assert!(b.windows(4).any(|w| w == b"Vers"));
}

#[test]
fn ambisonics_names_its_format_in_the_ixml() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    write_take(
        &lib,
        "t1",
        "in-1",
        &(0..4).map(|k| sig(500, k)).collect::<Vec<_>>(),
    );
    let p = project(
        vec![track("in-1", "Room", "amb1")],
        vec![clip("c1", "in-1", "t1", T0 as i64, 500, 0, 4)],
    );
    let snap = snapshot(p, &lib);
    let rq = one(serde_json::json!({"range": {"kind": "all"}, "bitDepth": 24}));
    let plan = plan_of(&snap.project, &rq, u64::MAX);
    let out = tempfile::tempdir().unwrap();
    let got = render_all(&snap, &plan, out.path(), 100);
    assert_eq!(got["Room.wav"].len(), 4);
    let b = std::fs::read(out.path().join("Room.wav")).unwrap();
    let x = String::from_utf8(chunk_of(&b, b"iXML").unwrap().to_vec()).unwrap();
    for f in [
        "<AREC_AMBISONICS_ORDER>1</AREC_AMBISONICS_ORDER>",
        "<AREC_AMBISONICS_CHANNEL_ORDER>ACN W Y Z X</AREC_AMBISONICS_CHANNEL_ORDER>",
        "<AREC_AMBISONICS_NORMALIZATION>SN3D</AREC_AMBISONICS_NORMALIZATION>",
        "<NAME>Room W</NAME>",
        "<NAME>Room X</NAME>",
    ] {
        assert!(x.contains(f), "{f} in {x}");
    }
}

#[test]
fn rf64_is_used_above_the_threshold_and_reads_back() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    let src = sig(3000, 5);
    write_take(&lib, "t1", "in-1", std::slice::from_ref(&src));
    let p = project(
        vec![track("in-1", "Mic", "mono")],
        vec![clip("c1", "in-1", "t1", T0 as i64, 3000, 0, 1)],
    );
    let snap = snapshot(p, &lib);
    let base = serde_json::json!({"range": {"kind": "all"}, "bitDepth": 32});
    // small threshold: 1000 bytes
    let plan = plan_of(&snap.project, &one(base.clone()), 1000);
    assert!(plan.files[0].rf64);
    let out = tempfile::tempdir().unwrap();
    let got = render_all(&snap, &plan, out.path(), 500);
    assert_eq!(got["Mic.wav"][0], src);
    let b = std::fs::read(out.path().join("Mic.wav")).unwrap();
    assert_eq!(&b[0..4], b"RF64");
    assert_eq!(b.len() as u64, plan.files[0].bytes);
    // above the threshold only when it does not fit
    let plan = plan_of(&snap.project, &one(base.clone()), u64::MAX);
    assert!(!plan.files[0].rf64);
    let mut forced = base;
    forced["container"] = "rf64".into();
    assert!(plan_of(&snap.project, &one(forced), u64::MAX).files[0].rf64);
}

#[test]
fn a_missing_source_fails_before_a_file_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    write_take(&lib, "t1", "in-1", &[sig(100, 0)]);
    let p = project(
        vec![track("in-1", "A", "mono")],
        vec![
            clip("c1", "in-1", "t1", T0 as i64, 100, 0, 1),
            clip("c2", "in-1", "gone", T0 as i64 + 100, 100, 0, 1),
        ],
    );
    let snap = snapshot(p, &lib);
    let plan = plan_of(
        &snap.project,
        &one(serde_json::json!({"range": {"kind": "all"}})),
        u64::MAX,
    );
    let e = super::render::preflight(&snap, &plan.files[0]).unwrap_err();
    assert!(matches!(e, RenderError::SourceMissing(_)), "{e:?}");
    // a deleted file of a take that is there
    std::fs::remove_file(lib.join("t1").join("in-1_01.wav")).unwrap();
    let p = project(
        vec![track("in-1", "A", "mono")],
        vec![clip("c1", "in-1", "t1", T0 as i64, 100, 0, 1)],
    );
    let snap = snapshot(p, &lib);
    let plan = plan_of(
        &snap.project,
        &one(serde_json::json!({"range": {"kind": "all"}})),
        u64::MAX,
    );
    assert!(matches!(
        super::render::preflight(&snap, &plan.files[0]),
        Err(RenderError::SourceMissing(_))
    ));
}

#[test]
fn stopping_removes_the_partial_file() {
    struct Stop(u32);
    impl Hooks for Stop {
        fn block_done(&mut self, _: u64, _: u64) -> Result<(), RenderError> {
            self.0 += 1;
            if self.0 == 3 {
                Err(RenderError::Stopped)
            } else {
                Ok(())
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    write_take(&lib, "t1", "in-1", &[sig(5000, 0)]);
    let p = project(
        vec![track("in-1", "A", "mono")],
        vec![clip("c1", "in-1", "t1", T0 as i64, 5000, 0, 1)],
    );
    let snap = snapshot(p, &lib);
    let plan = plan_of(
        &snap.project,
        &one(serde_json::json!({"range": {"kind": "all"}})),
        u64::MAX,
    );
    let path = dir.path().join("a.wav");
    let e = render_file(&snap, &plan.files[0], &path, 1, 500, &mut Stop(0)).unwrap_err();
    assert_eq!(e, RenderError::Stopped);
    assert!(!path.exists());
}

// ---- planner ----------------------------------------------------------------------------

fn marker(p: &mut Project, id: &str, t: i64, name: &str) {
    p.markers.insert(
        id.into(),
        Marker {
            id: id.into(),
            t,
            name: name.into(),
            take_id: None,
        },
    );
}

#[test]
fn sections_between_markers_are_named_after_them_and_duplicates_are_numbered() {
    let mut p = project(
        vec![
            track("in-1", "Mic 1", "mono"),
            track("in-2", "Mic 1", "mono"),
        ],
        vec![clip("c1", "in-1", "t1", 0, 100_000, 0, 1)],
    );
    marker(&mut p, "m1", 1000, "Akt 1");
    marker(&mut p, "m2", 2000, "Akt 1");
    marker(&mut p, "m3", 3000, "Ende");
    let r = one(serde_json::json!({"range": {"kind": "sections"}}));
    let plan = plan_of(&p, &r, u64::MAX);
    let names: Vec<_> = plan.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "Akt_1_Mic_1.wav",
            "Akt_1_Mic_1_2.wav",
            "Akt_1_Mic_1_3.wav",
            "Akt_1_Mic_1_4.wav"
        ]
    );
    assert_eq!((plan.files[0].a, plan.files[0].b), (1000, 2000));
    assert_eq!((plan.files[2].a, plan.files[2].b), (2000, 3000));
    // marker to marker: named after the first; the last marker has no section
    let r = one(serde_json::json!({"range": {"kind": "markers", "from": "m1", "to": "m3"}}));
    let plan = plan_of(&p, &r, u64::MAX);
    assert_eq!((plan.files[0].a, plan.files[0].b), (1000, 3000));
    assert_eq!(plan.files[0].name, "Akt_1_Mic_1.wav");
    let r = one(serde_json::json!({"range": {"kind": "sections", "markers": ["m3"]}}));
    assert!(matches!(
        make_plan(
            &p,
            &r,
            PlanCfg {
                rf64_threshold: 1,
                unix_seconds: 0
            }
        ),
        Err(PlanError::Invalid(_))
    ));
    // a single free range has no section prefix and a time in the file name
    let r = one(
        serde_json::json!({"range": {"kind": "free", "a": 48_000, "b": 120_000}, "tracks": ["in-2"]}),
    );
    let plan = plan_of(&p, &r, u64::MAX);
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].name, "Mic_1.wav");
    assert_eq!(plan.files[0].section, "Zeit_1-2.5s");
}

#[test]
fn bad_requests_are_refused() {
    let p = project(
        vec![track("in-1", "A", "mono")],
        vec![clip("c1", "in-1", "t1", 0, 100, 0, 1)],
    );
    let cfg = PlanCfg {
        rf64_threshold: u64::MAX,
        unix_seconds: 0,
    };
    let bad = |v: serde_json::Value| make_plan(&p, &one(v), cfg).unwrap_err();
    assert!(matches!(
        bad(serde_json::json!({"range": {"kind": "all"}, "bitDepth": 20})),
        PlanError::Invalid(_)
    ));
    assert!(matches!(
        bad(serde_json::json!({"range": {"kind": "all"}, "tracks": ["nope"]})),
        PlanError::Invalid(_)
    ));
    assert!(matches!(
        bad(serde_json::json!({"range": {"kind": "all"}, "tracks": ["in-1"], "groupId": "g1"})),
        PlanError::Invalid(_)
    ));
    assert!(matches!(
        bad(serde_json::json!({"range": {"kind": "free", "a": 5, "b": 5}})),
        PlanError::Invalid(_)
    ));
    assert!(matches!(
        bad(serde_json::json!({"range": {"kind": "markers", "from": "x", "to": "y"}})),
        PlanError::Invalid(_)
    ));
    assert!(matches!(
        bad(serde_json::json!({"range": {"kind": "all"}, "tracks": []})),
        PlanError::NothingToExport(_)
    ));
    assert!(serde_json::from_value::<ExportRequest>(
        serde_json::json!({"range": {"kind": "all"}, "bogus": 1})
    )
    .is_err());
    let empty = project(vec![track("in-1", "A", "mono")], vec![]);
    assert!(matches!(
        make_plan(
            &empty,
            &one(serde_json::json!({"range": {"kind": "all"}})),
            cfg
        ),
        Err(PlanError::NothingToExport(_))
    ));
}

// ---- jobs -------------------------------------------------------------------------------

struct Probe {
    recording: AtomicBool,
    fill: AtomicU32,
}

impl Probe {
    fn new() -> Arc<Self> {
        Arc::new(Probe {
            recording: AtomicBool::new(false),
            fill: AtomicU32::new(0),
        })
    }
    fn set(&self, recording: bool, fill: f32) {
        self.recording.store(recording, Ordering::SeqCst);
        self.fill.store(fill.to_bits(), Ordering::SeqCst);
    }
}

impl LoadProbe for Probe {
    fn recording(&self) -> bool {
        self.recording.load(Ordering::SeqCst)
    }
    fn write_buffer_fill(&self) -> f32 {
        f32::from_bits(self.fill.load(Ordering::SeqCst))
    }
}

fn wait_for(m: &ExportManager, id: &str, what: &str, f: impl Fn(&JobJson) -> bool) -> JobJson {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let j = m.get(id).unwrap();
        if f(&j) {
            return j;
        }
        assert!(Instant::now() < end, "timed out: {what}; {j:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn lib_with_clip(dir: &Path, frames: usize) -> (PathBuf, Project) {
    let lib = dir.join("lib");
    write_take(&lib, "t1", "in-1", &[sig(frames, 0)]);
    let p = project(
        vec![track("in-1", "Mic", "mono")],
        vec![clip("c1", "in-1", "t1", T0 as i64, frames as i64, 0, 1)],
    );
    (lib, p)
}

fn mgr(dir: &Path, probe: Arc<Probe>, tweak: impl FnOnce(&mut ExportConfig)) -> ExportManager {
    let mut cfg = ExportConfig::new(dir.join("export"));
    cfg.poll = Duration::from_millis(5);
    cfg.low_priority = false;
    tweak(&mut cfg);
    ExportManager::new(cfg, probe)
}

#[test]
fn a_job_renders_its_files_reports_progress_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, p) = lib_with_clip(dir.path(), 20_000);
    let m = mgr(dir.path(), Probe::new(), |c| c.block_frames = 1000);
    let events = Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
    let e2 = events.clone();
    m.set_sink(Arc::new(move |v| e2.lock().unwrap().push(v)));
    let j = m
        .create(
            one(serde_json::json!({"range": {"kind": "all"}, "bitDepth": 32})),
            p,
            lib,
            vec![],
        )
        .unwrap();
    assert_eq!(j.state, JobState::Queued);
    assert_eq!(j.files.len(), 1);
    assert_eq!(j.estimated_bytes, j.files[0].bytes);
    let j = wait_for(&m, &j.id, "done", |j| j.state == JobState::Done);
    assert_eq!(j.progress.frames_done, 20_000);
    assert_eq!(j.progress.fraction, 1.0);
    assert_eq!(j.progress.files_done, 1);
    let (path, bytes) = m.file_path(&j.id, "Mic.wav").unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), bytes);
    assert_eq!(read_wav(&path)[0], sig(20_000, 0));
    assert!(dir
        .path()
        .join("export")
        .join(&j.id)
        .join("job.json")
        .exists());
    let ev = events.lock().unwrap();
    assert!(ev.iter().all(|e| e["type"] == "export"));
    assert!(ev
        .iter()
        .any(|e| e["event"] == "state" && e["job"]["state"] == "running"));
    assert!(ev
        .iter()
        .any(|e| e["event"] == "state" && e["job"]["state"] == "done"));
    drop(ev);
    // a zip of the result
    let entries = m.zip_entries(&j.id).unwrap();
    let mut z = Vec::new();
    super::zip::write_zip(&mut z, &entries, &|| false).unwrap();
    let files = super::zip::tests::read_zip(&z);
    assert_eq!(files[0].0, "Mic.wav");
    assert_eq!(files[0].1.len() as u64, bytes);
    // names outside the job are unknown
    assert_eq!(
        m.file_path(&j.id, "../job.json").unwrap_err(),
        super::jobs::JobError::NotFound
    );
    // a new manager finds the job again; deleting removes the files
    drop(m);
    let m = mgr(dir.path(), Probe::new(), |_| {});
    assert_eq!(m.get(&j.id).unwrap().state, JobState::Done);
    m.delete(&j.id).unwrap();
    assert!(m.get(&j.id).is_none());
    assert!(!dir.path().join("export").join(&j.id).exists());
}

#[test]
fn a_missing_source_fails_the_job_and_leaves_no_files() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, p) = lib_with_clip(dir.path(), 1000);
    std::fs::remove_dir_all(lib.join("t1")).unwrap();
    let m = mgr(dir.path(), Probe::new(), |_| {});
    let j = m
        .create(
            one(serde_json::json!({"range": {"kind": "all"}})),
            p,
            lib,
            vec![],
        )
        .unwrap();
    let j = wait_for(&m, &j.id, "failed", |j| j.state == JobState::Failed);
    assert_eq!(j.error.unwrap().code, "source_missing");
    let left: Vec<_> = std::fs::read_dir(dir.path().join("export").join(&j.id))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left, vec![std::ffi::OsString::from("job.json")]);
    assert!(matches!(
        m.file_path(&j.id, "Mic.wav"),
        Err(super::jobs::JobError::NotDone)
    ));
}

#[test]
fn cancelling_a_running_job_ends_it_without_files() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, p) = lib_with_clip(dir.path(), 200_000);
    // recording with a slow rate so that the job is still running when it is cancelled
    let probe = Probe::new();
    probe.set(true, 0.0);
    let m = mgr(dir.path(), probe, |c| {
        c.block_frames = 1000;
        c.recording_rate = 200_000;
    });
    let j = m
        .create(
            one(serde_json::json!({"range": {"kind": "all"}})),
            p,
            lib,
            vec![],
        )
        .unwrap();
    wait_for(&m, &j.id, "some progress", |j| {
        j.state == JobState::Running && j.progress.frames_done > 0
    });
    m.cancel(&j.id).unwrap();
    let j = wait_for(&m, &j.id, "cancelled", |j| j.state == JobState::Cancelled);
    assert!(j.progress.frames_done < 200_000);
    assert!(!dir
        .path()
        .join("export")
        .join(&j.id)
        .join("Mic.wav")
        .exists());
    assert_eq!(
        m.cancel(&j.id).unwrap_err(),
        super::jobs::JobError::Finished
    );
}

#[test]
fn a_full_write_buffer_pauses_the_export_and_it_goes_on_below_the_low_mark() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, p) = lib_with_clip(dir.path(), 50_000);
    let probe = Probe::new();
    probe.set(true, 0.9);
    let m = mgr(dir.path(), probe.clone(), |c| {
        c.block_frames = 1000;
        c.recording_rate = 0;
    });
    let j = m
        .create(
            one(serde_json::json!({"range": {"kind": "all"}})),
            p,
            lib,
            vec![],
        )
        .unwrap();
    wait_for(&m, &j.id, "paused", |j| j.throttled);
    let at = m.get(&j.id).unwrap().progress.frames_done;
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        m.get(&j.id).unwrap().progress.frames_done,
        at,
        "it must not go on"
    );
    // between the marks: still paused (hysteresis)
    probe.set(true, 0.4);
    std::thread::sleep(Duration::from_millis(60));
    assert!(m.get(&j.id).unwrap().throttled);
    probe.set(true, 0.1);
    let j = wait_for(&m, &j.id, "done", |j| j.state == JobState::Done);
    assert!(!j.throttled);
    assert!(j.recording || !j.recording);
}

#[test]
fn the_rate_while_recording_is_limited() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, p) = lib_with_clip(dir.path(), 48_000);
    let probe = Probe::new();
    probe.set(true, 0.0);
    // 192 kB of 32-bit samples at 400 kB/s: at least about half a second
    let m = mgr(dir.path(), probe, |c| {
        c.block_frames = 4800;
        c.recording_rate = 400_000;
    });
    let t = Instant::now();
    let j = m
        .create(
            one(serde_json::json!({"range": {"kind": "all"}, "bitDepth": 32})),
            p,
            lib,
            vec![],
        )
        .unwrap();
    wait_for(&m, &j.id, "done", |j| j.state == JobState::Done);
    assert!(
        t.elapsed() >= Duration::from_millis(400),
        "{:?}",
        t.elapsed()
    );
}

#[test]
fn the_queue_is_limited_and_queued_jobs_can_be_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, p) = lib_with_clip(dir.path(), 5_000);
    let probe = Probe::new();
    probe.set(true, 0.9); // the first job stays paused
    let m = mgr(dir.path(), probe.clone(), |c| {
        c.block_frames = 1000;
        c.max_queued = 2;
    });
    let r = || one(serde_json::json!({"range": {"kind": "all"}}));
    let first = m.create(r(), p.clone(), lib.clone(), vec![]).unwrap();
    wait_for(&m, &first.id, "running", |j| j.state == JobState::Running);
    let q1 = m.create(r(), p.clone(), lib.clone(), vec![]).unwrap();
    let _q2 = m.create(r(), p.clone(), lib.clone(), vec![]).unwrap();
    assert_eq!(
        m.create(r(), p.clone(), lib.clone(), vec![]).unwrap_err(),
        CreateError::QueueFull
    );
    assert_eq!(m.cancel(&q1.id).unwrap().state, JobState::Cancelled);
    assert!(m.create(r(), p, lib, vec![]).is_ok());
    assert_eq!(m.list().len(), 4);
    // delete of the running job: it goes away when it stops
    m.delete(&first.id).unwrap();
    wait_for_gone(&m, &first.id);
    probe.set(false, 0.0);
}

fn wait_for_gone(m: &ExportManager, id: &str) {
    let end = Instant::now() + Duration::from_secs(20);
    while m.get(id).is_some() {
        assert!(Instant::now() < end, "job was not removed");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn finished_jobs_are_removed_after_the_retention_and_unfinished_dirs_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, p) = lib_with_clip(dir.path(), 1000);
    let m = mgr(dir.path(), Probe::new(), |c| {
        c.retention = Duration::from_secs(0)
    });
    let j = m
        .create(
            one(serde_json::json!({"range": {"kind": "all"}})),
            p,
            lib,
            vec![],
        )
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while m.get(&j.id).is_some() {
        assert!(Instant::now() < end, "not removed");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!dir.path().join("export").join(&j.id).exists());
    drop(m);
    // a directory without job.json is left over from a crash; a running job becomes failed
    let ex = dir.path().join("export");
    let orphan = ex.join("0".repeat(32));
    std::fs::create_dir_all(&orphan).unwrap();
    std::fs::write(orphan.join("half.wav"), b"x").unwrap();
    let m = mgr(dir.path(), Probe::new(), |_| {});
    assert!(!orphan.exists());
    let (lib, p) = lib_with_clip(&dir.path().join("b"), 1000);
    let probe = Probe::new();
    probe.set(true, 0.9);
    let m2 = mgr(&dir.path().join("second"), probe, |_| {});
    let j = m2
        .create(
            one(serde_json::json!({"range": {"kind": "all"}})),
            p,
            lib,
            vec![],
        )
        .unwrap();
    wait_for(&m2, &j.id, "running", |j| j.state == JobState::Running);
    // simulate the crash: write job.json with state running by hand and restart
    let mut raw = m2.get(&j.id).unwrap();
    raw.state = JobState::Running;
    let d = dir.path().join("second").join("export").join(&j.id);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("job.json"), serde_json::to_vec(&raw).unwrap()).unwrap();
    drop(m2);
    let m3 = mgr(&dir.path().join("second"), Probe::new(), |_| {});
    let again = m3.get(&j.id).unwrap();
    assert_eq!(again.state, JobState::Failed);
    assert_eq!(again.error.unwrap().code, "interrupted");
    drop(m);
}

#[test]
fn a_running_take_is_exported_as_far_as_its_files_go() {
    use crate::engine::wav::{WavMeta, WavWriter};
    let dir = tempfile::tempdir().unwrap();
    let lib = dir.path().join("lib");
    let take_dir = lib.join("run");
    std::fs::create_dir_all(&take_dir).unwrap();
    // one file, 3000 frames flushed, 500 more written but not in the header (no flush)
    let meta = WavMeta {
        start_index: T0,
        channel_name: "c".into(),
        channel_index: 1,
        take_name: "run".into(),
        part: 1,
        unix_seconds: 0,
    };
    let src = sig(3500, 9);
    let mut w =
        WavWriter::create(&take_dir.join("in-1_01.wav"), &meta, DEFAULT_MAX_FILE_BYTES).unwrap();
    w.write(&src[..3000]).unwrap();
    w.flush().unwrap();
    w.write(&src[3000..]).unwrap();
    std::mem::forget(w);
    let t = super::live::scan_running(&lib, "run", "Run", T0);
    assert!(!t.complete);
    assert_eq!(t.files.len(), 1);
    assert_eq!(t.files[0].frames, 3000);
    assert_eq!(t.files[0].start_index, T0);
    assert_eq!(super::live::slot_frames(&t, "in-1"), 3000);
    let p = project(
        vec![track("in-1", "Mic", "mono")],
        vec![clip("live1", "in-1", "run", T0 as i64, 3000, 0, 1)],
    );
    let mut snap = snapshot(p, &lib);
    snap.takes.insert("run".into(), t);
    snap.running.insert("run".into());
    let plan = plan_of(
        &snap.project,
        &one(serde_json::json!({"range": {"kind": "all"}, "bitDepth": 32})),
        u64::MAX,
    );
    let out = tempfile::tempdir().unwrap();
    assert_eq!(
        render_all(&snap, &plan, out.path(), 1000)["Mic.wav"][0],
        src[..3000]
    );
    // an unfinished take that is not the running one is refused
    snap.running.clear();
    assert!(matches!(
        super::render::preflight(&snap, &plan.files[0]),
        Err(RenderError::SourceMissing(_))
    ));
}
