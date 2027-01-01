//! Tests of the project model: commands, undo and redo, rules, files.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use super::model::*;
use super::ops::{ClipPatch, Edge, Level, Op, ProjectError, RangeOp};
use super::source::{clip_sources, Library};
use super::store::{InputInfo, Store, PROJECT_FILE};
use crate::takes::{TakeFileJson, TakeJson};

const SEC: i64 = 48_000;

#[derive(Default)]
struct FakeLib {
    takes: HashMap<String, TakeJson>,
    peak: f32,
}

impl Library for FakeLib {
    fn take(&self, id: &str) -> Option<TakeJson> {
        self.takes.get(id).cloned()
    }
    fn peak(&self, _: &str, _: &str, _: u32, _: i64, _: i64) -> Option<f32> {
        Some(self.peak)
    }
}

/// A complete take starting at `start`; each slot is (key, channels, offset from the take
/// start, frames).
fn take(id: &str, start: u64, slots: &[(&str, u64, u64, u64)]) -> TakeJson {
    let mut files = Vec::new();
    for (slot, channels, off, frames) in slots {
        for ch in 1..=*channels {
            files.push(TakeFileJson {
                slot: (*slot).into(),
                channel: ch,
                part: 1,
                file: format!("{slot}_{ch:02}.wav"),
                start_index: start + off,
                frames: *frames,
            });
        }
    }
    TakeJson {
        id: id.into(),
        name: format!("Take {id}"),
        created_unix: 1,
        complete: true,
        start_index: start,
        sample_rate: 48_000,
        file_format: "wav-float32-mono".into(),
        duration_frames: None,
        ring: false,
        good: false,
        recovered: false,
        files,
    }
}

fn input(key: &str, format: &str) -> InputInfo {
    InputInfo {
        key: key.into(),
        name: format!("Name {key}"),
        format: Some(format.into()),
        nmos_id: None,
    }
}

const T0: i64 = 1_000_000;

/// Tracks in-1 (mono), in-2 (stereo), in-3 (mono), in-4 (5.1); take `a` (10 s, in-1 and in-2)
/// placed at T0, take `b` (4 s, in-3).
fn rig() -> (Store, FakeLib) {
    let mut s = Store::default();
    s.sync_inputs(&[
        input("in-1", "mono"),
        input("in-2", "stereo"),
        input("in-3", "mono"),
        input("in-4", "5.1"),
    ]);
    let mut lib = FakeLib::default();
    lib.takes.insert(
        "a".into(),
        take(
            "a",
            T0 as u64,
            &[
                ("in-1", 1, 0, 10 * SEC as u64),
                ("in-2", 2, 0, 10 * SEC as u64),
            ],
        ),
    );
    lib.takes.insert(
        "b".into(),
        take(
            "b",
            T0 as u64 + 20 * SEC as u64,
            &[("in-3", 1, 0, 4 * SEC as u64)],
        ),
    );
    lib.peak = 0.5;
    let now = Instant::now();
    s.place_take(&lib.takes["a"], now).unwrap();
    s.place_take(&lib.takes["b"], now).unwrap();
    (s, lib)
}

fn run(s: &mut Store, lib: &FakeLib, op: Op) -> super::store::Outcome {
    s.apply(&op, lib, None, Instant::now())
        .unwrap_or_else(|e| panic!("{op:?}: {e}"))
}

fn err(s: &mut Store, lib: &FakeLib, op: Op) -> ProjectError {
    s.apply(&op, lib, None, Instant::now()).unwrap_err()
}

fn clip_on<'a>(s: &'a Store, track: &str, take: &str) -> &'a Clip {
    s.project
        .clips
        .values()
        .find(|c| c.track_id == track && c.take_id == take)
        .expect("clip")
}

fn ids(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn format_table_matches_the_specification() {
    let want = [
        ("mono", 1),
        ("stereo", 2),
        ("3.0", 3),
        ("4.0", 4),
        ("amb1", 4),
        ("5.1", 6),
        ("7.1", 8),
        ("5.1.4", 10),
        ("7.1.4", 12),
        ("n5", 5),
        ("n7", 7),
        ("n64", 64),
    ];
    for (f, n) in want {
        assert_eq!(format_channels(f), Some(n), "{f}");
    }
    for bad in ["", "n6", "n12", "n4", "n65", "n05", "N5", "quad", "n"] {
        assert_eq!(format_channels(bad), None, "{bad}");
    }
    assert!(is_color("#3fb6a8") && !is_color("3fb6a8") && !is_color("#3fb6a") && !is_color("red"));
}

#[test]
fn tracks_follow_the_inputs_and_keep_the_recorded_format() {
    let (mut s, _) = rig();
    assert_eq!(s.project.groups.len(), 1);
    assert_eq!(s.project.tracks.len(), 4);
    assert_eq!(s.project.tracks[1].format, "stereo");
    // in-2 is reconnected to a 5.1 flow: its clip keeps "stereo".
    let d = s.sync_inputs(&[
        input("in-1", "mono"),
        input("in-2", "5.1"),
        input("in-3", "mono"),
        input("in-4", "5.1"),
    ]);
    assert!(d.is_some());
    assert_eq!(s.project.track("in-2").unwrap().format, "5.1");
    assert_eq!(clip_on(&s, "in-2", "a").fmt.as_deref(), Some("stereo"));
    assert_eq!(s.project.clip_channels(clip_on(&s, "in-2", "a")), 2);
    // Connected back to stereo: the clip is in the track's format again.
    s.sync_inputs(&[
        input("in-1", "mono"),
        input("in-2", "stereo"),
        input("in-3", "mono"),
        input("in-4", "5.1"),
    ]);
    assert_eq!(clip_on(&s, "in-2", "a").fmt, None);
    // Nothing changed: no change reported.
    assert!(s
        .sync_inputs(&[
            input("in-1", "mono"),
            input("in-2", "stereo"),
            input("in-3", "mono"),
            input("in-4", "5.1")
        ])
        .is_none());
    // A removed input: the track without clips goes, the one with clips stays.
    s.sync_inputs(&[
        input("in-1", "mono"),
        input("in-2", "stereo"),
        input("in-3", "mono"),
    ]);
    assert!(s.project.track("in-4").is_none());
    s.sync_inputs(&[input("in-1", "mono")]);
    assert!(s.project.track("in-2").is_some() && s.project.track("in-3").is_some());
}

#[test]
fn a_finished_take_puts_its_clips_on_the_timeline() {
    let (s, _) = rig();
    assert_eq!(s.project.clips.len(), 3);
    let c = clip_on(&s, "in-2", "a");
    assert_eq!(
        (c.start, c.dur, c.src_offset, c.ref_align),
        (T0, 10 * SEC, 0, T0)
    );
    assert_eq!(c.ch_offset, [0, 0]);
    assert!(c.bad.is_none() && c.fmt.is_none());
    // Not an undo step.
    assert!(!s.can_undo());
    // A second call for the same take does nothing.
    let (mut s, lib) = (s, FakeLib::default());
    assert!(s
        .place_take(
            &take("a", T0 as u64, &[("in-1", 1, 0, 100)]),
            Instant::now()
        )
        .is_none());
    let _ = lib;
}

#[test]
fn a_slot_armed_later_starts_later_in_the_take() {
    let mut s = Store::default();
    s.sync_inputs(&[input("in-1", "mono")]);
    let t = take("late", 5_000, &[("in-1", 1, 2_000, 6_000)]);
    s.place_take(&t, Instant::now()).unwrap();
    let c = clip_on(&s, "in-1", "late");
    assert_eq!(
        (c.start, c.src_offset, c.dur, c.ref_align),
        (7_000, 2_000, 6_000, 5_000)
    );
}

#[test]
fn a_recording_over_a_recording_cuts_it_as_one_undo_step() {
    let (mut s, mut lib) = rig();
    // Take c: 2 s on in-1, overlapping the middle of take a (T0+3s .. T0+5s).
    let c = take(
        "c",
        (T0 + 3 * SEC) as u64,
        &[("in-1", 1, 0, 2 * SEC as u64)],
    );
    lib.takes.insert("c".into(), c.clone());
    s.place_take(&c, Instant::now()).unwrap();
    let mut on1: Vec<_> = s
        .project
        .clips
        .values()
        .filter(|x| x.track_id == "in-1")
        .map(|x| (x.take_id.as_str(), x.start, x.dur, x.src_offset))
        .collect();
    on1.sort_by_key(|x| x.1);
    assert_eq!(
        on1,
        vec![
            ("a", T0, 3 * SEC, 0),
            ("c", T0 + 3 * SEC, 2 * SEC, 0),
            ("a", T0 + 5 * SEC, 5 * SEC, 5 * SEC)
        ]
    );
    // The other track of take a is untouched.
    assert_eq!(clip_on(&s, "in-2", "a").dur, 10 * SEC);
    assert!(s.can_undo());
    // Undo brings the old clip back and keeps the new one.
    s.undo();
    let mut on1: Vec<_> = s
        .project
        .clips
        .values()
        .filter(|x| x.track_id == "in-1")
        .map(|x| x.take_id.clone())
        .collect();
    on1.sort();
    assert_eq!(on1, ["a", "c"]);
    assert_eq!(clip_on(&s, "in-1", "a").dur, 10 * SEC);
    s.redo();
    assert_eq!(clip_on(&s, "in-1", "a").dur, 3 * SEC);
}

#[test]
fn split_delete_duplicate() {
    let (mut s, lib) = rig();
    let id = clip_on(&s, "in-1", "a").id.clone();
    let o = run(
        &mut s,
        &lib,
        Op::Split {
            ids: vec![id.clone()],
            at: T0 + 4 * SEC,
            level: Level::Block,
        },
    );
    assert_eq!(o.out.created.len(), 1);
    let right = s.project.clips[&o.out.created[0]].clone();
    assert_eq!(
        (right.start, right.dur, right.src_offset, right.ref_align),
        (T0 + 4 * SEC, 6 * SEC, 4 * SEC, T0)
    );
    assert_eq!(s.project.clips[&id].dur, 4 * SEC);
    // A cut near an edge (under 10 ms) does nothing and is no step.
    let depth = s.can_undo();
    let o = run(
        &mut s,
        &lib,
        Op::Split {
            ids: vec![id.clone()],
            at: T0 + 100,
            level: Level::Block,
        },
    );
    assert!(!o.changed && depth);
    // Duplicate puts the copy right behind the selection.
    let o = run(
        &mut s,
        &lib,
        Op::Duplicate {
            ids: vec![right.id.clone()],
            level: Level::Block,
        },
    );
    let dup = &s.project.clips[&o.out.created[0]];
    assert_eq!(
        (dup.start, dup.dur, dup.src_offset),
        (T0 + 10 * SEC, 6 * SEC, 4 * SEC)
    );
    // Behind the left part lies the right part: a copy there would overlap.
    let e = err(
        &mut s,
        &lib,
        Op::Duplicate {
            ids: vec![id.clone()],
            level: Level::Block,
        },
    );
    assert!(matches!(
        e,
        ProjectError::Conflict {
            code: "target_busy",
            ..
        }
    ));
}

#[test]
fn group_level_follows_the_clips_of_the_same_take_and_group() {
    let (mut s, lib) = rig();
    let one = clip_on(&s, "in-1", "a").id.clone();
    // Block level: only the named clip; group level: in-1 and in-2 of take a (same group).
    let o = run(
        &mut s,
        &lib,
        Op::Split {
            ids: vec![one.clone()],
            at: T0 + 2 * SEC,
            level: Level::Group,
        },
    );
    assert_eq!(o.out.created.len(), 2);
    let right = s
        .project
        .clips
        .values()
        .find(|c| c.track_id == "in-1" && c.start == T0 + 2 * SEC)
        .unwrap()
        .id
        .clone();
    let o = run(
        &mut s,
        &lib,
        Op::Split {
            ids: vec![right],
            at: T0 + 6 * SEC,
            level: Level::Block,
        },
    );
    assert_eq!(o.out.created.len(), 1);
    let _ = one;
    // Take b is another take: untouched.
    assert_eq!(
        s.project
            .clips
            .values()
            .filter(|c| c.take_id == "b")
            .count(),
        1
    );
}

#[test]
fn moving_keeps_the_sync_reference_only_on_group_level() {
    let (mut s, lib) = rig();
    let id = clip_on(&s, "in-1", "a").id.clone();
    run(
        &mut s,
        &lib,
        Op::Move {
            ids: vec![id.clone()],
            delta: 30 * SEC,
            copy: false,
            level: Level::Block,
        },
    );
    let c = &s.project.clips[&id];
    assert_eq!((c.start, c.ref_align), (T0 + 30 * SEC, T0));
    run(&mut s, &lib, Op::Sync { id: id.clone() });
    assert_eq!(s.project.clips[&id].start, T0);
    run(
        &mut s,
        &lib,
        Op::Move {
            ids: vec![id.clone()],
            delta: 40 * SEC,
            copy: false,
            level: Level::Group,
        },
    );
    let c = &s.project.clips[&id];
    assert_eq!((c.start, c.ref_align), (T0 + 40 * SEC, T0 + 40 * SEC));
    // Not before the start of the timeline: clamped.
    let o = run(
        &mut s,
        &lib,
        Op::Move {
            ids: vec![id.clone()],
            delta: -10 * T0,
            copy: false,
            level: Level::Block,
        },
    );
    assert!(o.out.clamped);
    assert_eq!(s.project.clips[&id].start, 0);
}

#[test]
fn clips_on_one_track_must_not_overlap() {
    let (mut s, lib) = rig();
    let id = clip_on(&s, "in-3", "b").id.clone();
    let before = s.project.clone();
    // take b (4 s, at T0+20s) moved onto take a's place is refused... on the same track? in-3 is empty there.
    // Copy of the clip of in-1 onto itself overlaps.
    let a1 = clip_on(&s, "in-1", "a").id.clone();
    let e = err(
        &mut s,
        &lib,
        Op::Move {
            ids: vec![a1.clone()],
            delta: 5 * SEC,
            copy: true,
            level: Level::Block,
        },
    );
    assert!(
        matches!(
            e,
            ProjectError::Conflict {
                code: "target_busy",
                ..
            }
        ),
        "{e:?}"
    );
    assert_eq!(s.project, before);
    // Moving without overlap works; touching edges are fine.
    run(
        &mut s,
        &lib,
        Op::Move {
            ids: vec![a1],
            delta: 10 * SEC,
            copy: true,
            level: Level::Block,
        },
    );
    let _ = id;
}

#[test]
fn trim_is_limited_by_the_source_and_the_minimum() {
    let (mut s, lib) = rig();
    let id = clip_on(&s, "in-1", "a").id.clone();
    // Start to the right.
    let o = run(
        &mut s,
        &lib,
        Op::Trim {
            id: id.clone(),
            edge: Edge::Start,
            to: T0 + 2 * SEC,
            level: Level::Block,
        },
    );
    let c = &s.project.clips[&id];
    assert_eq!(
        (c.start, c.dur, c.src_offset, c.ref_align, o.out.clamped),
        (T0 + 2 * SEC, 8 * SEC, 2 * SEC, T0, false)
    );
    // Start beyond the beginning of the source: clamped at the source start.
    let o = run(
        &mut s,
        &lib,
        Op::Trim {
            id: id.clone(),
            edge: Edge::Start,
            to: T0 - 5 * SEC,
            level: Level::Block,
        },
    );
    assert!(o.out.clamped);
    let c = &s.project.clips[&id];
    assert_eq!((c.start, c.src_offset, c.dur), (T0, 0, 10 * SEC));
    // End beyond the source end: clamped.
    let o = run(
        &mut s,
        &lib,
        Op::Trim {
            id: id.clone(),
            edge: Edge::End,
            to: T0 + 60 * SEC,
            level: Level::Block,
        },
    );
    assert!(!o.changed && o.out.clamped);
    // End much too early: keeps 50 ms.
    run(
        &mut s,
        &lib,
        Op::Trim {
            id: id.clone(),
            edge: Edge::End,
            to: T0,
            level: Level::Block,
        },
    );
    assert_eq!(s.project.clips[&id].dur, 2400);
    // Growing into a neighbour is refused.
    let (mut s, lib) = rig();
    let id = clip_on(&s, "in-1", "a").id.clone();
    let o = run(
        &mut s,
        &lib,
        Op::Split {
            ids: vec![id.clone()],
            at: T0 + 5 * SEC,
            level: Level::Block,
        },
    );
    let right = o.out.created[0].clone();
    run(
        &mut s,
        &lib,
        Op::Trim {
            id: id.clone(),
            edge: Edge::End,
            to: T0 + 2 * SEC,
            level: Level::Block,
        },
    );
    let e = err(
        &mut s,
        &lib,
        Op::Trim {
            id: right.clone(),
            edge: Edge::Start,
            to: T0 + SEC,
            level: Level::Block,
        },
    );
    assert!(
        matches!(
            e,
            ProjectError::Conflict {
                code: "target_busy",
                ..
            }
        ) || matches!(e, ProjectError::Invalid(_)),
        "{e:?}"
    );
}

#[test]
fn patch_fades_gain_status_and_validation() {
    let (mut s, lib) = rig();
    let id = clip_on(&s, "in-1", "a").id.clone();
    let patch = |p: ClipPatch| Op::Patch {
        ids: vec![id.clone()],
        level: Level::Block,
        patch: p,
    };
    run(
        &mut s,
        &lib,
        patch(ClipPatch {
            gain_db: Some(-3.5),
            fade_in: Some(4800),
            fade_out: Some(100 * SEC),
            fade_in_shape: Some(FadeShape::Smooth),
            bad: Some(Some(true)),
            color: Some(Some("#112233".into())),
            muted: Some(true),
            ..Default::default()
        }),
    );
    let c = &s.project.clips[&id];
    assert_eq!(
        (c.gain_db, c.fade_in, c.fade_out, c.fade_in_shape),
        (-3.5, 4800, 5 * SEC, FadeShape::Smooth)
    );
    assert_eq!(
        (c.bad, c.color.as_deref(), c.muted),
        (Some(true), Some("#112233"), true)
    );
    run(
        &mut s,
        &lib,
        patch(ClipPatch {
            bad: Some(None),
            color: Some(None),
            ..Default::default()
        }),
    );
    assert!(s.project.clips[&id].bad.is_none() && s.project.clips[&id].color.is_none());
    for bad in [
        ClipPatch {
            gain_db: Some(20.0),
            ..Default::default()
        },
        ClipPatch {
            color: Some(Some("red".into())),
            ..Default::default()
        },
        ClipPatch {
            ch_offset: Some(vec![0, 0]),
            ..Default::default()
        },
        ClipPatch {
            fade_in: Some(-1),
            ..Default::default()
        },
    ] {
        assert!(matches!(
            err(&mut s, &lib, patch(bad)),
            ProjectError::Invalid(_)
        ));
    }
    // Setting the take's status clears the overrides of its clips (5.1).
    run(
        &mut s,
        &lib,
        patch(ClipPatch {
            bad: Some(Some(false)),
            ..Default::default()
        }),
    );
    run(
        &mut s,
        &lib,
        Op::TakeMeta {
            id: "a".into(),
            name: Some(Some("Opener".into())),
            note: Some("nice".into()),
            bad: Some(true),
            color: None,
        },
    );
    assert!(s.project.clips[&id].bad.is_none());
    assert!(s.project.takes["a"].bad);
    assert_eq!(s.project.takes["a"].name.as_deref(), Some("Opener"));
    assert!(matches!(
        err(
            &mut s,
            &lib,
            Op::TakeMeta {
                id: "zz".into(),
                name: None,
                note: None,
                bad: Some(true),
                color: None
            }
        ),
        ProjectError::NotFound(_)
    ));
}

#[test]
fn a_single_channel_goes_to_a_mono_track_and_back_into_its_row() {
    let (mut s, lib) = rig();
    let stereo = clip_on(&s, "in-2", "a").id.clone();
    // The whole stereo clip cannot go on a mono track; channel 1 can.
    let e = err(
        &mut s,
        &lib,
        Op::Drop {
            id: stereo.clone(),
            start: T0,
            track_id: "in-3".into(),
            ch: None,
            to_row: None,
            copy: false,
        },
    );
    assert!(
        matches!(
            e,
            ProjectError::Conflict {
                code: "drop_refused",
                ..
            }
        ),
        "{e:?}"
    );
    let o = run(
        &mut s,
        &lib,
        Op::Drop {
            id: stereo.clone(),
            start: T0,
            track_id: "in-3".into(),
            ch: Some(1),
            to_row: None,
            copy: false,
        },
    );
    let moved = s.project.clips[&o.out.created[0]].clone();
    assert_eq!(
        (moved.track_id.as_str(), moved.ch_offset.len()),
        ("in-3", 1)
    );
    assert_eq!(
        moved.src,
        Some(ClipSrc {
            track_id: "in-2".into(),
            ch: 1
        })
    );
    assert_eq!(s.project.clips[&stereo].ch_taken, [1]);
    // The sources: the stereo clip plays channel 0 only, the mono clip the file of in-2 channel 2.
    let src = clip_sources(&s.project, &s.project.clips[&stereo]);
    assert_eq!(
        src.iter()
            .map(|x| (x.slot.as_str(), x.channel, x.row))
            .collect::<Vec<_>>(),
        [("in-2", 0, 0)]
    );
    let src = clip_sources(&s.project, &moved);
    assert_eq!(
        src.iter()
            .map(|x| (x.slot.as_str(), x.channel, x.row))
            .collect::<Vec<_>>(),
        [("in-2", 1, 0)]
    );
    // Back into its own row: the channel returns to the stereo clip.
    run(
        &mut s,
        &lib,
        Op::Drop {
            id: moved.id.clone(),
            start: T0 + 100,
            track_id: "in-2".into(),
            ch: None,
            to_row: Some(1),
            copy: false,
        },
    );
    assert!(s.project.clips[&stereo].ch_taken.is_empty());
    assert_eq!(s.project.clips[&stereo].ch_offset, [0, 100]);
    assert!(!s.project.clips.contains_key(&moved.id));
    // A mono clip into a free row of a 5.1 block.
    let mono = clip_on(&s, "in-1", "a").id.clone();
    let o = run(
        &mut s,
        &lib,
        Op::Drop {
            id: mono,
            start: T0,
            track_id: "in-4".into(),
            ch: None,
            to_row: Some(2),
            copy: true,
        },
    );
    let c = &s.project.clips[&o.out.created[0]];
    assert_eq!(
        (c.ch_offset.len(), c.ch_taken.clone()),
        (6, vec![0, 1, 3, 4, 5])
    );
    let row = clip_sources(&s.project, c);
    assert_eq!(
        (row[0].slot.as_str(), row[0].channel, row[0].row),
        ("in-1", 0, 2)
    );
    // A second mono clip in the same row at the same time is busy; in another row it is fine.
    let b3 = clip_on(&s, "in-3", "b").id.clone();
    let e = err(
        &mut s,
        &lib,
        Op::Drop {
            id: b3.clone(),
            start: T0 + SEC,
            track_id: "in-4".into(),
            ch: None,
            to_row: Some(2),
            copy: true,
        },
    );
    assert!(
        matches!(
            e,
            ProjectError::Conflict {
                code: "target_busy",
                ..
            }
        ),
        "{e:?}"
    );
    run(
        &mut s,
        &lib,
        Op::Drop {
            id: b3,
            start: T0 + SEC,
            track_id: "in-4".into(),
            ch: None,
            to_row: Some(3),
            copy: true,
        },
    );
}

#[test]
fn a_refused_drop_leaves_everything_as_it_was() {
    let (mut s, lib) = rig();
    let before = s.project.clone();
    let mono = clip_on(&s, "in-1", "a").id.clone();
    // A mono clip does not go on a stereo track, and a stereo clip not on 5.1.
    for (clip, track) in [
        (mono.clone(), "in-2"),
        (clip_on(&s, "in-2", "a").id.clone(), "in-4"),
    ] {
        let e = err(
            &mut s,
            &lib,
            Op::Drop {
                id: clip,
                start: T0 + 99 * SEC,
                track_id: track.into(),
                ch: None,
                to_row: None,
                copy: false,
            },
        );
        assert!(
            matches!(
                e,
                ProjectError::Conflict {
                    code: "drop_refused",
                    ..
                }
            ),
            "{e:?}"
        );
    }
    assert_eq!(s.project, before);
    assert!(!s.can_undo());
    // A clip recorded in another format stays on its track.
    let id = clip_on(&s, "in-2", "a").id.clone();
    s.sync_inputs(&[
        input("in-1", "mono"),
        input("in-2", "5.1"),
        input("in-3", "mono"),
        input("in-4", "5.1"),
    ]);
    let e = err(
        &mut s,
        &lib,
        Op::Drop {
            id,
            start: T0 + 99 * SEC,
            track_id: "in-4".into(),
            ch: None,
            to_row: None,
            copy: false,
        },
    );
    assert!(matches!(
        e,
        ProjectError::Conflict {
            code: "drop_refused",
            ..
        }
    ));
}

#[test]
fn range_commands() {
    let (mut s, lib) = rig();
    // Mute 2 s..4 s of all tracks: the clips of take a are divided in three.
    let o = run(
        &mut s,
        &lib,
        Op::Range {
            op: RangeOp::Mute,
            a: T0 + 2 * SEC,
            b: T0 + 4 * SEC,
            track_ids: None,
        },
    );
    assert_eq!(o.out.created.len(), 2);
    assert_eq!(s.project.clips.values().filter(|c| c.muted).count(), 2);
    assert_eq!(
        s.project
            .clips
            .values()
            .filter(|c| c.take_id == "a" && c.track_id == "in-1")
            .count(),
        3
    );
    // Cut returns the pieces and makes a gap.
    let o = run(
        &mut s,
        &lib,
        Op::Range {
            op: RangeOp::Cut,
            a: T0 + 6 * SEC,
            b: T0 + 7 * SEC,
            track_ids: Some(ids(&["in-1"])),
        },
    );
    assert_eq!(o.out.removed.len(), 1);
    assert_eq!(
        (
            o.out.removed[0].start,
            o.out.removed[0].dur,
            o.out.removed[0].src_offset
        ),
        (T0 + 6 * SEC, SEC, 6 * SEC)
    );
    assert_eq!(
        s.project
            .clips
            .values()
            .filter(|c| c.take_id == "a" && c.track_id == "in-1")
            .count(),
        4
    );
    // Paste the piece elsewhere: the earliest clip starts at `at`.
    let o = run(
        &mut s,
        &lib,
        Op::Paste {
            clips: o.out.removed,
            at: T0 + 6 * SEC,
        },
    );
    assert_eq!(s.project.clips[&o.out.created[0]].start, T0 + 6 * SEC);
    // Copy changes nothing.
    let before = s.project.clone();
    let o = run(
        &mut s,
        &lib,
        Op::Range {
            op: RangeOp::Copy,
            a: T0,
            b: T0 + SEC,
            track_ids: None,
        },
    );
    assert_eq!((o.changed, o.out.removed.len()), (false, 2));
    assert_eq!(s.project, before);
    // Normalize: peak 0.5 -> gain = -0.1 - 20 log10(0.5) = +5.9 dB.
    let (mut s, lib) = rig();
    let o = run(
        &mut s,
        &lib,
        Op::Range {
            op: RangeOp::Normalize,
            a: T0 + SEC,
            b: T0 + 2 * SEC,
            track_ids: Some(ids(&["in-1"])),
        },
    );
    assert_eq!(s.project.clips[&o.out.created[0]].gain_db, 5.9);
    // Delete a range of an empty place: nothing, no step.
    let depth_before = s.can_undo();
    let o = run(
        &mut s,
        &lib,
        Op::Range {
            op: RangeOp::Delete,
            a: T0 + 500 * SEC,
            b: T0 + 501 * SEC,
            track_ids: None,
        },
    );
    assert!(!o.changed && depth_before);
    // Duplicate the range behind itself (on a free track area: in-3 has take b only).
    let o = run(
        &mut s,
        &lib,
        Op::Range {
            op: RangeOp::Duplicate,
            a: T0 + 22 * SEC,
            b: T0 + 24 * SEC,
            track_ids: Some(ids(&["in-3"])),
        },
    );
    assert_eq!(s.project.clips[&o.out.created[0]].start, T0 + 24 * SEC);
}

#[test]
fn envelopes_groups_tracks_markers() {
    let (mut s, lib) = rig();
    let o = run(
        &mut s,
        &lib,
        Op::EnvSet {
            a: 10,
            b: 1010,
            gain_db: Some(-1.0),
            fade_in: Some(900),
            fade_out: Some(900),
            in_shape: Some(FadeShape::Slow),
            out_shape: None,
        },
    );
    let e = &s.project.envs[&o.out.created[0]];
    assert_eq!(
        (e.gain_db, e.fade_in, e.fade_out, e.in_shape),
        (-1.0, 900, 100, FadeShape::Slow)
    );
    // The same range is changed, not doubled.
    let o = run(
        &mut s,
        &lib,
        Op::EnvSet {
            a: 10,
            b: 1010,
            gain_db: Some(2.0),
            fade_in: None,
            fade_out: None,
            in_shape: None,
            out_shape: None,
        },
    );
    assert!(o.out.created.is_empty() && s.project.envs.len() == 1);
    assert!(matches!(
        err(
            &mut s,
            &lib,
            Op::EnvSet {
                a: 5,
                b: 5,
                gain_db: None,
                fade_in: None,
                fade_out: None,
                in_shape: None,
                out_shape: None
            }
        ),
        ProjectError::Invalid(_)
    ));
    let id = s.project.envs.keys().next().unwrap().clone();
    run(&mut s, &lib, Op::EnvDelete { id });
    assert!(s.project.envs.is_empty());

    let g = run(
        &mut s,
        &lib,
        Op::CreateGroup {
            name: Some(" Drums ".into()),
            color: None,
        },
    )
    .out
    .created[0]
        .clone();
    assert_eq!(
        s.project.groups.iter().find(|x| x.id == g).unwrap().name,
        "Drums"
    );
    run(
        &mut s,
        &lib,
        Op::UpdateTrack {
            id: "in-2".into(),
            group_id: Some(g.clone()),
            index: None,
            color: Some(Some("#010203".into())),
            height: Some(Some(90)),
        },
    );
    assert_eq!(s.project.track("in-2").unwrap().group_id, g);
    assert!(matches!(
        err(&mut s, &lib, Op::DeleteGroup { id: g.clone() }),
        ProjectError::Conflict {
            code: "group_not_empty",
            ..
        }
    ));
    let first = s.project.groups[0].id.clone();
    run(
        &mut s,
        &lib,
        Op::UpdateTrack {
            id: "in-2".into(),
            group_id: Some(first.clone()),
            index: Some(0),
            color: None,
            height: None,
        },
    );
    assert_eq!(
        s.project
            .tracks
            .iter()
            .map(|t| t.id.as_str())
            .collect::<Vec<_>>(),
        ["in-2", "in-1", "in-3", "in-4"]
    );
    run(&mut s, &lib, Op::DeleteGroup { id: g });
    run(
        &mut s,
        &lib,
        Op::UpdateGroup {
            id: first,
            name: Some("Publikum".into()),
            color: None,
            index: Some(0),
        },
    );
    for bad in ["", "   ", "a\u{7}b"] {
        assert!(matches!(
            err(
                &mut s,
                &lib,
                Op::CreateGroup {
                    name: Some(bad.into()),
                    color: None
                }
            ),
            ProjectError::Invalid(_)
        ));
    }
    let m = run(
        &mut s,
        &lib,
        Op::AddMarker {
            t: T0,
            name: None,
            take_id: Some("a".into()),
        },
    )
    .out
    .created[0]
        .clone();
    assert_eq!(s.project.markers[&m].name, "Marker 1");
    run(
        &mut s,
        &lib,
        Op::UpdateMarker {
            id: m.clone(),
            t: Some(T0 + 5),
            name: Some("Intro".into()),
        },
    );
    assert_eq!(
        (s.project.markers[&m].t, s.project.markers[&m].name.as_str()),
        (T0 + 5, "Intro")
    );
    run(&mut s, &lib, Op::DeleteMarker { id: m });
    assert!(s.project.markers.is_empty());
}

#[test]
fn flags_are_not_undo_steps() {
    let (mut s, lib) = rig();
    assert!(!s.can_undo());
    run(
        &mut s,
        &lib,
        Op::TrackFlags {
            id: "in-2".into(),
            mute: Some(true),
            solo: Some(true),
            expanded: Some(true),
            folded: Some(true),
        },
    );
    let t = s.project.track("in-2").unwrap();
    assert!(t.mute && t.solo && t.expanded && t.folded);
    // A mono track cannot be expanded.
    run(
        &mut s,
        &lib,
        Op::TrackFlags {
            id: "in-1".into(),
            mute: None,
            solo: None,
            expanded: Some(true),
            folded: None,
        },
    );
    assert!(!s.project.track("in-1").unwrap().expanded);
    let gid = s.project.groups[0].id.clone();
    run(
        &mut s,
        &lib,
        Op::CollapseGroup {
            id: gid,
            collapsed: true,
        },
    );
    assert!(!s.can_undo());
    let lock = |o: Op| o.locked_in_show();
    assert!(!lock(Op::AddMarker {
        t: 0,
        name: None,
        take_id: None
    }));
    assert!(!lock(Op::UpdateMarker {
        id: "m".into(),
        t: None,
        name: Some("x".into())
    }));
    assert!(lock(Op::UpdateMarker {
        id: "m".into(),
        t: Some(1),
        name: None
    }));
    assert!(lock(Op::DeleteMarker { id: "m".into() }));
    assert!(lock(Op::Split {
        ids: vec![],
        at: 0,
        level: Level::Block
    }));
    assert!(!lock(Op::TrackFlags {
        id: "x".into(),
        mute: None,
        solo: None,
        expanded: None,
        folded: None
    }));
}

#[test]
fn a_take_goes_on_the_timeline_from_the_library_and_comes_off_again() {
    let (mut s, mut lib) = rig();
    // Take d (in-1 and in-2, 3 s) is in the library but not on the timeline.
    lib.takes.insert(
        "d".into(),
        take(
            "d",
            7,
            &[
                ("in-1", 1, 0, 3 * SEC as u64),
                ("in-2", 2, 0, 3 * SEC as u64),
                ("in-9", 1, 0, 100),
            ],
        ),
    );
    let o = run(
        &mut s,
        &lib,
        Op::TakeInsert {
            id: "d".into(),
            at: T0 + 50 * SEC,
            track_ids: None,
        },
    );
    assert_eq!(o.out.created.len(), 2); // in-9 has no track
    let c = clip_on(&s, "in-1", "d");
    assert_eq!(
        (c.start, c.dur, c.ref_align),
        (T0 + 50 * SEC, 3 * SEC, T0 + 50 * SEC)
    );
    // The place is taken now.
    let e = err(
        &mut s,
        &lib,
        Op::TakeInsert {
            id: "d".into(),
            at: T0 + 51 * SEC,
            track_ids: Some(ids(&["in-1"])),
        },
    );
    assert!(matches!(
        e,
        ProjectError::Conflict {
            code: "target_busy",
            ..
        }
    ));
    let e = err(
        &mut s,
        &lib,
        Op::TakeInsert {
            id: "d".into(),
            at: 1,
            track_ids: Some(ids(&["in-9"])),
        },
    );
    assert!(matches!(
        e,
        ProjectError::Conflict {
            code: "tracks_missing",
            ..
        }
    ));
    assert!(matches!(
        err(
            &mut s,
            &lib,
            Op::TakeInsert {
                id: "nope".into(),
                at: 1,
                track_ids: None
            }
        ),
        ProjectError::Conflict {
            code: "take_missing",
            ..
        }
    ));
    // Remove from the timeline; the take stays in the library; undo brings it back (5.2).
    run(&mut s, &lib, Op::TakeRemove { id: "d".into() });
    assert!(!s.project.clips.values().any(|c| c.take_id == "d"));
    assert!(lib.take("d").is_some());
    s.undo();
    assert_eq!(
        s.project
            .clips
            .values()
            .filter(|c| c.take_id == "d")
            .count(),
        2
    );
    // An unfinished take cannot be inserted.
    let mut open = take("e", 7, &[("in-1", 1, 0, 100)]);
    open.complete = false;
    lib.takes.insert("e".into(), open);
    assert!(matches!(
        err(
            &mut s,
            &lib,
            Op::TakeInsert {
                id: "e".into(),
                at: 1,
                track_ids: None
            }
        ),
        ProjectError::Conflict {
            code: "take_incomplete",
            ..
        }
    ));
}

#[test]
fn clips_outside_the_source_are_refused() {
    let (mut s, lib) = rig();
    let id = clip_on(&s, "in-1", "a").id.clone();
    let mut bad = s.project.clips[&id].clone();
    bad.id = String::new();
    bad.src_offset = 5 * SEC;
    bad.start = T0 + 100 * SEC;
    assert!(matches!(
        err(
            &mut s,
            &lib,
            Op::Paste {
                clips: vec![bad.clone()],
                at: T0 + 100 * SEC
            }
        ),
        ProjectError::Invalid(_)
    ));
    bad.src_offset = 0;
    bad.take_id = "ghost".into();
    assert!(matches!(
        err(
            &mut s,
            &lib,
            Op::Paste {
                clips: vec![bad],
                at: T0 + 100 * SEC
            }
        ),
        ProjectError::Conflict {
            code: "take_missing",
            ..
        }
    ));
    // The clip of the running take is not addressable.
    assert!(matches!(
        err(
            &mut s,
            &lib,
            Op::Delete {
                ids: ids(&["live-x-in-1"]),
                level: Level::Block
            }
        ),
        ProjectError::Conflict {
            code: "clip_recording",
            ..
        }
    ));
    assert!(matches!(
        err(
            &mut s,
            &lib,
            Op::Delete {
                ids: ids(&["nope"]),
                level: Level::Block
            }
        ),
        ProjectError::NotFound(_)
    ));
    assert!(matches!(
        err(
            &mut s,
            &lib,
            Op::Delete {
                ids: vec![],
                level: Level::Block
            }
        ),
        ProjectError::Invalid(_)
    ));
}

// ---- undo and redo ---------------------------------------------------------------------

#[test]
fn undo_after_any_command_gives_the_state_before_and_redo_the_state_after() {
    // A small deterministic generator drives many commands over the same project.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }
        fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
            &v[self.next() as usize % v.len()]
        }
    }
    let mut applied = 0;
    for seed in 1..=12u64 {
        let (mut s, lib) = rig();
        let initial = s.project.clone();
        let mut rng = Rng(seed * 7919);
        for _ in 0..60 {
            let mut clip_ids: Vec<String> = s.project.clips.keys().cloned().collect();
            clip_ids.push("none".into());
            let tracks: Vec<String> = s.project.tracks.iter().map(|t| t.id.clone()).collect();
            let c = rng.pick(&clip_ids).clone();
            let at = T0 + (rng.next() % 24) as i64 * SEC + (rng.next() % 1000) as i64;
            let level = *rng.pick(&[Level::Block, Level::Group, Level::Channel]);
            let op = match rng.next() % 13 {
                0 => Op::Split {
                    ids: vec![c],
                    at,
                    level,
                },
                1 => Op::Delete {
                    ids: vec![c],
                    level,
                },
                2 => Op::Duplicate {
                    ids: vec![c],
                    level,
                },
                3 => Op::Move {
                    ids: vec![c],
                    delta: (rng.next() % 30) as i64 * SEC - 10 * SEC,
                    copy: rng.next().is_multiple_of(3),
                    level,
                },
                4 => Op::Trim {
                    id: c,
                    edge: *rng.pick(&[Edge::Start, Edge::End]),
                    to: at,
                    level,
                },
                5 => Op::Patch {
                    ids: vec![c],
                    level,
                    patch: ClipPatch {
                        gain_db: Some((rng.next() % 10) as f64 - 5.0),
                        ..Default::default()
                    },
                },
                6 => Op::Drop {
                    id: c,
                    start: at,
                    track_id: rng.pick(&tracks).clone(),
                    ch: *rng.pick(&[None, Some(0), Some(1)]),
                    to_row: *rng.pick(&[None, None, Some(2)]),
                    copy: rng.next().is_multiple_of(2),
                },
                7 => Op::Range {
                    op: *rng.pick(&[
                        RangeOp::Mute,
                        RangeOp::Cut,
                        RangeOp::Delete,
                        RangeOp::Normalize,
                        RangeOp::Duplicate,
                    ]),
                    a: at,
                    b: at + (1 + rng.next() % 4) as i64 * SEC,
                    track_ids: None,
                },
                8 => Op::Sync { id: c },
                9 => Op::AddMarker {
                    t: at,
                    name: None,
                    take_id: None,
                },
                10 => Op::CreateGroup {
                    name: None,
                    color: None,
                },
                11 => Op::UpdateTrack {
                    id: rng.pick(&tracks).clone(),
                    group_id: None,
                    index: Some((rng.next() % 3) as usize),
                    color: None,
                    height: Some(Some(50)),
                },
                _ => Op::TakeMeta {
                    id: "a".into(),
                    name: None,
                    note: None,
                    bad: Some(rng.next().is_multiple_of(2)),
                    color: None,
                },
            };
            let before = s.project.clone();
            let Ok(o) = s.apply(&op, &lib, None, Instant::now()) else {
                assert_eq!(
                    s.project, before,
                    "a failed command changed the project: {op:?}"
                );
                continue;
            };
            if !o.changed {
                assert_eq!(s.project, before);
                continue;
            }
            applied += 1;
            let after = s.project.clone();
            s.undo();
            // The id counter only grows; everything else is as before.
            s.project.next_id = before.next_id;
            assert_eq!(s.project, before, "undo of {op:?}");
            s.redo();
            s.project.next_id = after.next_id;
            assert_eq!(s.project, after, "redo of {op:?}");
        }
        // Undoing every step leaves the initial clips, groups and markers.
        while s.can_undo() {
            s.undo();
        }
        assert_eq!(s.project.clips, initial.clips, "seed {seed}");
        assert_eq!(s.project.markers, initial.markers);
        assert_eq!(s.project.groups, initial.groups);
        assert_eq!(s.project.envs, initial.envs);
    }
    assert!(
        applied > 150,
        "only {applied} commands were applied; the generator is too timid"
    );
}

#[test]
fn a_new_step_clears_redo_and_undo_is_limited_to_the_depth() {
    let (mut s, lib) = rig();
    let id = clip_on(&s, "in-1", "a").id.clone();
    run(
        &mut s,
        &lib,
        Op::Patch {
            ids: vec![id.clone()],
            level: Level::Block,
            patch: ClipPatch {
                gain_db: Some(1.0),
                ..Default::default()
            },
        },
    );
    s.undo();
    assert!(s.can_redo());
    run(
        &mut s,
        &lib,
        Op::Patch {
            ids: vec![id.clone()],
            level: Level::Block,
            patch: ClipPatch {
                gain_db: Some(2.0),
                ..Default::default()
            },
        },
    );
    assert!(!s.can_redo());
    assert!(!s.redo().changed);
    for i in 0..(super::history::HISTORY_DEPTH + 20) {
        run(
            &mut s,
            &lib,
            Op::Patch {
                ids: vec![id.clone()],
                level: Level::Block,
                patch: ClipPatch {
                    gain_db: Some((i % 10) as f64),
                    ..Default::default()
                },
            },
        );
    }
    let mut n = 0;
    while s.undo().changed {
        n += 1;
    }
    assert_eq!(n, super::history::HISTORY_DEPTH);
}

#[test]
fn steps_with_the_same_key_within_a_second_are_one_step() {
    let (mut s, lib) = rig();
    let id = clip_on(&s, "in-1", "a").id.clone();
    let t = Instant::now();
    let original = s.project.clone();
    for i in 1..=5 {
        s.apply(
            &Op::Move {
                ids: vec![id.clone()],
                delta: SEC * i,
                copy: false,
                level: Level::Block,
            },
            &lib,
            Some("drag"),
            t + Duration::from_millis(100 * i as u64),
        )
        .unwrap();
    }
    assert_eq!(s.project.clips[&id].start, T0 + SEC * 15);
    s.undo();
    assert_eq!(s.project, original);
    assert!(!s.can_undo());
    s.redo();
    assert_eq!(s.project.clips[&id].start, T0 + SEC * 15);
    // Another key, or a pause longer than a second, is a new step.
    s.apply(
        &Op::Move {
            ids: vec![id.clone()],
            delta: SEC,
            copy: false,
            level: Level::Block,
        },
        &lib,
        Some("other"),
        t + Duration::from_millis(700),
    )
    .unwrap();
    s.apply(
        &Op::Move {
            ids: vec![id.clone()],
            delta: SEC,
            copy: false,
            level: Level::Block,
        },
        &lib,
        Some("other"),
        t + Duration::from_millis(3000),
    )
    .unwrap();
    s.undo();
    s.undo();
    assert_eq!(s.project.clips[&id].start, T0 + SEC * 15);
    s.undo();
    assert_eq!(s.project, original);
}

#[test]
fn undo_does_not_touch_what_the_step_did_not_change() {
    let (mut s, mut lib) = rig();
    let id = clip_on(&s, "in-1", "a").id.clone();
    run(
        &mut s,
        &lib,
        Op::Patch {
            ids: vec![id.clone()],
            level: Level::Block,
            patch: ClipPatch {
                gain_db: Some(3.0),
                ..Default::default()
            },
        },
    );
    // A new take is recorded after the step.
    let n = take("n", (T0 + 100 * SEC) as u64, &[("in-1", 1, 0, SEC as u64)]);
    lib.takes.insert("n".into(), n.clone());
    s.place_take(&n, Instant::now()).unwrap();
    s.undo();
    assert_eq!(s.project.clips[&id].gain_db, 0.0);
    assert!(
        s.project.clips.values().any(|c| c.take_id == "n"),
        "the recording stays"
    );
}

#[test]
fn deleting_a_take_removes_it_from_the_project_and_from_the_steps() {
    let (mut s, lib) = rig();
    let id = clip_on(&s, "in-1", "a").id.clone();
    run(
        &mut s,
        &lib,
        Op::Split {
            ids: vec![id.clone()],
            at: T0 + SEC,
            level: Level::Block,
        },
    );
    run(
        &mut s,
        &lib,
        Op::Delete {
            ids: vec![id.clone()],
            level: Level::Block,
        },
    );
    run(
        &mut s,
        &lib,
        Op::TakeMeta {
            id: "a".into(),
            name: Some(Some("x".into())),
            note: None,
            bad: None,
            color: None,
        },
    );
    let d = s.forget_take("a").unwrap();
    assert!(d.clips.0.values().all(Option::is_none));
    assert!(!s.project.clips.values().any(|c| c.take_id == "a"));
    assert!(!s.project.takes.contains_key("a"));
    while s.undo().changed {}
    assert!(
        !s.project.clips.values().any(|c| c.take_id == "a"),
        "undo must not bring it back"
    );
    assert!(s.project.clips.values().any(|c| c.take_id == "b"));
}

// ---- file --------------------------------------------------------------------------------

#[test]
fn the_project_file_round_trips_and_is_checked() {
    let (mut s, lib) = rig();
    let id = clip_on(&s, "in-1", "a").id.clone();
    run(
        &mut s,
        &lib,
        Op::Patch {
            ids: vec![id],
            level: Level::Block,
            patch: ClipPatch {
                gain_db: Some(-2.5),
                bad: Some(Some(false)),
                color: Some(Some("#abcdef".into())),
                ..Default::default()
            },
        },
    );
    run(
        &mut s,
        &lib,
        Op::AddMarker {
            t: 5,
            name: Some("M".into()),
            take_id: None,
        },
    );
    run(
        &mut s,
        &lib,
        Op::EnvSet {
            a: 1,
            b: 100,
            gain_db: Some(1.0),
            fade_in: None,
            fade_out: None,
            in_shape: None,
            out_shape: None,
        },
    );
    let file = s.project.to_file();
    let json = serde_json::to_string(&file).unwrap();
    let back: ProjectFile = serde_json::from_str(&json).unwrap();
    assert_eq!(Project::from_file(back).unwrap(), s.project);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["format"], "arec-project");
    assert!(v["clips"][0]["trackId"].as_str().is_some());
    assert!(v["clips"][0].get("srcOffset").is_some() && v["clips"][0].get("chOffset").is_some());
    // The counter is restored above the highest id in the file.
    let mut f = s.project.to_file();
    f.next_id = 0;
    let p = Project::from_file(f).unwrap();
    assert!(p.next_id >= s.project.next_id - 1);

    let mut bad = s.project.to_file();
    bad.version = 2;
    assert!(Project::from_file(bad).unwrap_err().contains("version 2"));
    let mut bad = s.project.to_file();
    bad.format = "other".into();
    assert!(Project::from_file(bad).is_err());
    let mut bad = s.project.to_file();
    bad.clips[0].track_id = "in-77".into();
    assert!(Project::from_file(bad).unwrap_err().contains("in-77"));
    let mut bad = s.project.to_file();
    bad.clips[0].ch_offset.push(0);
    assert!(Project::from_file(bad).unwrap_err().contains("chOffset"));
    let mut bad = s.project.to_file();
    bad.tracks[0].format = "7.1.4".into();
    bad.tracks[1].format = "n64".into();
    assert!(Project::from_file(bad).unwrap_err().contains("channels"));
    let mut bad = s.project.to_file();
    bad.tracks[0].group_id = "none".into();
    assert!(Project::from_file(bad).is_err());
    let mut bad = s.project.to_file();
    let dup = bad.clips[0].clone();
    bad.clips.push(dup);
    assert!(Project::from_file(bad).unwrap_err().contains("duplicate"));
}

#[test]
fn saving_and_loading_and_a_file_that_cannot_be_used() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state").join(PROJECT_FILE);
    let (s, _) = Store::load(&path);
    assert!(s.project.clips.is_empty());
    let (mut s, lib) = rig();
    let (rev, file) = s.snapshot();
    assert!(s.dirty());
    Store::write(&path, &file).unwrap();
    s.mark_saved(rev);
    assert!(!s.dirty());
    let (loaded, warn) = Store::load(&path);
    assert!(warn.is_none());
    assert_eq!(loaded.project, s.project);
    run(
        &mut s,
        &lib,
        Op::AddMarker {
            t: 1,
            name: None,
            take_id: None,
        },
    );
    assert!(s.dirty());

    // Newer version: moved aside, not overwritten, and an empty project.
    let mut newer = file.clone();
    newer.version = 9;
    std::fs::write(&path, serde_json::to_vec(&newer).unwrap()).unwrap();
    let (e, warn) = Store::load(&path);
    assert!(e.project.clips.is_empty());
    assert!(warn.unwrap().contains("version 9"));
    assert!(!path.exists());
    let aside: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|f| f.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("project.json.unreadable-"))
        .collect();
    assert_eq!(aside.len(), 1);
    // Garbage too.
    std::fs::write(&path, b"{").unwrap();
    assert!(Store::load(&path).1.is_some());
}
