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
