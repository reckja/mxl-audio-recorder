//! Engine against the real libmxl: a test flow (8 channels, 1 kHz sine) is written
//! into a temporary MXL domain and recorded; the WAV files must hold the sine
//! sample-exactly.
//!
//! Runs only when `MXL_LIB_PATH` names the directory of `libmxl.so.1` (for example
//! `MXL_LIB_PATH=/path/to/mxl/lib`); otherwise it is skipped with a note. CI has no
//! libmxl. Run it with `LD_LIBRARY_PATH` set to the same directory, as libmxl needs its
//! own dependencies.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use arec_core::engine::source::{index_at, time_of, Clock, TaiClock};
use arec_core::engine::{libmxl, Engine, EngineConfig, TakeId};
use mxl::MxlInstance;
use uuid::Uuid;

// Counts the allocations of the calling thread (pattern of the MXL Audio Mixer's
// `test_alloc.rs`, MIT), to show that the real-time reader step does not allocate
// with libmxl underneath either.
thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: forwards to the system allocator; the counter is a const-initialised thread
// local, which neither allocates nor re-enters.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        unsafe { System.alloc_zeroed(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn allocations() -> usize {
    COUNT.with(|c| c.get())
}

const CHANNELS: usize = 8;
const BLOCK: u64 = 480;

/// Channel c: 1 kHz sine with amplitude 0.1 x (c + 1); depends on the index only.
fn sample(channel: usize, index: u64) -> f32 {
    let phase = (index % 48) as f64 / 48_000.0;
    (0.1 * (channel as f64 + 1.0) * (2.0 * std::f64::consts::PI * 1_000.0 * phase).sin()) as f32
}

fn lib_dir() -> Option<PathBuf> {
    match std::env::var_os("MXL_LIB_PATH") {
        Some(p) if !p.is_empty() => Some(PathBuf::from(p)),
        _ => {
            eprintln!("engine_mxl: MXL_LIB_PATH not set, skipping the libmxl test");
            None
        }
    }
}

struct Flow {
    api: libmxl::Api,
    root: tempfile::TempDir,
    domain_id: Uuid,
    flow_id: Uuid,
    stop: Arc<AtomicBool>,
    producer: Option<std::thread::JoinHandle<()>>,
}

impl Flow {
    fn finish(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(p) = self.producer.take() {
            p.join().unwrap();
        }
    }
}

/// A temporary domain with an 8-channel sine flow, written in real time.
fn start_flow(lib: &std::path::Path) -> Flow {
    let api = libmxl::load(Some(lib)).expect("load libmxl");

    let root = tempfile::tempdir().unwrap();
    let domain_dir = root.path().join("domain");
    std::fs::create_dir_all(&domain_dir).unwrap();
    let domain_id = Uuid::new_v4();
    std::fs::write(
        domain_dir.join("domain_def.json"),
        serde_json::json!({"id": domain_id.to_string(), "label": "test", "description": "arec test", "tags": {}})
            .to_string(),
    )
    .unwrap();
    std::fs::write(
        domain_dir.join("options.json"),
        serde_json::json!({"urn:x-mxl:option:history_duration/v1.0": 200_000_000u64}).to_string(),
    )
    .unwrap();

    // The writer side: the mxl crate's own writer, on its own thread.
    let flow_id = Uuid::new_v4();
    let def = serde_json::json!({
        "id": flow_id.to_string(),
        "source_id": Uuid::new_v4().to_string(),
        "device_id": Uuid::new_v4().to_string(),
        "label": "Test sine",
        "description": "arec engine test",
        "format": "urn:x-nmos:format:audio",
        "tags": {"urn:x-nmos:tag:grouphint/v1.0": ["Test sine:Audio"]},
        "version": "0:0",
        "parents": [],
        "media_type": "audio/float32",
        "sample_rate": {"numerator": 48000, "denominator": 1},
        "channel_count": CHANNELS,
        "bit_depth": 32
    });
    let instance = MxlInstance::new(api.clone(), &domain_dir.display().to_string(), "").unwrap();
    let (flow_writer, _info, _created) = instance
        .create_flow_writer(&def.to_string(), None)
        .expect("create flow writer");
    let writer = flow_writer.to_samples_writer().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop2 = stop.clone();
    let producer = std::thread::spawn(move || {
        let clock = TaiClock;
        let mut n = index_at(clock.now_ns()) / BLOCK + 1;
        while !stop2.load(Ordering::Relaxed) {
            let head = n * BLOCK;
            clock.sleep_until_ns(time_of(head));
            let mut access = writer.open_samples(head - 1, BLOCK as usize).expect("open");
            for c in 0..CHANNELS {
                let (a, b) = access.channel_data_mut(c).unwrap();
                for (i, dst) in (head - BLOCK..).zip(
                    a.as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .chain(b.as_chunks_mut::<4>().0.iter_mut()),
                ) {
                    *dst = sample(c, i).to_le_bytes();
                }
            }
            access.commit().expect("commit");
            n += 1;
        }
    });
    Flow {
        api,
        root,
        domain_id,
        flow_id,
        stop,
        producer: Some(producer),
    }
}

#[test]
fn records_a_real_mxl_flow_sample_exactly() {
    let Some(lib) = lib_dir() else { return };
    let mut flow = start_flow(&lib);
    let (api, domain_id, flow_id) = (flow.api.clone(), flow.domain_id, flow.flow_id);
    let root = flow.root.path().to_path_buf();
    // The recorder side.
    let lib_out = root.join("library");
    let engine = Engine::with_mxl(EngineConfig::new(&lib_out), api, root.clone());
    std::thread::sleep(Duration::from_millis(300));
    let info = engine.attach("mic", domain_id, flow_id).expect("attach");
    assert_eq!(info.channels, CHANNELS);
    assert_eq!(info.sample_rate, 48_000);
    assert_eq!(info.label.as_deref(), Some("Test sine"));
    engine.set_armed("mic", true).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    engine
        .start_take(TakeId::new("mxl-take").unwrap(), "MXL take")
        .unwrap();
    std::thread::sleep(Duration::from_secs(3));
    let meters = engine.meters();
    let summary = engine.stop_take().unwrap();
    let status = engine.status();
    flow.finish();

    assert_eq!(status.slots[0].gap_frames, 0, "{status:?}");
    assert_eq!(status.slots[0].overrun_frames, 0);
    assert_eq!(status.slots[0].read_errors, 0);
    assert_eq!(summary.files.len(), CHANNELS);
    assert_eq!(meters.slots[0].channels.len(), CHANNELS);
    for (c, level) in meters.slots[0].channels.iter().enumerate() {
        let want = 0.1 * (c as f32 + 1.0);
        assert!(
            (level.peak - want).abs() < 0.01,
            "channel {c} peak {}",
            level.peak
        );
    }
    for f in &summary.files {
        let path = summary.dir.join(&f.file);
        let mut rd = hound::WavReader::open(&path).unwrap();
        assert_eq!(rd.spec().sample_format, hound::SampleFormat::Float);
        let data: Vec<f32> = rd.samples::<f32>().map(|s| s.unwrap()).collect();
        assert!(data.len() > 48_000 * 2, "{} frames", data.len());
        let c = f.channel as usize - 1;
        for (k, v) in data.iter().enumerate() {
            assert_eq!(
                *v,
                sample(c, f.start_index + k as u64),
                "{} frame {k}",
                f.file
            );
        }
    }
    engine.shutdown();
}

#[test]
fn a_missing_flow_is_an_error_not_a_panic() {
    let Some(lib) = lib_dir() else { return };
    let api = libmxl::load(Some(&lib)).expect("load libmxl");
    let root = tempfile::tempdir().unwrap();
    let engine = Engine::with_mxl(
        EngineConfig::new(root.path().join("library")),
        api,
        root.path().to_path_buf(),
    );
    assert!(engine
        .attach("mic", Uuid::new_v4(), Uuid::new_v4())
        .is_err());
}

#[test]
fn the_reader_step_does_not_allocate_with_libmxl() {
    use arec_core::engine::libmxl::MxlFactory;
    use arec_core::engine::reader::{ReaderCore, ReaderTuning, SlotRt, Step};
    use arec_core::engine::source::SourceFactory;

    let Some(lib) = lib_dir() else { return };
    let mut flow = start_flow(&lib);
    let factory = MxlFactory::new(flow.api.clone(), flow.root.path().to_path_buf());
    let source = factory.open(flow.domain_id, flow.flow_id).unwrap();
    let rt = Arc::new(SlotRt::new(CHANNELS, 1 << 15));
    let clock = Arc::new(TaiClock);
    let mut core = ReaderCore::new(source, clock.clone(), rt.clone(), ReaderTuning::default());
    let drive = |core: &mut ReaderCore, ms: u64| {
        let end = clock.now_ns() + ms * 1_000_000;
        while clock.now_ns() < end {
            if let Step::WaitUntil(t) = core.step() {
                clock.sleep_until_ns(t.min(end));
            }
        }
    };
    drive(&mut core, 300); // warm up
    let before = allocations();
    drive(&mut core, 1000);
    let after = allocations();
    flow.finish();
    assert_eq!(
        after - before,
        0,
        "allocations in the reader step with libmxl"
    );
    assert!(rt.ring.head() > 0);
    assert_eq!(rt.gap_frames.load(Ordering::Relaxed), 0);
}

#[test]
fn passes_a_real_mxl_flow_through_to_the_output_domain_sample_exactly() {
    use arec_core::engine::libmxl::{MxlFactory, MxlSinkFactory};
    use arec_core::engine::source::SourceFactory;

    let Some(lib) = lib_dir() else { return };
    let mut flow = start_flow(&lib);
    let (api, domain_id, flow_id) = (flow.api.clone(), flow.domain_id, flow.flow_id);
    let root = flow.root.path().to_path_buf();
    let out_dir = root.join("arec-out");
    let engine = Engine::with_mxl(
        EngineConfig::new(root.join("library")),
        api.clone(),
        root.clone(),
    );
    engine.set_sink_factory(Some(Arc::new(MxlSinkFactory::new(
        api.clone(),
        out_dir.clone(),
        None,
        "aRec test".into(),
        200_000_000,
    ))));
    engine.attach("mic", domain_id, flow_id).expect("attach");
    // On by default, but only while armed.
    engine.set_armed("mic", true).unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let st = engine.status();
    let slot = &st.slots[0];
    assert!(slot.thru_active, "{slot:?}");
    assert_eq!(slot.thru_errors, 0, "{slot:?}");
    let (out_domain, out_flow) = slot.thru_flow.expect("output flow");
    assert_ne!(out_domain, domain_id);
    assert!(out_dir.join("domain_def.json").exists());

    // Read the output flow like any other receiver would (the scan path holds both domains).
    let factory = MxlFactory::new(api, root);
    let mut src = factory
        .open(out_domain, out_flow)
        .expect("open output flow");
    assert_eq!(src.info().channels, CHANNELS);
    let start = index_at(TaiClock.now_ns()) - 7_000;
    let count = 3_000;
    let mut buf = vec![0.0f32; CHANNELS * count];
    src.read(start, count, &mut buf, count)
        .expect("read output");
    for c in 0..CHANNELS {
        for k in 0..count {
            assert_eq!(
                buf[c * count + k],
                sample(c, start + k as u64),
                "ch {c} frame {k}"
            );
        }
    }
    // The switch turns the output off.
    engine.set_thru("mic", false).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let frames = engine.status().slots[0].thru_frames;
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(engine.status().slots[0].thru_frames, frames);
    flow.finish();
    engine.shutdown();
}

/// The sine of the other tests repeats every 48 samples and would hide a shift of a whole
/// number of periods. A ramp does not: libmxl names a range by the index of its last
/// sample, so `[start, start + count)` is the range ending at `start + count - 1`. The
/// output flow and the reader must agree on that, sample for sample.
#[test]
fn output_flow_and_reader_agree_on_the_sample_index() {
    use arec_core::engine::libmxl::{MxlFactory, MxlSinkFactory};
    use arec_core::engine::source::SourceFactory;
    use arec_core::engine::SinkFactory;

    let Some(lib) = lib_dir() else { return };
    let api = libmxl::load(Some(&lib)).expect("load libmxl");
    let root = tempfile::tempdir().unwrap();
    let out_dir = root.path().join("out");
    let sinks = MxlSinkFactory::new(api.clone(), out_dir, None, "aRec test".into(), 200_000_000);
    let mut opened = sinks.open("in-1", 2, "Ramp").expect("open output");
    let head = index_at(TaiClock.now_ns());
    let n = 960usize;
    let mut data = vec![0.0f32; 2 * n];
    for k in 0..n {
        data[k] = k as f32 + 1.0;
        data[n + k] = -data[k];
    }
    opened.sink.write(head, n, &data, n).expect("write");
    let mut src = MxlFactory::new(api, root.path().to_path_buf())
        .open(opened.domain_id, opened.flow_id)
        .expect("open for reading");
    let mut back = vec![0.0f32; 2 * n];
    src.read(head - n as u64, n, &mut back, n).expect("read");
    assert_eq!(back, data);
}
