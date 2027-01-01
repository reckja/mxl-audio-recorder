use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use uuid::Uuid;

use super::testing::{FakeFactory, FakeFlow};
use super::*;

const EPOCH: u64 = 1_000_000_000_000_000_000;

struct Rig {
    engine: Engine,
    clock: Arc<MonotonicClock>,
    factory: Arc<FakeFactory>,
    dir: tempfile::TempDir,
    domain: Uuid,
}

fn rig_with(edit: impl FnOnce(&mut EngineConfig)) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let clock = Arc::new(MonotonicClock::new(EPOCH));
    let factory = Arc::new(FakeFactory::default());
    let mut cfg = EngineConfig::new(dir.path().join("library"));
    cfg.flush_interval = Duration::from_millis(100);
    edit(&mut cfg);
    let engine = Engine::new(cfg, factory.clone(), clock.clone());
    Rig {
        engine,
        clock,
        factory,
        dir,
        domain: Uuid::new_v4(),
    }
}

fn rig() -> Rig {
    rig_with(|_| {})
}

impl Rig {
    fn flow(&self, channels: usize) -> (Uuid, Arc<FakeFlow>) {
        let id = Uuid::new_v4();
        let f = FakeFlow::new(self.clock.clone(), channels);
        self.factory.add(self.domain, id, f.clone());
        (id, f)
    }

    fn attach(&self, slot: &str, channels: usize) -> (Uuid, Arc<FakeFlow>) {
        let (id, f) = self.flow(channels);
        let info = self.engine.attach(slot, self.domain, id).unwrap();
        assert_eq!(info.channels, channels);
        (id, f)
    }

    fn take_dir(&self, id: &str) -> std::path::PathBuf {
        self.dir.path().join("library").join(id)
    }
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn read_wav(p: &Path) -> Vec<f32> {
    hound::WavReader::open(p)
        .unwrap()
        .samples::<f32>()
        .map(|s| s.unwrap())
        .collect()
}

fn bext_time_reference(p: &Path) -> u64 {
    let b = std::fs::read(p).unwrap();
    let pos = b.windows(4).position(|w| w == b"bext").unwrap() + 8;
    let lo = u32::from_le_bytes(b[pos + 338..pos + 342].try_into().unwrap());
    let hi = u32::from_le_bytes(b[pos + 342..pos + 346].try_into().unwrap());
    (u64::from(hi) << 32) | u64::from(lo)
}

#[test]
fn a_take_records_every_channel_sample_exactly() {
    let r = rig();
    let (_, f2) = r.attach("a", 2);
    let (_, f1) = r.attach("b", 1);
    r.engine.set_armed("a", true).unwrap();
    r.engine.set_armed("b", true).unwrap();
    sleep(200);
    r.engine
        .start_take(TakeId::new("take-1").unwrap(), "Take 1")
        .unwrap();
    sleep(1500);
    let s = r.engine.stop_take().unwrap();
    assert_eq!(s.files.len(), 3);
    let dir = r.take_dir("take-1");
    assert_eq!(s.dir, dir);
    for (slot, ch, flow, fc) in [("a", 1, &f2, 0), ("a", 2, &f2, 1), ("b", 1, &f1, 0)] {
        let p = dir.join(format!("{slot}_{ch:02}.wav"));
        let data = read_wav(&p);
        assert!(data.len() > 48_000, "{} frames", data.len());
        assert_eq!(bext_time_reference(&p), s.start_index);
        for (k, v) in data.iter().enumerate() {
            assert_eq!(
                *v,
                flow.sample(fc, s.start_index + k as u64),
                "{slot} {ch} {k}"
            );
        }
    }
    // Both channels of a slot have the same length.
    assert_eq!(
        read_wav(&dir.join("a_01.wav")).len(),
        read_wav(&dir.join("a_02.wav")).len()
    );
    let st = r.engine.status();
    assert!(st.take.is_none());
    assert_eq!(st.connected_channels, 3);
    assert_eq!(st.slots.iter().map(|s| s.gap_frames).sum::<u64>(), 0);
}

#[test]
fn stop_closes_the_headers_and_writes_the_manifest() {
    let r = rig();
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    r.engine.start_take(TakeId::new("t").unwrap(), "T").unwrap();
    sleep(400);
    let s = r.engine.stop_take().unwrap();
    let p = r.take_dir("t").join("a_01.wav");
    let rd = hound::WavReader::open(&p).unwrap();
    assert_eq!(u64::from(rd.len()), s.files[0].frames);
    assert!(s.files[0].frames > 10_000);
    let m: serde_json::Value =
        serde_json::from_slice(&std::fs::read(r.take_dir("t").join("take.json")).unwrap()).unwrap();
    assert_eq!(m["complete"], true);
    assert_eq!(m["files"][0]["file"], "a_01.wav");
    assert_eq!(m["start_index"], s.start_index);
    assert_eq!(r.engine.stop_take(), Err(Error::NotRecording));
}

#[test]
fn a_running_take_has_readable_headers_before_stop() {
    let r = rig();
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    r.engine.start_take(TakeId::new("t").unwrap(), "T").unwrap();
    sleep(1000);
    // The flush interval is 100 ms: the header reflects most of the audio already.
    let n = hound::WavReader::open(r.take_dir("t").join("a_01.wav"))
        .unwrap()
        .len();
    assert!(n > 20_000, "{n}");
    r.engine.stop_take().unwrap();
}

#[test]
fn a_source_outage_is_counted_and_silent_in_the_file() {
    let r = rig();
    let (_, f) = r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    sleep(150);
    r.engine
        .start_take(TakeId::new("gap").unwrap(), "Gap")
        .unwrap();
    sleep(400);
    f.set_outage(true);
    sleep(500);
    f.set_outage(false);
    sleep(600);
    let s = r.engine.stop_take().unwrap();
    let st = r.engine.status();
    assert_eq!(st.slots[0].gap_events, 1);
    let gap = st.slots[0].gap_frames;
    assert!(gap > 48_000 * 3 / 10, "{gap}");
    let data = read_wav(&r.take_dir("gap").join("a_01.wav"));
    let zeros = data.iter().filter(|v| **v == 0.0).count() as u64;
    // Frames are silent in the file exactly where the counter says (the sine has a
    // few exact zeros of its own: one per 24 samples).
    let sine_zeros = data.len() as u64 / 24 + 2;
    assert!(zeros >= gap, "zeros {zeros} gap {gap}");
    assert!(zeros <= gap + sine_zeros + 1000, "zeros {zeros} gap {gap}");
    // Outside the gap the data is exact and on the timeline.
    let (mut good, mut bad) = (0, 0);
    for (k, v) in data.iter().enumerate() {
        if *v != 0.0 {
            if *v == f.sample(0, s.start_index + k as u64) {
                good += 1
            } else {
                bad += 1
            }
        }
    }
    assert_eq!(bad, 0);
    assert!(good > 48_000 / 2);
}

#[test]
fn files_split_at_the_size_limit_without_losing_a_sample() {
    // Header is about 1 KiB; allow ~6000 frames per file.
    let r = rig_with(|c| c.max_file_bytes = 25_000);
    let (_, f) = r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    r.engine
        .start_take(TakeId::new("split").unwrap(), "Split")
        .unwrap();
    sleep(1500);
    let s = r.engine.stop_take().unwrap();
    let mut files: Vec<&TakeFile> = s.files.iter().collect();
    files.sort_by_key(|f| f.part);
    assert!(files.len() >= 8, "{} parts", files.len());
    assert_eq!(files[0].file, "a_01.wav");
    assert_eq!(files[1].file, "a_01_p2.wav");
    let mut expect_start = s.start_index;
    for part in files {
        let p = r.take_dir("split").join(&part.file);
        assert!(std::fs::metadata(&p).unwrap().len() <= 25_000);
        assert_eq!(part.start_index, expect_start, "{}", part.file);
        assert_eq!(bext_time_reference(&p), expect_start);
        let data = read_wav(&p);
        assert_eq!(data.len() as u64, part.frames);
        for (k, v) in data.iter().enumerate() {
            assert_eq!(*v, f.sample(0, expect_start + k as u64));
        }
        expect_start += part.frames;
    }
}

#[test]
fn the_sum_of_channels_is_limited_to_64() {
    let r = rig();
    for i in 0..4 {
        r.attach(&format!("s{i}"), 16);
    }
    let (id, _) = r.flow(1);
    assert_eq!(
        r.engine.attach("extra", r.domain, id),
        Err(Error::TooManyChannels {
            requested: 1,
            connected: 64
        })
    );
    // Replacing a connection counts the new width, not both.
    let (id, _) = r.flow(8);
    assert_eq!(r.engine.attach("s0", r.domain, id).unwrap().channels, 8);
    r.attach("extra", 8);
    assert_eq!(r.engine.status().connected_channels, 64);
    r.engine.detach("s1").unwrap();
    assert_eq!(r.engine.status().connected_channels, 48);
}

#[test]
fn a_flow_wider_than_64_is_refused() {
    let r = rig();
    let (id, _) = r.flow(65);
    assert!(matches!(
        r.engine.attach("a", r.domain, id),
        Err(Error::TooManyChannels { .. })
    ));
}

#[test]
fn bad_keys_and_unknown_flows_are_errors() {
    let r = rig();
    let (id, _) = r.flow(1);
    assert!(matches!(
        r.engine.attach("../x", r.domain, id),
        Err(Error::InvalidKey(_))
    ));
    assert!(matches!(
        r.engine.attach("a", r.domain, Uuid::new_v4()),
        Err(Error::Open(OpenError::FlowNotFound(_)))
    ));
    assert!(TakeId::new("a/b").is_err());
    assert!(TakeId::new("").is_err());
}

#[test]
fn a_take_needs_an_armed_connected_slot_and_a_new_directory() {
    let r = rig();
    assert_eq!(
        r.engine.start_take(TakeId::new("x").unwrap(), "x"),
        Err(Error::NothingArmed)
    );
    r.engine.set_armed("ghost", true).unwrap(); // armed, not connected
    assert_eq!(
        r.engine.start_take(TakeId::new("x").unwrap(), "x"),
        Err(Error::NothingArmed)
    );
    assert_eq!(r.engine.status().armed_unconnected, 1);
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    r.engine.start_take(TakeId::new("x").unwrap(), "x").unwrap();
    assert_eq!(
        r.engine.start_take(TakeId::new("y").unwrap(), "y"),
        Err(Error::AlreadyRecording)
    );
    r.engine.stop_take().unwrap();
    assert!(matches!(
        r.engine.start_take(TakeId::new("x").unwrap(), "x"),
        Err(Error::TakeExists(_))
    ));
}

#[test]
fn an_unconnected_armed_slot_does_not_block_recording_and_attaches_armed() {
    let r = rig();
    r.engine.set_armed("late", true).unwrap();
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    r.engine.start_take(TakeId::new("t").unwrap(), "t").unwrap();
    sleep(300);
    // The slot connects during the take and is already armed: it starts recording.
    let (_, f) = r.attach("late", 1);
    sleep(700);
    let s = r.engine.stop_take().unwrap();
    let late = s.files.iter().find(|f| f.slot == "late").unwrap();
    assert!(late.start_index > s.start_index);
    assert!(late.frames > 10_000);
    let data = read_wav(&r.take_dir("t").join("late_01.wav"));
    for (k, v) in data.iter().enumerate() {
        assert_eq!(*v, f.sample(0, late.start_index + k as u64));
    }
}

#[test]
fn arming_and_disarming_during_a_take_opens_and_closes_files() {
    let r = rig();
    r.attach("a", 1);
    r.attach("b", 1);
    r.engine.set_armed("a", true).unwrap();
    r.engine.start_take(TakeId::new("t").unwrap(), "t").unwrap();
    sleep(300);
    r.engine.set_armed("b", true).unwrap();
    sleep(300);
    r.engine.set_armed("b", false).unwrap();
    sleep(200);
    r.engine.set_armed("b", true).unwrap(); // second part for b
    sleep(300);
    let s = r.engine.stop_take().unwrap();
    let b: Vec<_> = s.files.iter().filter(|f| f.slot == "b").collect();
    assert_eq!(b.len(), 2, "{b:?}");
    assert_eq!(b[0].file, "b_01.wav");
    assert_eq!(b[1].file, "b_01_p2.wav");
    assert!(b[1].start_index > b[0].start_index + b[0].frames);
    assert!(s.files.iter().any(|f| f.slot == "a"));
}

#[test]
fn a_recording_slot_cannot_be_reconnected() {
    let r = rig();
    r.attach("a", 1);
    r.attach("idle", 1);
    r.engine.set_armed("a", true).unwrap();
    r.engine.start_take(TakeId::new("t").unwrap(), "t").unwrap();
    let (id, _) = r.flow(1);
    assert_eq!(r.engine.detach("a"), Err(Error::Busy("a".into())));
    assert_eq!(
        r.engine.attach("a", r.domain, id),
        Err(Error::Busy("a".into()))
    );
    // A slot that is not armed can change during the take.
    r.engine.detach("idle").unwrap();
    r.engine.stop_take().unwrap();
    r.engine.detach("a").unwrap();
}

#[test]
fn meters_and_status_report_levels_and_buffer_fill() {
    let r = rig();
    let (_, f) = r.attach("a", 2);
    r.engine.set_armed("a", true).unwrap();
    r.engine.start_take(TakeId::new("t").unwrap(), "t").unwrap();
    sleep(500);
    let m = r.engine.meters();
    assert_eq!(m.slots.len(), 1);
    assert_eq!(m.slots[0].channels.len(), 2);
    for (c, l) in m.slots[0].channels.iter().enumerate() {
        assert!((l.peak - f.amplitude(c)).abs() < 0.02, "{l:?}");
        assert!((l.rms - f.amplitude(c) / 2f32.sqrt()).abs() < 0.02, "{l:?}");
    }
    assert!((to_dbfs(0.5) + 6.02).abs() < 0.01);
    let st = r.engine.status();
    assert!(st.take.is_some());
    assert!(st.slots[0].signal);
    assert!(st.slots[0].recorded_frames > 0);
    assert!(st.write_buffer_fill < 0.5, "{}", st.write_buffer_fill);
    assert!(st.free_bytes.is_some());
    assert!(!st.realtime.is_realtime());
    r.engine.stop_take().unwrap();
}

#[test]
fn shutdown_completes_a_running_take() {
    let r = rig();
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    r.engine.start_take(TakeId::new("t").unwrap(), "t").unwrap();
    sleep(500);
    r.engine.shutdown();
    let p = r.take_dir("t").join("a_01.wav");
    let rd = hound::WavReader::open(&p).unwrap();
    assert!(rd.len() > 10_000);
    let m: serde_json::Value =
        serde_json::from_slice(&std::fs::read(r.take_dir("t").join("take.json")).unwrap()).unwrap();
    assert_eq!(m["complete"], true);
    r.engine.shutdown(); // idempotent
}

#[test]
fn dropping_the_engine_closes_the_files_too() {
    let r = rig();
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    r.engine.start_take(TakeId::new("t").unwrap(), "t").unwrap();
    sleep(400);
    let dir = r.take_dir("t");
    let Rig {
        engine, dir: _keep, ..
    } = r;
    drop(engine);
    assert!(hound::WavReader::open(dir.join("a_01.wav")).unwrap().len() > 5_000);
}

#[test]
fn rt_priority_is_reported_in_the_status() {
    // Priority 1 works with CAP_SYS_NICE (or root) and fails otherwise; both outcomes
    // must show up in the status and never break attaching.
    let r = rig_with(|c| c.rt_priority = Some(1));
    r.attach("a", 1);
    sleep(200);
    let rt = r.engine.realtime_status();
    assert_eq!(rt.requested, Some(1));
    assert_eq!(rt.threads_ok + rt.threads_failed, 1);
    assert_eq!(rt.is_realtime(), rt.threads_failed == 0);
    if rt.threads_failed > 0 {
        assert!(rt.last_error.is_some());
    }
}

#[test]
fn armed_and_recording_can_be_queried_cheaply() {
    let r = rig();
    r.attach("a", 1);
    assert!(!r.engine.slot_armed("a"));
    assert!(!r.engine.slot_armed("unknown"));
    assert!(!r.engine.is_recording());
    r.engine.set_armed("a", true).unwrap();
    assert!(r.engine.slot_armed("a"));
    r.engine.start_take(TakeId::new("t").unwrap(), "t").unwrap();
    assert!(r.engine.is_recording());
    r.engine.stop_take().unwrap();
    assert!(!r.engine.is_recording());
}

#[test]
fn forgetting_a_slot_removes_it_from_the_status_unless_it_records() {
    let r = rig();
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    r.engine.start_take(TakeId::new("t").unwrap(), "t").unwrap();
    assert_eq!(r.engine.forget_slot("a"), Err(Error::Busy("a".into())));
    r.engine.stop_take().unwrap();
    r.engine.forget_slot("a").unwrap();
    assert!(r.engine.status().slots.is_empty());
    assert!(!r.engine.slot_armed("a"));
    // Unknown slots are fine.
    r.engine.forget_slot("a").unwrap();
}

#[test]
fn an_unavailable_factory_gives_a_clear_reason() {
    let f = super::libmxl::UnavailableFactory::new("cannot load libmxl.so.1: not found");
    let e = match f.open(Uuid::new_v4(), Uuid::new_v4()) {
        Ok(_) => panic!("must not open"),
        Err(e) => e,
    };
    assert_eq!(e.to_string(), "cannot load libmxl.so.1: not found");
    // An engine on it still arms and names slots, but cannot connect or record.
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::new(
        EngineConfig::new(dir.path().join("lib")),
        Arc::new(f),
        Arc::new(MonotonicClock::new(EPOCH)),
    );
    engine.set_armed("a", true).unwrap();
    assert!(engine.attach("a", Uuid::new_v4(), Uuid::new_v4()).is_err());
    assert_eq!(
        engine.start_take(TakeId::new("t").unwrap(), "t"),
        Err(Error::NothingArmed)
    );
}

// ---- ring recording (SPECIFICATION.md 3.1) ---------------------------------------------

fn ring_spec(limit: Limit, protect: bool, seg: u64) -> RingSpec {
    RingSpec {
        limit,
        protect,
        segment_frames: Some(seg),
    }
}

fn manifest(r: &Rig, id: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(r.take_dir(id).join("take.json")).unwrap()).unwrap()
}

/// Files of the channel of a slot in the take directory, by start index.
fn parts(r: &Rig, id: &str) -> Vec<(u64, std::path::PathBuf)> {
    let mut v: Vec<(u64, std::path::PathBuf)> = std::fs::read_dir(r.take_dir(id))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "wav"))
        .map(|p| (bext_time_reference(&p), p))
        .collect();
    v.sort();
    v
}

#[test]
fn ring_segments_join_without_a_missing_or_doubled_sample() {
    let r = rig();
    let (_, f) = r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    sleep(150);
    r.engine
        .start_take_with(
            TakeId::new("ring").unwrap(),
            "Ring",
            Some(ring_spec(Limit::Frames(10_000_000), true, 12_000)),
        )
        .unwrap();
    sleep(1600);
    let s = r.engine.stop_take().unwrap();
    let files = parts(&r, "ring");
    assert!(files.len() >= 4, "{} parts", files.len());
    // Every part but the last is exactly one segment long and starts on the grid.
    let mut next = s.start_index;
    let mut all = Vec::new();
    for (i, (start, p)) in files.iter().enumerate() {
        assert_eq!(*start, next, "part {i} starts where the previous ended");
        let data = read_wav(p);
        if i + 1 < files.len() {
            assert_eq!(data.len(), 12_000, "part {i}");
        }
        next += data.len() as u64;
        all.extend(data);
    }
    for (k, v) in all.iter().enumerate() {
        assert_eq!(*v, f.sample(0, s.start_index + k as u64), "sample {k}");
    }
    let m = manifest(&r, "ring");
    assert_eq!(m["ring"], true);
    assert_eq!(m["segment_frames"], 12_000);
    assert_eq!(m["files"].as_array().unwrap().len(), files.len());
}

#[test]
fn a_time_limit_deletes_the_oldest_whole_segments() {
    let r = rig();
    let (_, f) = r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    sleep(150);
    r.engine
        .start_take_with(
            TakeId::new("ring").unwrap(),
            "Ring",
            Some(ring_spec(Limit::Frames(36_000), true, 12_000)),
        )
        .unwrap();
    sleep(2400);
    let live = r.engine.ring_status();
    assert!(live.active);
    assert!(live.window_frames <= 36_000, "{live:?}");
    assert!(live.pruned_segments >= 2, "{live:?}");
    let s = r.engine.stop_take().unwrap();
    let files = parts(&r, "ring");
    // The window never exceeds the limit and the first segments are gone.
    let total: u64 = files.iter().map(|(_, p)| read_wav(p).len() as u64).sum();
    assert!(total <= 36_000, "{total}");
    assert!(
        total >= 24_000,
        "the window keeps at least limit minus a segment: {total}"
    );
    assert!(files[0].0 > s.start_index);
    assert_eq!((files[0].0 - s.start_index) % 12_000, 0);
    // What is left is intact and contiguous.
    let mut next = files[0].0;
    for (start, p) in &files {
        assert_eq!(*start, next);
        for (k, v) in read_wav(p).iter().enumerate() {
            assert_eq!(*v, f.sample(0, start + k as u64));
        }
        next += read_wav(p).len() as u64;
    }
    // The manifest lists only what is on disk.
    let m = manifest(&r, "ring");
    assert_eq!(m["complete"], true);
    assert_eq!(m["files"].as_array().unwrap().len(), files.len());
    assert!(!r.take_dir("ring").join("a_01.wav").exists());
    assert!(!r.engine.ring_status().active);
}

#[test]
fn a_size_limit_counts_the_bytes_of_the_files() {
    let r = rig();
    r.attach("a", 2);
    r.engine.set_armed("a", true).unwrap();
    sleep(150);
    // 2 channels x 12000 frames x 4 bytes = 96000 bytes of samples per segment.
    r.engine
        .start_take_with(
            TakeId::new("ring").unwrap(),
            "Ring",
            Some(ring_spec(Limit::Bytes(320_000), true, 12_000)),
        )
        .unwrap();
    sleep(2400);
    r.engine.stop_take().unwrap();
    let bytes: u64 = parts(&r, "ring")
        .iter()
        .map(|(_, p)| std::fs::metadata(p).unwrap().len())
        .sum();
    assert!(bytes <= 320_000, "{bytes}");
    assert!(r.engine.ring_status().pruned_segments >= 1);
}

#[test]
fn a_take_that_is_not_a_ring_take_is_never_touched() {
    let r = rig();
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    sleep(150);
    r.engine
        .start_take(TakeId::new("plain").unwrap(), "P")
        .unwrap();
    sleep(600);
    r.engine.stop_take().unwrap();
    let before = parts(&r, "plain").len();
    r.engine
        .start_take_with(
            TakeId::new("ring").unwrap(),
            "Ring",
            Some(ring_spec(Limit::Frames(12_000), false, 6_000)),
        )
        .unwrap();
    sleep(1200);
    r.engine.stop_take().unwrap();
    assert_eq!(parts(&r, "plain").len(), before);
    assert_eq!(manifest(&r, "plain")["complete"], true);
}

#[test]
fn an_older_ring_take_goes_first_and_disappears_with_its_last_segment() {
    let r = rig();
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    sleep(150);
    let spec = ring_spec(Limit::Frames(24_000), false, 6_000);
    r.engine
        .start_take_with(TakeId::new("old").unwrap(), "Old", Some(spec))
        .unwrap();
    sleep(500);
    r.engine.stop_take().unwrap();
    assert!(r.take_dir("old").exists());
    r.engine
        .start_take_with(TakeId::new("new").unwrap(), "New", Some(spec))
        .unwrap();
    sleep(1800);
    let live = r.engine.ring_status();
    r.engine.stop_take().unwrap();
    assert!(!r.take_dir("old").exists(), "the older take made room");
    assert!(live.pruned_takes >= 1, "{live:?}");
    // The new take is intact and the library holds nothing else.
    assert_eq!(manifest(&r, "new")["complete"], true);
}

#[test]
fn protected_takes_keep_their_segments_and_the_running_take_cuts_itself() {
    let r = rig();
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    sleep(150);
    let spec = ring_spec(Limit::Frames(24_000), true, 6_000);
    r.engine
        .start_take_with(TakeId::new("good").unwrap(), "Good", Some(spec))
        .unwrap();
    sleep(500);
    r.engine.stop_take().unwrap();
    let kept = parts(&r, "good").len();
    // The take is marked good (5.1), as the API does it.
    window::update_manifest(&r.take_dir("good"), |m| m["good"] = true.into()).unwrap();
    r.engine
        .start_take_with(TakeId::new("new").unwrap(), "New", Some(spec))
        .unwrap();
    sleep(1800);
    r.engine.stop_take().unwrap();
    assert_eq!(parts(&r, "good").len(), kept, "protected segments stay");
    assert!(!parts(&r, "new").is_empty());
    // Without protection the same take would have gone: the switch is the only difference.
    window::update_manifest(&r.take_dir("good"), |m| m["good"] = true.into()).unwrap();
    let spec = ring_spec(Limit::Frames(24_000), false, 6_000);
    r.engine
        .start_take_with(TakeId::new("newer").unwrap(), "Newer", Some(spec))
        .unwrap();
    sleep(1800);
    r.engine.stop_take().unwrap();
    assert!(!r.take_dir("good").exists());
}

#[test]
fn ring_changes_are_counted_for_the_sampler() {
    let r = rig();
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    sleep(150);
    let before = r.engine.ring_changes();
    r.engine
        .start_take_with(
            TakeId::new("ring").unwrap(),
            "Ring",
            Some(ring_spec(Limit::Frames(10_000_000), true, 6_000)),
        )
        .unwrap();
    sleep(700);
    r.engine.stop_take().unwrap();
    assert!(r.engine.ring_changes() >= before + 3);
}

// ---- pass-through (SPECIFICATION.md 3.4) ---------------------------------------------------

fn thru_rig() -> (Rig, Arc<testing::FakeSinks>) {
    let r = rig();
    let sinks = Arc::new(testing::FakeSinks::default());
    r.engine.set_sink_factory(Some(sinks.clone()));
    (r, sinks)
}

/// The frames the output got for `channel` as runs `(first index, samples)`: a new run
/// starts where the output was off in between. Inside a run nothing is missing or doubled.
fn runs(sinks: &testing::FakeSinks, slot: &str, channel: usize) -> Vec<(u64, Vec<f32>)> {
    let g = sinks.captured.lock().unwrap();
    let mut out: Vec<(u64, Vec<f32>)> = Vec::new();
    for (idx, ch, data) in g.get(slot).map(|c| c.writes.as_slice()).unwrap_or(&[]) {
        if *ch != channel {
            continue;
        }
        match out.last_mut() {
            Some((first, v)) if *first + v.len() as u64 == *idx => v.extend_from_slice(data),
            _ => out.push((*idx, data.clone())),
        }
    }
    out
}

fn total(sinks: &testing::FakeSinks, slot: &str) -> usize {
    runs(sinks, slot, 0).iter().map(|(_, v)| v.len()).sum()
}

#[test]
fn an_armed_input_is_passed_through_sample_exactly_and_the_switch_defaults_to_on() {
    let (r, sinks) = thru_rig();
    let (_, f) = r.attach("a", 2);
    assert!(r.engine.status().slots[0].thru, "on by default");
    // Not armed: the sender stays quiet.
    sleep(300);
    assert_eq!(total(&sinks, "a"), 0);
    r.engine.set_armed("a", true).unwrap();
    sleep(600);
    let st = r.engine.status();
    assert!(st.slots[0].thru_active, "{st:?}");
    assert_eq!(
        st.slots[0].thru_flow,
        Some((uuid::Uuid::from_u128(1), uuid::Uuid::from_u128(2)))
    );
    for ch in 0..2 {
        let mut r = runs(&sinks, "a", ch);
        assert_eq!(r.len(), 1, "one contiguous run");
        let (first, data) = r.remove(0);
        assert!(data.len() > 10_000, "{}", data.len());
        for (k, v) in data.iter().enumerate() {
            assert_eq!(*v, f.sample(ch, first + k as u64), "channel {ch} frame {k}");
        }
    }
    assert!(st.slots[0].thru_frames > 10_000);
    assert_eq!(st.slots[0].thru_errors, 0);
    // Disarmed: it stops.
    r.engine.set_armed("a", false).unwrap();
    sleep(100);
    let n = total(&sinks, "a");
    sleep(300);
    assert_eq!(total(&sinks, "a"), n);
    assert!(!r.engine.status().slots[0].thru_active);
}

#[test]
fn the_switch_stops_and_restarts_the_output_without_touching_the_recording() {
    let (r, sinks) = thru_rig();
    let (_, f) = r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    sleep(200);
    r.engine.start_take(TakeId::new("t").unwrap(), "T").unwrap();
    sleep(400);
    r.engine.set_thru("a", false).unwrap();
    sleep(100);
    let n = total(&sinks, "a");
    assert!(n > 5_000);
    sleep(400);
    assert_eq!(total(&sinks, "a"), n, "off means silent");
    r.engine.set_thru("a", true).unwrap();
    sleep(500);
    let s = r.engine.stop_take().unwrap();
    assert!(total(&sinks, "a") > n);
    // After the switch the output starts again at the live head and is still exact.
    let rs = runs(&sinks, "a", 0);
    assert_eq!(rs.len(), 2);
    for (first, data) in &rs {
        for (k, v) in data.iter().enumerate() {
            assert_eq!(*v, f.sample(0, first + k as u64));
        }
    }
    // The take has every sample of the whole time, also while the output was off.
    let data = read_wav(&r.take_dir("t").join("a_01.wav"));
    assert!(data.len() > 48_000 / 2);
    for (k, v) in data.iter().enumerate() {
        assert_eq!(*v, f.sample(0, s.start_index + k as u64), "frame {k}");
    }
    let st = r.engine.status();
    assert_eq!(st.slots[0].overrun_frames, 0);
    assert_eq!(st.slots[0].gap_frames, 0);
}

#[test]
fn without_an_output_the_reason_is_in_the_status_and_recording_goes_on() {
    let r = rig();
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    sleep(200);
    let st = r.engine.status();
    assert!(!st.slots[0].thru_active);
    assert_eq!(
        st.slots[0].thru_error.as_deref(),
        Some("no output domain is configured")
    );
    r.engine.start_take(TakeId::new("t").unwrap(), "T").unwrap();
    sleep(300);
    assert!(r.engine.stop_take().unwrap().files[0].frames > 5_000);
}

#[test]
fn a_failing_output_is_retried_and_reported() {
    let (r, sinks) = thru_rig();
    sinks.fail_open.store(true, Ordering::Relaxed);
    r.attach("a", 1);
    r.engine.set_armed("a", true).unwrap();
    sleep(300);
    let st = r.engine.status();
    assert!(st.slots[0].thru_errors >= 1);
    assert!(st.slots[0]
        .thru_error
        .as_deref()
        .unwrap()
        .contains("read-only"));
    sinks.fail_open.store(false, Ordering::Relaxed);
    sleep(1600);
    assert!(r.engine.status().slots[0].thru_active);
    assert!(r.engine.status().slots[0].thru_error.is_none());
}
