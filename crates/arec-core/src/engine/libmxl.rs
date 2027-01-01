//! libmxl access: load the library at run time, open flow readers.
//!
//! Patterns (loading, `open_reader`, reading `channel_data` slices, domain lookup) follow the MXL
//! Audio Mixer's `src/mxlio/` and `src/engine/dsp.rs` (MIT, see THIRD_PARTY_NOTICES.md).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use mxl::{Error as MxlError, MxlApi, MxlInstance, SamplesReader};
use uuid::Uuid;

use super::source::{FlowInfo, FlowSource, OpenError, ReadError, SourceFactory, SAMPLE_RATE};
use super::thru::{FlowSink, OpenedSink, SinkFactory};

/// libmxl as found through the dynamic linker.
pub const LIBRARY: &str = "libmxl.so.1";

pub type Api = Arc<MxlApi>;

/// Load libmxl. With `dir`, `<dir>/libmxl.so.1` is loaded; without, the linker path is used.
pub fn load(dir: Option<&Path>) -> Result<Api, String> {
    let path = match dir {
        Some(d) => d.join(LIBRARY),
        None => PathBuf::from(LIBRARY),
    };
    mxl::load_api(&path).map_err(|e| format!("cannot load {}: {e}", path.display()))
}

/// The id in a domain's `domain_def.json`.
fn domain_id_of(dir: &Path) -> Option<Uuid> {
    let text = std::fs::read_to_string(dir.join("domain_def.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    v["id"].as_str()?.trim().parse().ok()
}

/// The directory of domain `id`: `root` itself or a child of it, first by path.
pub fn find_domain(root: &Path, id: Uuid) -> Option<PathBuf> {
    if domain_id_of(root) == Some(id) {
        return Some(root.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && domain_id_of(p) == Some(id))
        .collect();
    dirs.sort();
    dirs.into_iter().next()
}

/// The factory of an engine without libmxl (it could not be loaded, or `MXL_LIB_PATH=off`):
/// every open fails with the reason, so the service runs and says why nothing connects.
pub struct UnavailableFactory {
    reason: String,
}

impl UnavailableFactory {
    pub fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl SourceFactory for UnavailableFactory {
    fn open(&self, _domain_id: Uuid, _flow_id: Uuid) -> Result<Box<dyn FlowSource>, OpenError> {
        Err(OpenError::Other(self.reason.clone()))
    }
}

/// Opens flow readers in the domains below `scan_path` (`MXL_DOMAIN_SCAN_PATH`).
pub struct MxlFactory {
    api: Api,
    scan_path: PathBuf,
    instances: Mutex<HashMap<PathBuf, MxlInstance>>,
}

impl MxlFactory {
    pub fn new(api: Api, scan_path: PathBuf) -> Self {
        Self {
            api,
            scan_path,
            instances: Mutex::new(HashMap::new()),
        }
    }
}

impl SourceFactory for MxlFactory {
    fn open(&self, domain_id: Uuid, flow_id: Uuid) -> Result<Box<dyn FlowSource>, OpenError> {
        let dir =
            find_domain(&self.scan_path, domain_id).ok_or(OpenError::DomainNotFound(domain_id))?;
        let instance = {
            let mut map = self
                .instances
                .lock()
                .map_err(|_| OpenError::Other("instance table poisoned".into()))?;
            match map.get(&dir) {
                Some(i) => i.clone(),
                None => {
                    let i = MxlInstance::new(self.api.clone(), &dir.display().to_string(), "")
                        .map_err(|e| OpenError::Other(format!("MXL instance: {e}")))?;
                    map.insert(dir.clone(), i.clone());
                    i
                }
            }
        };
        let reader = instance
            .create_flow_reader(&flow_id.to_string())
            .map_err(|e| match e {
                MxlError::FlowNotFound => OpenError::FlowNotFound(flow_id),
                e => OpenError::Other(format!("open flow {flow_id}: {e}")),
            })?
            .to_samples_reader()
            .map_err(|e| {
                OpenError::Unsupported(format!("flow {flow_id} is not continuous: {e}"))
            })?;
        let config = reader
            .get_config_info()
            .map_err(|e| OpenError::Other(format!("flow config: {e}")))?;
        let channels = config
            .continuous()
            .map_err(|e| OpenError::Unsupported(format!("flow {flow_id}: {e}")))?
            .channelCount as usize;
        let rate = config
            .common()
            .sample_rate()
            .map_err(|e| OpenError::Unsupported(format!("flow {flow_id}: {e}")))?;
        if rate.numerator != SAMPLE_RATE as i64 || rate.denominator != 1 {
            return Err(OpenError::Unsupported(format!(
                "flow {flow_id}: sample rate {}/{} (48000 expected)",
                rate.numerator, rate.denominator
            )));
        }
        if channels == 0 {
            return Err(OpenError::Unsupported(format!(
                "flow {flow_id}: no channels"
            )));
        }
        let label = instance
            .get_flow_def(&flow_id.to_string())
            .ok()
            .and_then(|d| serde_json::from_str::<serde_json::Value>(&d).ok())
            .and_then(|v| v["label"].as_str().map(str::to_string))
            .filter(|l| !l.is_empty());
        Ok(Box::new(MxlSource {
            reader,
            info: FlowInfo {
                channels,
                sample_rate: SAMPLE_RATE,
                label,
            },
        }))
    }
}

struct MxlSource {
    reader: SamplesReader,
    info: FlowInfo,
}

impl FlowSource for MxlSource {
    fn info(&self) -> &FlowInfo {
        &self.info
    }

    fn read(
        &mut self,
        start: u64,
        count: usize,
        out: &mut [f32],
        stride: usize,
    ) -> Result<(), ReadError> {
        // libmxl names a range by the index of its LAST sample (inclusive): `[start, start + count)`
        // is the range ending at `start + count - 1`.
        let data = match self
            .reader
            .get_samples_non_blocking(start + count as u64 - 1, count)
        {
            Ok(d) => d,
            Err(MxlError::OutOfRangeTooEarly) | Err(MxlError::Timeout) => {
                return Err(ReadError::TooEarly)
            }
            Err(MxlError::OutOfRangeTooLate) => return Err(ReadError::TooLate),
            Err(_) => return Err(ReadError::Failed),
        };
        if data.num_of_channels() < self.info.channels {
            return Err(ReadError::Failed);
        }
        for c in 0..self.info.channels {
            let (a, b) = data.channel_data(c).map_err(|_| ReadError::Failed)?;
            if a.len() + b.len() != count * 4 {
                return Err(ReadError::Failed);
            }
            let dst = &mut out[c * stride..c * stride + count];
            for (d, s) in dst.iter_mut().zip(
                a.as_chunks::<4>()
                    .0
                    .iter()
                    .chain(b.as_chunks::<4>().0.iter()),
            ) {
                *d = f32::from_le_bytes(*s);
            }
        }
        Ok(())
    }
}

// ---- output flows (pass-through, SPECIFICATION.md 3.4) ---------------------------------

/// `domain_def.json` of the own output domain: created once, never overwritten (platform
/// contract V2). Returns the domain id in force. `id`: the configured id; without one, the
/// id of an existing definition, else a new one. A different id in an existing definition
/// is an error (the directory is another domain's).
///
/// Origin: `ensure_output_domain` in `src/mxlio/domain.rs` of `LeeO86/mxl-audio-mixer` (MIT),
/// shortened.
pub fn ensure_output_domain(
    dir: &Path,
    id: Option<Uuid>,
    label: &str,
    history_ns: u64,
) -> Result<Uuid, String> {
    use std::io::Write;
    std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let def = dir.join("domain_def.json");
    let write_new = |path: &Path, bytes: &[u8]| -> Result<bool, String> {
        let tmp = path.with_file_name(format!(".arec-{}.tmp", Uuid::new_v4().simple()));
        let written = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .and_then(|mut f| f.write_all(bytes));
        let linked = written.and_then(|()| std::fs::hard_link(&tmp, path));
        let _ = std::fs::remove_file(&tmp);
        match linked {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(format!("write {}: {e}", path.display())),
        }
    };
    let found = match domain_id_of(dir) {
        Some(existing) => existing,
        None if def.exists() => {
            return Err(format!(
                "{} is not a valid domain definition",
                def.display()
            ))
        }
        None => {
            let new = id.unwrap_or_else(Uuid::new_v4);
            let body = serde_json::json!({
                "id": new.to_string(),
                "label": label,
                "description": format!("{label} aRec output domain"),
                "tags": {}
            });
            write_new(&def, &serde_json::to_vec_pretty(&body).unwrap_or_default())?;
            domain_id_of(dir).ok_or_else(|| format!("{} disappeared", def.display()))?
        }
    };
    if id.is_some_and(|want| want != found) {
        return Err(format!(
            "{} has the domain id {found}, not the configured one",
            def.display()
        ));
    }
    let options = dir.join("options.json");
    if !options.exists() {
        let body = serde_json::json!({"urn:x-mxl:option:history_duration/v1.0": history_ns});
        write_new(&options, body.to_string().as_bytes())?;
    }
    Ok(found)
}

/// The id of the output flow of a slot: stable across restarts (a UUIDv5 below the
/// domain id), another flow for another channel count.
pub fn output_flow_id(domain: Uuid, slot: &str, channels: usize) -> Uuid {
    Uuid::new_v5(&domain, format!("arec-thru/{slot}/{channels}").as_bytes())
}

/// Opens output flows in the own output domain (`MXL_OUTPUT_DOMAIN_DIR`).
pub struct MxlSinkFactory {
    api: Api,
    dir: PathBuf,
    id: Option<Uuid>,
    label: String,
    history_ns: u64,
    instance: Mutex<Option<(Uuid, MxlInstance)>>,
}

impl MxlSinkFactory {
    pub fn new(api: Api, dir: PathBuf, id: Option<Uuid>, label: String, history_ns: u64) -> Self {
        Self {
            api,
            dir,
            id,
            label,
            history_ns,
            instance: Mutex::new(None),
        }
    }
}

impl SinkFactory for MxlSinkFactory {
    fn open(&self, slot: &str, channels: usize, label: &str) -> Result<OpenedSink, String> {
        // The domain can be gone (another instance that stopped removed it): check each time.
        let domain = ensure_output_domain(&self.dir, self.id, &self.label, self.history_ns)?;
        let instance = {
            let mut g = self.instance.lock().map_err(|_| "instance poisoned")?;
            match g.as_ref() {
                Some((d, i)) if *d == domain => i.clone(),
                _ => {
                    let i = MxlInstance::new(self.api.clone(), &self.dir.display().to_string(), "")
                        .map_err(|e| format!("MXL instance: {e}"))?;
                    *g = Some((domain, i.clone()));
                    i
                }
            }
        };
        let flow = output_flow_id(domain, slot, channels);
        let source = Uuid::new_v5(&domain, format!("arec-thru-source/{slot}").as_bytes());
        let device = Uuid::new_v5(&domain, b"arec-thru-device");
        let def = serde_json::json!({
            "id": flow.to_string(),
            "source_id": source.to_string(),
            "device_id": device.to_string(),
            "label": label,
            "description": format!("aRec pass-through of input {slot}"),
            "format": "urn:x-nmos:format:audio",
            "tags": {"urn:x-nmos:tag:grouphint/v1.0": [format!("{label}:Audio")]},
            "version": "0:0",
            "parents": [],
            "media_type": "audio/float32",
            "sample_rate": {"numerator": SAMPLE_RATE, "denominator": 1},
            "channel_count": channels,
            "bit_depth": 32
        });
        let (writer, info, _created) = instance
            .create_flow_writer(&def.to_string(), None)
            .map_err(|e| format!("create flow writer: {e}"))?;
        let have = info
            .continuous()
            .map(|c| c.channelCount as usize)
            .unwrap_or(0);
        if have != channels {
            return Err(format!(
                "flow {flow} exists with {have} channels, not {channels}"
            ));
        }
        let writer = writer
            .to_samples_writer()
            .map_err(|e| format!("not a continuous flow: {e}"))?;
        Ok(OpenedSink {
            sink: Box::new(MxlSink { writer, channels }),
            domain_id: domain,
            flow_id: flow,
        })
    }
}

struct MxlSink {
    writer: mxl::SamplesWriter,
    channels: usize,
}

impl FlowSink for MxlSink {
    fn write(&mut self, end: u64, count: usize, data: &[f32], stride: usize) -> Result<(), String> {
        let mut access = self
            .writer
            // The range `[end - count, end)` ends at the inclusive index `end - 1`.
            .open_samples(end - 1, count)
            .map_err(|e| format!("open samples: {e}"))?;
        for c in 0..self.channels.min(access.channels()) {
            let (a, b) = access
                .channel_data_mut(c)
                .map_err(|e| format!("channel {c}: {e}"))?;
            let src = &data[c * stride..c * stride + count];
            let mut it = src.iter();
            for dst in a
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .chain(b.as_chunks_mut::<4>().0.iter_mut())
            {
                match it.next() {
                    Some(v) => *dst = v.to_le_bytes(),
                    None => break,
                }
            }
        }
        access.commit().map_err(|e| format!("commit: {e}"))
    }
}
