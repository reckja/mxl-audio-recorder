//! The NMOS node (`mxl-nmos`, SPECIFICATION.md 3.6, 11, 12): one Device with one audio
//! receiver per input slot, IS-04/IS-05 (BCP-007-03 MXL transport), registration,
//! persistence of the connections, readiness and shutdown.
//!
//! Origin: the structure (receiver caps 1-64 channels, activation callback, persistence
//! through `on_connections_changed` and `restore`, domain scan) follows `src/nmos.rs`,
//! `src/mxlio/domain.rs` and `src/main.rs` of `LeeO86/mxl-audio-mixer` (MIT), adapted
//! for aRec's slots that are created and removed at run time.
//!
//! Assumptions (numbered in IMPLEMENTATION_PLAN.md):
//! - A1: a refused activation is the activation callback returning `Err(Rejected)`; the
//!   crate answers IS-05 with HTTP 500 and the reason, `active` stays unchanged.
//! - A2: the NMOS WebSocket on `NMOS_PORT` + 1 is not provided: `mxl-nmos` has none.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use mxl_nmos::{
    media_types, ActiveConnection, Cause, Device, Format, MxlDomain, Node, NodeImplementation,
    Receiver, ReceiverCaps, Rejected, ResourceType, Role, StagedConnection,
};
use serde_json::json;
use uuid::Uuid;

use crate::config::{ConfigError, Settings, KEYS};
use crate::http::AppState;
use crate::inputs::{
    slot_key, ActivationRequest, ConnectionPolicy, FlowAttach, InputError, Inputs,
    SenderLabelResolver, SlotView, MAX_TOTAL_CHANNELS, MIN_CHANNELS, SAMPLE_RATE,
};
use crate::senders::{self, PublishedSenders, ThruOutput};
use crate::state::{self, SavedInputs};
use crate::AppError;

/// Key of the only Device.
pub const DEVICE_KEY: &str = "recorder";
/// Node label when `NMOS_LABEL` is not set. `TODO_`: final product name (working title).
pub const DEFAULT_LABEL: &str = "aRec";
/// Receiver label scheme: `<NMOS_LABEL> Eingang N` (`TODO_` in SPECIFICATION.md 3.6:
/// proposal, a breaking change for the platform's label-based routing once released).
pub fn receiver_label(node_label: &str, number: u32) -> String {
    format!("{node_label} Eingang {number}")
}

/// `mxl_nmos::Settings` from the resolved configuration. The validation of
/// `NMOS_HOST_ADDRESS` (IPv4 literal, not loopback, not `0.0.0.0`, V5), the registry
/// and query addresses and ports (V4: query address defaults to the registry address,
/// query port to the registry port + 1) is the crate's own, so the rules are the
/// platform's. An invalid value is a `ConfigError` (exit 78).
pub fn node_settings(cfg: &Settings) -> Result<mxl_nmos::Settings, ConfigError> {
    if cfg.nmos_dns_sd {
        return Err(ConfigError::new(
            "NMOS_DNS_SD",
            "this build has no DNS-SD support (mxl-nmos feature `dns-sd` is off); \
             use NMOS_REGISTRY_ADDRESS and NMOS_REGISTRY_PORT",
        ));
    }
    let mut vars: HashMap<&str, String> = HashMap::new();
    let mut put = |k: &'static str, v: Option<String>| {
        if let Some(v) = v {
            vars.insert(k, v);
        }
    };
    put("NMOS_SEED", cfg.nmos_seed.clone());
    put("NMOS_LABEL", cfg.nmos_label.clone());
    if !cfg.nmos_tags.is_empty() {
        put(
            "NMOS_TAGS",
            Some(serde_json::Value::Object(cfg.nmos_tags.clone()).to_string()),
        );
    }
    put("NMOS_HOST_ADDRESS", cfg.nmos_host_address.clone());
    put("NMOS_PORT", Some(cfg.nmos_port.to_string()));
    put("NMOS_REGISTRY_ADDRESS", cfg.nmos_registry_address.clone());
    put(
        "NMOS_REGISTRY_PORT",
        cfg.nmos_registry_port.map(|p| p.to_string()),
    );
    put("NMOS_QUERY_ADDRESS", cfg.nmos_query_address.clone());
    put(
        "NMOS_QUERY_PORT",
        cfg.nmos_query_port.map(|p| p.to_string()),
    );

    let mut s = mxl_nmos::Settings::new(DEFAULT_LABEL, cfg.nmos_port);
    s.description = "MXL multitrack recorder".into();
    s.service_name_prefix = "arec".into();
    // Without a seed the node id would be random; keep it across restarts instead.
    s.id_path = Some(cfg.state_dir.join("node-id"));
    s.apply_vars(|k| vars.get(k).cloned())
        .map_err(|e| ConfigError::new(key_in(&e.to_string()), e.to_string()))?;
    Ok(s)
}

/// The setting a crate error message talks about (the first name in the text).
fn key_in(message: &str) -> String {
    KEYS.iter()
        .filter(|k| k.starts_with("NMOS_"))
        .filter_map(|k| message.find(k).map(|pos| (pos, *k)))
        .min_by_key(|(pos, _)| *pos)
        .map_or("NMOS", |(_, k)| k)
        .to_string()
}

/// The receiver of an input slot: audio, float32, 48 kHz, 1 to 64 channels
/// (BCP-004-01 receiver caps, as in the audio mixer).
pub fn receiver(node_label: &str, number: u32) -> Receiver {
    let label = receiver_label(node_label, number);
    let mut r = Receiver::mxl(
        slot_key(number),
        DEVICE_KEY,
        Format::Audio,
        vec![media_types::AUDIO_FLOAT32.into()],
    );
    r.description = format!("MXL audio input {number}, any channel count");
    r.caps = ReceiverCaps {
        media_types: vec![media_types::AUDIO_FLOAT32.into()],
        constraint_sets: vec![json!({
            "urn:x-nmos:cap:format:channel_count":
                {"minimum": MIN_CHANNELS, "maximum": MAX_TOTAL_CHANNELS},
            "urn:x-nmos:cap:format:sample_rate":
                {"enum": [{"numerator": SAMPLE_RATE, "denominator": 1}]},
            "urn:x-nmos:cap:format:sample_depth": {"enum": [32]}
        })],
        version: None,
    };
    mxl_nmos::add_group_hint(&mut r.tags, node_label, "Audio");
    r.label = label;
    r
}

/// Only the receivers are saved: the senders' IS-05 state follows `thru` (3.4).
fn receivers_only(all: Vec<mxl_nmos::SavedConnection>) -> Vec<mxl_nmos::SavedConnection> {
    all.into_iter()
        .filter(|c| c.role == Role::Receiver)
        .collect()
}

/// IS-05 activation of a sender (SPECIFICATION.md 3.4): `master_enable` is the `thru`
/// switch of the input. Only the own output flow may be activated.
fn activate_sender(
    inputs: &Inputs,
    thru: Option<&dyn ThruOutput>,
    published: &PublishedSenders,
    a: &mxl_nmos::Activation,
) -> Result<(), Rejected> {
    // Saved states are not used: `thru` is the truth and the senders are made from it.
    if a.cause == Cause::Restore {
        return Ok(());
    }
    let p = senders::lock(published)
        .get(&a.key)
        .cloned()
        .ok_or_else(|| Rejected(format!("{} is not a sender of this node", a.key)))?;
    let thru = thru.ok_or_else(|| Rejected("there is no output domain".into()))?;
    if a.master_enable && (a.mxl_domain_id != Some(p.domain) || a.mxl_flow_id != Some(p.flow)) {
        return Err(Rejected(format!(
            "{} can only be activated with its own output flow {} in the domain {}",
            a.key, p.flow, p.domain
        )));
    }
    thru.set_thru(&p.slot_key, a.master_enable)
        .map_err(Rejected)?;
    inputs
        .set_thru(&p.slot_key, a.master_enable)
        .map_err(|e| Rejected(e.to_string()))?;
    Ok(())
}

/// Every child of `scan_path` with a readable `domain_def.json`, plus `own` (sorted by
/// path; an id seen twice keeps its first directory).
///
/// Origin: `scan` in `src/mxlio/domain.rs` of `LeeO86/mxl-audio-mixer` (MIT).
pub fn scan_domains(scan_path: &Path, own: Option<&Path>) -> Vec<MxlDomain> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(scan_path)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    if let Some(own) = own {
        if !dirs.iter().any(|d| d == own) {
            dirs.push(own.to_path_buf());
        }
    }
    dirs.sort();
    let mut found: Vec<MxlDomain> = Vec::new();
    for dir in dirs {
        let Some(domain) = read_domain_def(&dir) else {
            continue;
        };
        if !found.iter().any(|d| d.id == domain.id) {
            found.push(domain);
        }
    }
    found
}

fn read_domain_def(dir: &Path) -> Option<MxlDomain> {
    let text = std::fs::read_to_string(dir.join("domain_def.json")).ok()?;
    let def: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(MxlDomain {
        id: def["id"].as_str()?.trim().parse().ok()?,
        label: def["label"].as_str().unwrap_or_default().to_string(),
        path: dir.to_path_buf(),
    })
}

/// Looks up sender labels on the Query API of the registry
/// (`GET <query>/x-nmos/query/v1.3/senders/<id>`).
pub struct QueryLabelResolver {
    base: String,
    client: reqwest::Client,
}

impl QueryLabelResolver {
    pub fn new(query_base: &str) -> Self {
        Self {
            base: query_base.trim_end_matches('/').to_string(),
            client: reqwest::Client::builder()
                .timeout(Duration::from_millis(700))
                .build()
                .unwrap_or_default(),
        }
    }
}

impl SenderLabelResolver for QueryLabelResolver {
    fn sender_label(&self, sender_id: Uuid) -> BoxFuture<'_, Option<String>> {
        Box::pin(async move {
            let url = format!("{}/x-nmos/query/v1.3/senders/{sender_id}", self.base);
            let response = self.client.get(&url).send().await.ok()?;
            if !response.status().is_success() {
                return None;
            }
            let doc: serde_json::Value = response.json().await.ok()?;
            doc["label"].as_str().map(str::to_string)
        })
    }
}

/// The attach side while there is no engine (before milestone 1 is wired in): every
/// connection is refused with a clear reason.
pub struct NoEngine;

impl FlowAttach for NoEngine {
    fn attach(
        &self,
        _slot_key: &str,
        _domain_id: Uuid,
        _flow_id: Uuid,
    ) -> BoxFuture<'_, Result<crate::inputs::FlowInfo, crate::inputs::AttachError>> {
        Box::pin(async {
            Err(crate::inputs::AttachError::Failed(
                "the recording engine is not available in this build".into(),
            ))
        })
    }

    fn detach(&self, _slot_key: &str) {}
}

/// The collaborators of the input registry.
pub struct Deps {
    pub attach: Arc<dyn FlowAttach>,
    pub policy: Arc<dyn ConnectionPolicy>,
    /// `None`: a [`QueryLabelResolver`] on the configured Query API, or none.
    pub labels: Option<Arc<dyn SenderLabelResolver>>,
    /// The pass-through side of the NMOS senders (SPECIFICATION.md 3.4). `None`: no
    /// senders.
    pub thru: Option<Arc<dyn ThruOutput>>,
}

/// Why a slot could not be removed.
#[derive(Debug, PartialEq, Eq)]
pub enum RemoveError {
    Refused(InputError),
}

impl std::fmt::Display for RemoveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for RemoveError {}

/// The NMOS node with the input registry.
#[derive(Clone)]
pub struct InputNode {
    node: Node,
    inputs: Arc<Inputs>,
    connections_path: PathBuf,
    thru: Option<Arc<dyn ThruOutput>>,
    senders: PublishedSenders,
}

impl InputNode {
    /// Build the node and insert the receivers of the saved slots. `Err` is a
    /// configuration error (exit 78): invalid NMOS settings, unusable announce address,
    /// unreadable `inputs.json`.
    pub fn build(cfg: &Settings, deps: Deps) -> Result<Self, AppError> {
        let settings = node_settings(cfg)?;
        let saved = state::load_inputs(&state::path_in(&cfg.state_dir, state::INPUTS_FILE))
            .map_err(|m| ConfigError::new("STATE_DIR", m))?;
        Self::build_with(settings, cfg, saved, deps)
    }

    fn build_with(
        settings: mxl_nmos::Settings,
        cfg: &Settings,
        saved: SavedInputs,
        deps: Deps,
    ) -> Result<Self, AppError> {
        let connections_path = state::path_in(&cfg.state_dir, state::CONNECTIONS_FILE);
        let labels = deps.labels.unwrap_or_else(|| match &settings.query {
            Some(q) => Arc::new(QueryLabelResolver::new(q)),
            None => Arc::new(crate::inputs::NoLabels),
        });
        let node_label = settings.label.clone();
        let thru = deps.thru;
        let senders: PublishedSenders = PublishedSenders::default();
        let numbers: Vec<u32> = saved.slots.iter().map(|s| s.number).collect();
        let inputs = Arc::new(Inputs::new(
            saved,
            Some(state::path_in(&cfg.state_dir, state::INPUTS_FILE)),
            deps.attach,
            deps.policy,
            labels,
        ));

        let on_activation = inputs.clone();
        let sender_thru = thru.clone();
        let sender_map = senders.clone();
        let saver = connections_path.clone();
        let scan = cfg.mxl_domain_scan_path.clone();
        let own = cfg.mxl_output_domain_dir.clone();
        let implementation = NodeImplementation::new(move |a| {
            let inputs = on_activation.clone();
            let thru = sender_thru.clone();
            let map = sender_map.clone();
            Box::pin(async move {
                if a.role == Role::Sender {
                    return activate_sender(&inputs, thru.as_deref(), &map, &a);
                }
                inputs
                    .activate(ActivationRequest {
                        slot_key: a.key,
                        master_enable: a.master_enable,
                        domain_id: a.mxl_domain_id,
                        flow_id: a.mxl_flow_id,
                        sender_id: a.peer_id,
                        restore: a.cause == Cause::Restore,
                    })
                    .await
                    .map_err(|e| Rejected(e.to_string()))
            })
        })
        .domains(move || scan_domains(&scan, own.as_deref()))
        .on_connections_changed(move |all| {
            if let Err(e) = state::save_connections(&saver, &receivers_only(all)) {
                tracing::error!("saving the IS-05 connections failed: {e}");
            }
        });

        let node = Node::new(settings, implementation)
            .map_err(|e| AppError::Config(ConfigError::new("NMOS_HOST_ADDRESS", e.to_string())))?;
        let name = format!("{node_label} recorder");
        node.insert_device(Device::new(DEVICE_KEY, name).description("MXL multitrack recorder"))
            .map_err(|e| ConfigError::new("NMOS", e.to_string()))?;
        for n in numbers {
            node.insert_receiver(receiver(&node_label, n))
                .map_err(|e| ConfigError::new("NMOS", e.to_string()))?;
        }
        Ok(Self {
            node,
            inputs,
            connections_path,
            thru,
            senders,
        })
    }

    pub fn node(&self) -> &Node {
        &self.node
    }

    pub fn inputs(&self) -> &Arc<Inputs> {
        &self.inputs
    }

    /// Create a slot and register its receiver (IS-04) while running.
    pub fn create_slot(&self) -> Result<SlotView, AppError> {
        let view = self.inputs.create_slot();
        let label = self.node.settings().label.clone();
        if let Err(e) = self.node.insert_receiver(receiver(&label, view.number)) {
            let _ = self.inputs.remove_slot(&view.key);
            return Err(ConfigError::new("NMOS", e.to_string()).into());
        }
        Ok(view)
    }

    /// Remove a slot and its receiver: the connection is released first (engine
    /// detached, IS-05 staged and active cleared), then the receiver is erased from
    /// the node, which withdraws it from the registry. Refused while the slot is armed
    /// or recording, and in show mode.
    pub fn remove_slot(&self, key: &str) -> Result<(), RemoveError> {
        self.inputs.remove_slot(key).map_err(RemoveError::Refused)?;
        let _ = self
            .node
            .set_staged(Role::Receiver, key, StagedConnection::default());
        let _ = self
            .node
            .set_active(Role::Receiver, key, ActiveConnection::default());
        if let Err(e) = self.node.erase(ResourceType::Receiver, key) {
            tracing::warn!("{key}: erasing the receiver failed: {e}");
        }
        self.save_connections();
        self.sync_senders();
        Ok(())
    }

    /// Bring the NMOS senders of the pass-through in line with the connected inputs
    /// (SPECIFICATION.md 3.4): register, update and erase Source, Flow and Sender and
    /// mirror `thru` into `master_enable`. Cheap and idempotent; called after every change
    /// of the registry ([`InputNode::spawn_sender_sync`]).
    pub fn sync_senders(&self) {
        let Some(thru) = &self.thru else { return };
        let wants = senders::plan(&self.inputs.snapshot(), thru.domain_id());
        let label = self.node.settings().label.clone();
        for e in senders::sync(&self.node, &self.senders, &label, &wants) {
            tracing::warn!("{e}");
        }
    }

    /// Run [`InputNode::sync_senders`] once and after every change of the input registry.
    /// Needs the tokio runtime.
    pub fn spawn_sender_sync(&self) -> tokio::task::JoinHandle<()> {
        let node = self.clone();
        let mut rx = self.inputs.subscribe();
        tokio::spawn(async move {
            loop {
                node.sync_senders();
                match rx.recv().await {
                    Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                }
            }
        })
    }

    fn save_connections(&self) {
        let all = receivers_only(self.node.connections());
        if let Err(e) = state::save_connections(&self.connections_path, &all) {
            tracing::error!("saving the IS-05 connections failed: {e}");
        }
    }

    /// Re-apply the saved connections through the activation callback (G9).
    /// Connections that the callback refuses are logged and dropped.
    pub async fn restore(&self) {
        let saved = receivers_only(state::load_connections(&self.connections_path));
        if saved.is_empty() {
            return;
        }
        for (_, key, reason) in self.node.restore(saved).await {
            tracing::warn!("saved connection of {key} not restored: {reason}");
        }
        self.save_connections();
        self.sync_senders();
    }

    /// Bind the NMOS port. A failure is `AppError::Bind` (exit 75).
    pub async fn bind(&self, addr: SocketAddr) -> Result<mxl_nmos::Server, AppError> {
        self.node.bind(addr).await.map_err(|e| match e {
            mxl_nmos::Error::Bind { addr, source } => AppError::Bind {
                addr: addr.to_string(),
                source,
            },
            other => AppError::Bind {
                addr: addr.to_string(),
                source: std::io::Error::other(other.to_string()),
            },
        })
    }

    /// `/readyz` of NMOS: with a registry configured, once a registry has taken the
    /// node; without one, at once.
    pub fn is_ready(&self) -> bool {
        !self.node.registration_required() || self.node.was_registered()
    }

    /// Release the flows, withdraw every resource from the registry (the Node last) and
    /// stop the NMOS server, within `timeout`.
    pub async fn shutdown(&self, timeout: Duration) {
        self.inputs.detach_all();
        self.node.shutdown(timeout).await;
    }
}

/// Keep `/readyz` in step with the node: 503 until a registry has taken the node (when a
/// registry is configured). Stop it (`abort`) before setting the state to not ready at
/// shutdown.
pub fn spawn_readiness(node: InputNode, state: Arc<AppState>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            state.set_ready(node.is_ready());
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
}

/// Try again every second to attach slots whose flow did not exist.
pub fn spawn_pending_retry(inputs: Arc<Inputs>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            inputs.retry_pending().await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::testing::FakeEngine;
    use crate::inputs::AllowAll;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Settings {
        let m: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Settings::from_sources(move |k| m.get(k).cloned(), None).unwrap()
    }

    #[test]
    fn settings_map_the_platform_names() {
        let s = node_settings(&cfg(&[
            ("NMOS_SEED", "show-a"),
            ("NMOS_LABEL", "Recorder 1"),
            ("NMOS_TAGS", r#"{"urn:x-example:production":["a"]}"#),
            ("NMOS_HOST_ADDRESS", "192.0.2.10"),
            ("NMOS_PORT", "4000"),
            ("NMOS_REGISTRY_ADDRESS", "192.0.2.20"),
            ("NMOS_REGISTRY_PORT", "8010"),
        ]))
        .unwrap();
        assert_eq!(s.seed.as_deref(), Some("show-a"));
        assert_eq!(s.label, "Recorder 1");
        assert_eq!(s.port, 4000);
        assert_eq!(s.host, Some("192.0.2.10".parse().unwrap()));
        assert_eq!(s.tags["urn:x-example:production"], ["a"]);
        assert_eq!(s.registry.as_deref(), Some("http://192.0.2.20:8010"));
        // V4: query address = registry address, port = registry port + 1.
        assert_eq!(s.query.as_deref(), Some("http://192.0.2.20:8011"));
        assert!(!s.dns_sd);
    }

    #[test]
    fn defaults_keep_the_documented_values() {
        let s = node_settings(&cfg(&[])).unwrap();
        assert_eq!(s.port, 3362);
        assert_eq!(s.label, "aRec");
        assert!(s.seed.is_none() && s.registry.is_none() && s.query.is_none());
    }

    #[test]
    fn query_overrides_and_invalid_values_exit_78() {
        let s = node_settings(&cfg(&[
            ("NMOS_REGISTRY_ADDRESS", "192.0.2.20"),
            ("NMOS_REGISTRY_PORT", "8010"),
            ("NMOS_QUERY_ADDRESS", "192.0.2.21"),
            ("NMOS_QUERY_PORT", "9000"),
        ]))
        .unwrap();
        assert_eq!(s.query.as_deref(), Some("http://192.0.2.21:9000"));

        for (pairs, key) in [
            (
                vec![("NMOS_HOST_ADDRESS", "node.example.com")],
                "NMOS_HOST_ADDRESS",
            ),
            (vec![("NMOS_HOST_ADDRESS", "0.0.0.0")], "NMOS_HOST_ADDRESS"),
            (
                vec![("NMOS_HOST_ADDRESS", "127.0.0.1")],
                "NMOS_HOST_ADDRESS",
            ),
            (
                vec![("NMOS_REGISTRY_ADDRESS", "192.0.2.20")],
                "NMOS_REGISTRY_ADDRESS",
            ),
            (vec![("NMOS_REGISTRY_PORT", "8010")], "NMOS_REGISTRY_PORT"),
            (vec![("NMOS_DNS_SD", "true")], "NMOS_DNS_SD"),
        ] {
            let e = node_settings(&cfg(&pairs)).unwrap_err();
            assert_eq!(e.key, key, "{pairs:?}");
            assert_eq!(AppError::from(e).exit_code(), 78);
        }
    }

    #[test]
    fn receiver_caps_are_audio_float32_48k_1_to_64() {
        let r = receiver("aRec", 3);
        assert_eq!(r.key, "in-3");
        assert_eq!(r.label, "aRec Eingang 3");
        assert_eq!(
            r.caps.media_types,
            vec![media_types::AUDIO_FLOAT32.to_string()]
        );
        let set = &r.caps.constraint_sets[0];
        assert_eq!(
            set["urn:x-nmos:cap:format:channel_count"],
            json!({"minimum": 1, "maximum": 64})
        );
        assert_eq!(
            set["urn:x-nmos:cap:format:sample_rate"],
            json!({"enum": [{"numerator": 48000, "denominator": 1}]})
        );
        assert_eq!(
            set["urn:x-nmos:cap:format:sample_depth"],
            json!({"enum": [32]})
        );
    }

    #[test]
    fn domain_scan_reads_domain_def() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::write(
            a.join("domain_def.json"),
            r#"{"id":"3310f209-9351-47c0-b9a2-14c59b6a4c23","label":"Main"}"#,
        )
        .unwrap();
        std::fs::create_dir_all(dir.path().join("b")).unwrap();
        std::fs::create_dir_all(dir.path().join("c")).unwrap();
        std::fs::write(dir.path().join("c").join("domain_def.json"), "{").unwrap();
        let found = scan_domains(dir.path(), None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].label, "Main");
        assert_eq!(found[0].path, a);
        assert!(scan_domains(&dir.path().join("missing"), None).is_empty());
    }

    #[test]
    fn key_in_finds_the_first_named_setting() {
        assert_eq!(
            key_in("NMOS_REGISTRY_ADDRESS is set but NMOS_REGISTRY_PORT is not"),
            "NMOS_REGISTRY_ADDRESS"
        );
        assert_eq!(key_in("something else"), "NMOS");
    }

    fn build(dir: &Path, seed: &str) -> InputNode {
        let c = cfg(&[
            ("STATE_DIR", dir.to_str().unwrap()),
            ("NMOS_SEED", seed),
            ("NMOS_HOST_ADDRESS", "192.0.2.10"),
        ]);
        InputNode::build(
            &c,
            Deps {
                attach: Arc::new(FakeEngine::default()),
                policy: Arc::new(AllowAll),
                labels: None,
                thru: None,
            },
        )
        .unwrap()
    }

    #[test]
    fn ids_and_labels_are_stable_across_a_restart_with_the_same_seed() {
        let dir = tempfile::tempdir().unwrap();
        let id_of = |n: &InputNode, key: &str| n.node().resource_id(ResourceType::Receiver, key);
        let first = build(dir.path(), "seed-1");
        first.create_slot().unwrap();
        first.create_slot().unwrap();
        let (n1, r1, r2) = (
            first.node().node_id(),
            id_of(&first, "in-1"),
            id_of(&first, "in-2"),
        );
        let labels: Vec<String> = first
            .node()
            .resources()
            .iter()
            .filter(|d| d["label"].as_str().is_some_and(|l| l.contains("Eingang")))
            .map(|d| d["label"].as_str().unwrap().to_string())
            .collect();
        drop(first);

        let second = build(dir.path(), "seed-1");
        assert_eq!(second.node().node_id(), n1);
        assert_eq!(id_of(&second, "in-1"), r1);
        assert_eq!(id_of(&second, "in-2"), r2);
        let again: Vec<String> = second
            .node()
            .resources()
            .iter()
            .filter(|d| d["label"].as_str().is_some_and(|l| l.contains("Eingang")))
            .map(|d| d["label"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(again, labels);
        assert_eq!(labels.len(), 2);
        // Another seed gives other ids.
        let other = build(tempfile::tempdir().unwrap().path(), "seed-2");
        assert_ne!(other.node().node_id(), n1);
        assert_ne!(id_of(&other, "in-1"), r1);
    }

    #[test]
    fn a_slot_key_is_not_reused_and_its_receiver_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let n = build(dir.path(), "s");
        let a = n.create_slot().unwrap();
        let count = |n: &InputNode| {
            n.node()
                .resources()
                .iter()
                .filter(|d| d["label"].as_str().is_some_and(|l| l.contains("Eingang")))
                .count()
        };
        assert_eq!(count(&n), 1);
        n.remove_slot(&a.key).unwrap();
        assert_eq!(count(&n), 0);
        assert_eq!(n.create_slot().unwrap().key, "in-2");
        assert!(n.remove_slot("in-1").is_err());
    }

    #[test]
    fn unreadable_inputs_file_is_a_config_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("inputs.json"), "{").unwrap();
        let c = cfg(&[("STATE_DIR", dir.path().to_str().unwrap())]);
        let e = InputNode::build(
            &c,
            Deps {
                attach: Arc::new(NoEngine),
                policy: Arc::new(AllowAll),
                labels: None,
                thru: None,
            },
        )
        .err()
        .unwrap();
        assert_eq!(e.exit_code(), 78);
    }
}
