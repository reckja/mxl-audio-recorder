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
        let data = match self.reader.get_samples_non_blocking(start, count) {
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
