//! Input slots (SPECIFICATION.md 3.6): the registry of NMOS receivers without a fixed
//! width, and the rules for connecting them.
//!
//! This module holds no NMOS or MXL code. The engine (milestone 1) implements
//! [`FlowAttach`], the control layer implements [`ConnectionPolicy`]; [`crate::nmos`]
//! wires the registry to the NMOS node. Rules implemented here:
//!
//! - a slot key `in-<number>` is created once and never reused (the number only grows,
//!   also across restarts);
//! - the sum of the channels of all connected slots is at most 64;
//! - a connection change is refused while the slot is armed or recording, and in show
//!   mode (asked through [`ConnectionPolicy`]);
//! - the track name is taken from the connected sender (or, failing that, the flow) as
//!   long as the user has not named the track.
//!
//! Every refusal is an error with a clear text; the NMOS layer answers the IS-05 request
//! with it (assumption A1 in IMPLEMENTATION_PLAN.md).

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures::future::BoxFuture;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::state::{self, SavedInputs, SavedSlot};

/// Highest sum of channels over all connected slots (SPECIFICATION.md 2, 3.6).
pub const MAX_TOTAL_CHANNELS: u16 = 64;
/// Receiver caps: lowest channel count of one flow.
pub const MIN_CHANNELS: u16 = 1;
/// Sample rate of every flow (SPECIFICATION.md 2).
pub const SAMPLE_RATE: u32 = 48_000;
/// How long the sender label lookup may take inside an activation. The NMOS crate
/// cancels an activation after 2 s.
pub const LABEL_LOOKUP_TIMEOUT: Duration = Duration::from_millis(800);

/// What the engine reports about a flow it has opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowInfo {
    pub channels: u16,
    pub sample_rate: u32,
    /// Label of the flow from the MXL flow description, if there is one.
    pub label: Option<String>,
}

/// Why the engine could not attach a flow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachError {
    /// The flow does not exist (yet). The activation is still accepted and the slot
    /// waits ([`Inputs::retry_pending`]).
    FlowNotFound,
    /// The flow exists but cannot be recorded (not audio, not float32, ...).
    Unsupported(String),
    /// Any other failure.
    Failed(String),
}

impl fmt::Display for AttachError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FlowNotFound => f.write_str("the flow does not exist"),
            Self::Unsupported(m) | Self::Failed(m) => f.write_str(m),
        }
    }
}

/// The engine side of a connection. Implemented by the engine (milestone 1).
///
/// `attach` replaces any earlier attachment of the slot when it succeeds; when it fails,
/// the earlier attachment stays. It must not wait for media.
pub trait FlowAttach: Send + Sync {
    fn attach(
        &self,
        slot_key: &str,
        domain_id: Uuid,
        flow_id: Uuid,
    ) -> BoxFuture<'_, Result<FlowInfo, AttachError>>;

    fn detach(&self, slot_key: &str);
}

/// Why a connection change is not allowed now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockReason {
    ShowMode,
    Armed,
    Recording,
}

impl fmt::Display for LockReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ShowMode => "the connection is locked in show mode",
            Self::Armed => "the connection is locked while the track is armed",
            Self::Recording => "the connection is locked while the track is recording",
        })
    }
}

/// Asked before every connection change of a slot (SPECIFICATION.md 3.6, 10).
pub trait ConnectionPolicy: Send + Sync {
    fn check_change(&self, slot_key: &str) -> Result<(), LockReason>;
}

/// Policy that allows everything (edit mode, nothing armed).
#[derive(Debug, Clone, Copy, Default)]
pub struct AllowAll;

impl ConnectionPolicy for AllowAll {
    fn check_change(&self, _slot_key: &str) -> Result<(), LockReason> {
        Ok(())
    }
}

/// Looks up the label of an NMOS sender (Query API of the registry).
pub trait SenderLabelResolver: Send + Sync {
    fn sender_label(&self, sender_id: Uuid) -> BoxFuture<'_, Option<String>>;
}

/// Resolver that knows no labels (no Query API configured).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoLabels;

impl SenderLabelResolver for NoLabels {
    fn sender_label(&self, _sender_id: Uuid) -> BoxFuture<'_, Option<String>> {
        Box::pin(async { None })
    }
}

/// `in-<number>`.
pub fn slot_key(number: u32) -> String {
    format!("in-{number}")
}

/// The number of a slot key; `None` for anything that is not `in-<number>` (no leading
/// zeros, no sign, number at least 1).
pub fn slot_number(key: &str) -> Option<u32> {
    let digits = key.strip_prefix("in-")?;
    if digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok().filter(|n| *n >= 1)
}

/// Why an activation or a slot change is refused. `Display` is the text the user sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputError {
    UnknownSlot(String),
    Locked(LockReason),
    MissingIds,
    /// The flow is not float32/48 kHz or has a channel count outside 1-64.
    BadFormat(String),
    TooManyChannels {
        requested: u16,
        elsewhere: u16,
    },
    Attach(String),
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSlot(k) => write!(f, "there is no input {k}"),
            Self::Locked(r) => write!(f, "{r}"),
            Self::MissingIds => f.write_str("mxl_domain_id and mxl_flow_id are required"),
            Self::BadFormat(m) => f.write_str(m),
            Self::TooManyChannels {
                requested,
                elsewhere,
            } => write!(
                f,
                "connection refused: the flow has {requested} channels and {elsewhere} are \
                 already connected on other inputs; the limit is {MAX_TOTAL_CHANNELS} channels in total"
            ),
            Self::Attach(m) => write!(f, "the flow cannot be opened: {m}"),
        }
    }
}

impl std::error::Error for InputError {}

/// The flow an activation names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub domain_id: Uuid,
    pub flow_id: Uuid,
    pub sender_id: Option<Uuid>,
}

/// Connection state of a slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Connection {
    /// IS-05 not active.
    Disconnected,
    /// Activated, but the flow does not exist yet (no channels counted).
    Pending(Target),
    /// The flow is attached; the format follows it.
    Connected { target: Target, info: FlowInfo },
}

impl Connection {
    fn target(&self) -> Option<Target> {
        match self {
            Self::Disconnected => None,
            Self::Pending(t) | Self::Connected { target: t, .. } => Some(*t),
        }
    }

    fn channels(&self) -> u16 {
        match self {
            Self::Connected { info, .. } => info.channels,
            _ => 0,
        }
    }
}

/// A read-only view of a slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotView {
    pub key: String,
    pub number: u32,
    pub name: Option<String>,
    pub name_user_set: bool,
    /// Armed for recording. Persisted; the control layer passes it to the engine.
    pub armed: bool,
    /// Pass-through (SPECIFICATION.md 3.4): the input goes to the output flow while armed.
    pub thru: bool,
    pub connection: Connection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputEvent {
    SlotCreated { key: String },
    SlotRemoved { key: String },
    Connected { key: String, channels: u16 },
    Pending { key: String },
    Disconnected { key: String },
    NameChanged { key: String, name: Option<String> },
    ArmedChanged { key: String, armed: bool },
    ThruChanged { key: String, thru: bool },
}

struct Slot {
    name: Option<String>,
    name_user_set: bool,
    armed: bool,
    thru: bool,
    conn: Connection,
}

struct State {
    next_number: u32,
    slots: BTreeMap<u32, Slot>,
}

/// One activation of a slot's receiver, as the NMOS layer passes it on.
#[derive(Debug, Clone)]
pub struct ActivationRequest {
    pub slot_key: String,
    pub master_enable: bool,
    pub domain_id: Option<Uuid>,
    pub flow_id: Option<Uuid>,
    /// `sender_id` of the receiver (IS-05), if known.
    pub sender_id: Option<Uuid>,
    /// Re-applied at start-up: the policy is not asked (nothing records yet).
    pub restore: bool,
}

/// The registry of input slots.
pub struct Inputs {
    state: Mutex<State>,
    path: Option<PathBuf>,
    attach: Arc<dyn FlowAttach>,
    policy: Arc<dyn ConnectionPolicy>,
    labels: Arc<dyn SenderLabelResolver>,
    events: broadcast::Sender<InputEvent>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Inputs {
    /// Load the slots from `saved` (no connection yet: connections come back through
    /// IS-05 `restore`). With `path`, every change is written there.
    pub fn new(
        saved: SavedInputs,
        path: Option<PathBuf>,
        attach: Arc<dyn FlowAttach>,
        policy: Arc<dyn ConnectionPolicy>,
        labels: Arc<dyn SenderLabelResolver>,
    ) -> Self {
        let slots = saved
            .slots
            .into_iter()
            .map(|s| {
                (
                    s.number,
                    Slot {
                        name: s.name,
                        name_user_set: s.name_user_set,
                        armed: s.armed,
                        thru: s.thru,
                        conn: Connection::Disconnected,
                    },
                )
            })
            .collect();
        let (events, _) = broadcast::channel(64);
        Self {
            state: Mutex::new(State {
                next_number: saved.next_number.max(1),
                slots,
            }),
            path,
            attach,
            policy,
            labels,
            events,
        }
    }

    /// Changes of the registry, for the API layer.
    pub fn subscribe(&self) -> broadcast::Receiver<InputEvent> {
        self.events.subscribe()
    }

    fn emit(&self, e: InputEvent) {
        let _ = self.events.send(e);
    }

    fn persist(&self, st: &State) {
        let Some(path) = &self.path else { return };
        let saved = SavedInputs {
            version: state::INPUTS_VERSION,
            next_number: st.next_number,
            slots: st
                .slots
                .iter()
                .map(|(n, s)| SavedSlot {
                    number: *n,
                    name: s.name.clone(),
                    name_user_set: s.name_user_set,
                    armed: s.armed,
                    thru: s.thru,
                })
                .collect(),
        };
        if let Err(e) = state::save_inputs(path, &saved) {
            tracing::error!("saving the input slots failed: {e}");
        }
    }

    /// Keys of all slots, in creation order.
    pub fn keys(&self) -> Vec<String> {
        lock(&self.state)
            .slots
            .keys()
            .map(|n| slot_key(*n))
            .collect()
    }

    pub fn snapshot(&self) -> Vec<SlotView> {
        let st = lock(&self.state);
        st.slots.iter().map(|(n, s)| view(*n, s)).collect()
    }

    pub fn get(&self, key: &str) -> Option<SlotView> {
        let n = slot_number(key)?;
        lock(&self.state).slots.get(&n).map(|s| view(n, s))
    }

    /// Sum of the channels of all connected slots.
    pub fn connected_channels(&self) -> u16 {
        let st = lock(&self.state);
        st.slots.values().map(|s| s.conn.channels()).sum()
    }

    /// Create a slot. The key is new and never used before. The NMOS receiver is
    /// inserted by the caller ([`crate::nmos::InputNode::create_slot`]).
    pub fn create_slot(&self) -> SlotView {
        let mut st = lock(&self.state);
        let number = st.next_number;
        st.next_number += 1;
        let slot = Slot {
            name: None,
            name_user_set: false,
            armed: false,
            thru: true,
            conn: Connection::Disconnected,
        };
        let v = view(number, &slot);
        st.slots.insert(number, slot);
        self.persist(&st);
        drop(st);
        self.emit(InputEvent::SlotCreated { key: v.key.clone() });
        v
    }

    /// Check that `key` may be removed now (exists, policy allows).
    pub fn check_removable(&self, key: &str) -> Result<(), InputError> {
        let n = slot_number(key).ok_or_else(|| InputError::UnknownSlot(key.into()))?;
        if !lock(&self.state).slots.contains_key(&n) {
            return Err(InputError::UnknownSlot(key.into()));
        }
        self.policy.check_change(key).map_err(InputError::Locked)
    }

    /// Remove a slot: detach its flow, drop its state. The number is not reused.
    pub fn remove_slot(&self, key: &str) -> Result<(), InputError> {
        self.check_removable(key)?;
        let n = slot_number(key).expect("checked");
        let mut st = lock(&self.state);
        let Some(slot) = st.slots.remove(&n) else {
            return Err(InputError::UnknownSlot(key.into()));
        };
        self.persist(&st);
        drop(st);
        if slot.conn.target().is_some() {
            self.attach.detach(key);
        }
        self.emit(InputEvent::SlotRemoved { key: key.into() });
        Ok(())
    }

    /// Set (or, with `None`, release) the name given by the user. A released name is
    /// taken from the next connection again.
    pub fn set_user_name(&self, key: &str, name: Option<String>) -> Result<(), InputError> {
        let n = slot_number(key).ok_or_else(|| InputError::UnknownSlot(key.into()))?;
        let mut st = lock(&self.state);
        let slot = st
            .slots
            .get_mut(&n)
            .ok_or_else(|| InputError::UnknownSlot(key.into()))?;
        match name {
            Some(name) => {
                slot.name = Some(name);
                slot.name_user_set = true;
            }
            None => slot.name_user_set = false,
        }
        let name = slot.name.clone();
        self.persist(&st);
        drop(st);
        self.emit(InputEvent::NameChanged {
            key: key.into(),
            name,
        });
        Ok(())
    }

    /// Mark a slot armed or not. Persisted; the engine is told by the control layer.
    /// `Ok(false)` when nothing changed.
    pub fn set_armed(&self, key: &str, armed: bool) -> Result<bool, InputError> {
        let n = slot_number(key).ok_or_else(|| InputError::UnknownSlot(key.into()))?;
        let mut st = lock(&self.state);
        let slot = st
            .slots
            .get_mut(&n)
            .ok_or_else(|| InputError::UnknownSlot(key.into()))?;
        if slot.armed == armed {
            return Ok(false);
        }
        slot.armed = armed;
        self.persist(&st);
        drop(st);
        self.emit(InputEvent::ArmedChanged {
            key: key.into(),
            armed,
        });
        Ok(true)
    }

    /// Switch pass-through (SPECIFICATION.md 3.4) on or off. Persisted; the engine is told
    /// by the control layer. `Ok(false)` when nothing changed.
    pub fn set_thru(&self, key: &str, thru: bool) -> Result<bool, InputError> {
        let n = slot_number(key).ok_or_else(|| InputError::UnknownSlot(key.into()))?;
        let mut st = lock(&self.state);
        let slot = st
            .slots
            .get_mut(&n)
            .ok_or_else(|| InputError::UnknownSlot(key.into()))?;
        if slot.thru == thru {
            return Ok(false);
        }
        slot.thru = thru;
        self.persist(&st);
        drop(st);
        self.emit(InputEvent::ThruChanged {
            key: key.into(),
            thru,
        });
        Ok(true)
    }

    /// Apply one IS-05 activation. `Ok` means the parameters are taken (also when the
    /// flow does not exist yet); `Err` refuses the activation.
    pub async fn activate(&self, req: ActivationRequest) -> Result<(), InputError> {
        let key = req.slot_key.as_str();
        let n = slot_number(key).ok_or_else(|| InputError::UnknownSlot(key.into()))?;
        let (current, elsewhere) = {
            let st = lock(&self.state);
            let slot = st
                .slots
                .get(&n)
                .ok_or_else(|| InputError::UnknownSlot(key.into()))?;
            let elsewhere: u16 = st
                .slots
                .iter()
                .filter(|(m, _)| **m != n)
                .map(|(_, s)| s.conn.channels())
                .sum();
            (slot.conn.clone(), elsewhere)
        };

        let wanted = match (req.master_enable, req.domain_id, req.flow_id) {
            (true, Some(domain_id), Some(flow_id)) => Some(Target {
                domain_id,
                flow_id,
                sender_id: req.sender_id,
            }),
            (true, _, _) => return Err(InputError::MissingIds),
            (false, _, _) => None,
        };

        // An activation that changes nothing is not a change of the connection.
        let same = match (&wanted, current.target()) {
            (Some(w), Some(c)) => w.domain_id == c.domain_id && w.flow_id == c.flow_id,
            (None, None) => true,
            _ => false,
        };
        if same && !matches!(current, Connection::Disconnected) {
            self.set_sender(n, wanted.and_then(|w| w.sender_id));
            return Ok(());
        }
        if same {
            return Ok(());
        }
        if !req.restore {
            self.policy.check_change(key).map_err(InputError::Locked)?;
        }

        let Some(target) = wanted else {
            self.attach.detach(key);
            self.set_connection(n, Connection::Disconnected);
            self.emit(InputEvent::Disconnected { key: key.into() });
            return Ok(());
        };

        match self
            .attach
            .attach(key, target.domain_id, target.flow_id)
            .await
        {
            Ok(info) => {
                if let Err(e) = validate(&info, elsewhere) {
                    self.undo_attach(key, &current).await;
                    return Err(e);
                }
                let channels = info.channels;
                let flow_label = info.label.clone();
                self.set_connection(n, Connection::Connected { target, info });
                self.emit(InputEvent::Connected {
                    key: key.into(),
                    channels,
                });
                self.take_name(key, n, target.sender_id, flow_label).await;
                Ok(())
            }
            Err(AttachError::FlowNotFound) => {
                // The flow may appear later: accept and wait. The old attachment (if
                // any) is released, the slot now points to the new flow.
                self.attach.detach(key);
                self.set_connection(n, Connection::Pending(target));
                self.emit(InputEvent::Pending { key: key.into() });
                Ok(())
            }
            Err(AttachError::Unsupported(m) | AttachError::Failed(m)) => Err(InputError::Attach(m)),
        }
    }

    /// Put the engine back to the state before a refused attach.
    async fn undo_attach(&self, key: &str, previous: &Connection) {
        match previous.target() {
            Some(t) => {
                if self
                    .attach
                    .attach(key, t.domain_id, t.flow_id)
                    .await
                    .is_err()
                {
                    tracing::warn!("{key}: the previous flow could not be attached again");
                    self.attach.detach(key);
                }
            }
            None => self.attach.detach(key),
        }
    }

    fn set_connection(&self, n: u32, conn: Connection) {
        if let Some(s) = lock(&self.state).slots.get_mut(&n) {
            s.conn = conn;
        }
    }

    fn set_sender(&self, n: u32, sender: Option<Uuid>) {
        let mut st = lock(&self.state);
        if let Some(s) = st.slots.get_mut(&n) {
            match &mut s.conn {
                Connection::Pending(t) | Connection::Connected { target: t, .. } => {
                    t.sender_id = sender
                }
                Connection::Disconnected => {}
            }
        }
    }

    /// Track name from the sender label, else the flow label; only while the user has
    /// not named the track.
    async fn take_name(&self, key: &str, n: u32, sender: Option<Uuid>, flow_label: Option<String>) {
        if lock(&self.state)
            .slots
            .get(&n)
            .is_none_or(|s| s.name_user_set)
        {
            return;
        }
        let from_sender = match sender {
            Some(id) => tokio::time::timeout(LABEL_LOOKUP_TIMEOUT, self.labels.sender_label(id))
                .await
                .ok()
                .flatten(),
            None => None,
        };
        let name = from_sender
            .or(flow_label)
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty());
        let Some(name) = name else { return };
        let mut st = lock(&self.state);
        let Some(slot) = st.slots.get_mut(&n) else {
            return;
        };
        // The user may have named the track while the lookup ran.
        if slot.name_user_set || slot.name.as_deref() == Some(name.as_str()) {
            return;
        }
        slot.name = Some(name.clone());
        self.persist(&st);
        drop(st);
        self.emit(InputEvent::NameChanged {
            key: key.into(),
            name: Some(name),
        });
    }

    /// Try again to attach the slots whose flow did not exist. Call about once a
    /// second. A flow that turns out not to fit (channel sum, format) is detached and the
    /// slot shows "disconnected" while IS-05 still lists the activation (TODO_: API state
    /// with reason, SPECIFICATION.md 3.6).
    pub async fn retry_pending(&self) {
        let pending: Vec<(u32, Target)> = {
            let st = lock(&self.state);
            st.slots
                .iter()
                .filter_map(|(n, s)| match &s.conn {
                    Connection::Pending(t) => Some((*n, *t)),
                    _ => None,
                })
                .collect()
        };
        for (n, target) in pending {
            let key = slot_key(n);
            let Ok(info) = self
                .attach
                .attach(&key, target.domain_id, target.flow_id)
                .await
            else {
                continue;
            };
            let elsewhere: u16 = {
                let st = lock(&self.state);
                // The slot may have changed while we waited.
                if st.slots.get(&n).map(|s| &s.conn) != Some(&Connection::Pending(target)) {
                    self.attach.detach(&key);
                    continue;
                }
                st.slots
                    .iter()
                    .filter(|(m, _)| **m != n)
                    .map(|(_, s)| s.conn.channels())
                    .sum()
            };
            if let Err(e) = validate(&info, elsewhere) {
                tracing::warn!("{key}: the flow that appeared is refused: {e}");
                self.attach.detach(&key);
                self.set_connection(n, Connection::Disconnected);
                self.emit(InputEvent::Disconnected { key });
                continue;
            }
            let channels = info.channels;
            let label = info.label.clone();
            self.set_connection(n, Connection::Connected { target, info });
            self.emit(InputEvent::Connected {
                key: key.clone(),
                channels,
            });
            self.take_name(&key, n, target.sender_id, label).await;
        }
    }

    /// Release every flow (shutdown). The IS-05 state is left as it is, so the
    /// connections come back at the next start.
    pub fn detach_all(&self) {
        let keys: Vec<String> = {
            let st = lock(&self.state);
            st.slots
                .iter()
                .filter(|(_, s)| s.conn.target().is_some())
                .map(|(n, _)| slot_key(*n))
                .collect()
        };
        for k in keys {
            self.attach.detach(&k);
        }
    }
}

fn view(n: u32, s: &Slot) -> SlotView {
    SlotView {
        key: slot_key(n),
        number: n,
        name: s.name.clone(),
        name_user_set: s.name_user_set,
        armed: s.armed,
        thru: s.thru,
        connection: s.conn.clone(),
    }
}

fn validate(info: &FlowInfo, elsewhere: u16) -> Result<(), InputError> {
    if info.sample_rate != SAMPLE_RATE {
        return Err(InputError::BadFormat(format!(
            "connection refused: the flow has {} Hz, only {SAMPLE_RATE} Hz is supported",
            info.sample_rate
        )));
    }
    if !(MIN_CHANNELS..=MAX_TOTAL_CHANNELS).contains(&info.channels) {
        return Err(InputError::BadFormat(format!(
            "connection refused: the flow has {} channels, 1 to {MAX_TOTAL_CHANNELS} are supported",
            info.channels
        )));
    }
    if u32::from(elsewhere) + u32::from(info.channels) > u32::from(MAX_TOTAL_CHANNELS) {
        return Err(InputError::TooManyChannels {
            requested: info.channels,
            elsewhere,
        });
    }
    Ok(())
}

/// Test doubles, also used by the integration tests.
pub mod testing {
    use super::*;
    use std::collections::HashMap;

    /// A [`FlowAttach`] with a table of known flows that records its calls.
    #[derive(Default)]
    pub struct FakeEngine {
        pub flows: Mutex<HashMap<Uuid, FlowInfo>>,
        /// `(slot, flow)` currently attached.
        pub attached: Mutex<HashMap<String, Uuid>>,
        pub calls: Mutex<Vec<String>>,
        pub fail_with: Mutex<Option<AttachError>>,
    }

    impl FakeEngine {
        pub fn with_flow(self, flow: Uuid, channels: u16, label: Option<&str>) -> Self {
            self.flows.lock().unwrap().insert(
                flow,
                FlowInfo {
                    channels,
                    sample_rate: SAMPLE_RATE,
                    label: label.map(Into::into),
                },
            );
            self
        }

        pub fn attached_flow(&self, slot: &str) -> Option<Uuid> {
            self.attached.lock().unwrap().get(slot).copied()
        }

        pub fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl FlowAttach for FakeEngine {
        fn attach(
            &self,
            slot_key: &str,
            _domain_id: Uuid,
            flow_id: Uuid,
        ) -> BoxFuture<'_, Result<FlowInfo, AttachError>> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("attach {slot_key} {flow_id}"));
            let result = if let Some(e) = self.fail_with.lock().unwrap().clone() {
                Err(e)
            } else {
                match self.flows.lock().unwrap().get(&flow_id) {
                    Some(info) => Ok(info.clone()),
                    None => Err(AttachError::FlowNotFound),
                }
            };
            if result.is_ok() {
                self.attached
                    .lock()
                    .unwrap()
                    .insert(slot_key.to_string(), flow_id);
            }
            Box::pin(async move { result })
        }

        fn detach(&self, slot_key: &str) {
            self.calls
                .lock()
                .unwrap()
                .push(format!("detach {slot_key}"));
            self.attached.lock().unwrap().remove(slot_key);
        }
    }

    /// A policy the test can switch.
    #[derive(Default)]
    pub struct SwitchPolicy(pub Mutex<Option<LockReason>>);

    impl SwitchPolicy {
        pub fn lock_with(&self, r: Option<LockReason>) {
            *self.0.lock().unwrap() = r;
        }
    }

    impl ConnectionPolicy for SwitchPolicy {
        fn check_change(&self, _slot_key: &str) -> Result<(), LockReason> {
            match *self.0.lock().unwrap() {
                Some(r) => Err(r),
                None => Ok(()),
            }
        }
    }

    /// Resolver with a table.
    #[derive(Default)]
    pub struct TableLabels(pub Mutex<HashMap<Uuid, String>>);

    impl SenderLabelResolver for TableLabels {
        fn sender_label(&self, sender_id: Uuid) -> BoxFuture<'_, Option<String>> {
            let l = self.0.lock().unwrap().get(&sender_id).cloned();
            Box::pin(async move { l })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap()
            .block_on(f)
    }

    struct Fixture {
        inputs: Inputs,
        engine: Arc<FakeEngine>,
        policy: Arc<SwitchPolicy>,
        labels: Arc<TableLabels>,
    }

    fn fixture(engine: FakeEngine, path: Option<PathBuf>, saved: SavedInputs) -> Fixture {
        let engine = Arc::new(engine);
        let policy = Arc::new(SwitchPolicy::default());
        let labels = Arc::new(TableLabels::default());
        let inputs = Inputs::new(saved, path, engine.clone(), policy.clone(), labels.clone());
        Fixture {
            inputs,
            engine,
            policy,
            labels,
        }
    }

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn connect(key: &str, flow: Uuid) -> ActivationRequest {
        ActivationRequest {
            slot_key: key.into(),
            master_enable: true,
            domain_id: Some(id(900)),
            flow_id: Some(flow),
            sender_id: None,
            restore: false,
        }
    }

    fn disconnect(key: &str) -> ActivationRequest {
        ActivationRequest {
            master_enable: false,
            domain_id: None,
            flow_id: None,
            ..connect(key, id(0))
        }
    }

    #[test]
    fn keys_parse_strictly() {
        assert_eq!(slot_number("in-1"), Some(1));
        assert_eq!(slot_number("in-12"), Some(12));
        for bad in [
            "in-0", "in-01", "in-", "in--1", "in-+1", "out-1", "in-1x", "",
        ] {
            assert_eq!(slot_number(bad), None, "{bad}");
        }
        assert_eq!(slot_key(7), "in-7");
    }

    #[test]
    fn create_and_remove_slots_and_never_reuse_a_key() {
        let f = fixture(FakeEngine::default(), None, SavedInputs::default());
        let a = f.inputs.create_slot();
        let b = f.inputs.create_slot();
        assert_eq!((a.key.as_str(), b.key.as_str()), ("in-1", "in-2"));
        f.inputs.remove_slot("in-2").unwrap();
        let c = f.inputs.create_slot();
        assert_eq!(c.key, "in-3");
        assert_eq!(f.inputs.keys(), ["in-1", "in-3"]);
        assert_eq!(
            f.inputs.remove_slot("in-2"),
            Err(InputError::UnknownSlot("in-2".into()))
        );
        assert_eq!(
            f.inputs.remove_slot("nonsense"),
            Err(InputError::UnknownSlot("nonsense".into()))
        );
    }

    #[test]
    fn keys_are_not_reused_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("inputs.json");
        let f = fixture(
            FakeEngine::default(),
            Some(path.clone()),
            SavedInputs::default(),
        );
        f.inputs.create_slot();
        f.inputs.create_slot();
        f.inputs.remove_slot("in-2").unwrap();
        drop(f);
        let f = fixture(
            FakeEngine::default(),
            Some(path.clone()),
            state::load_inputs(&path).unwrap(),
        );
        assert_eq!(f.inputs.keys(), ["in-1"]);
        assert_eq!(f.inputs.create_slot().key, "in-3");
    }

    #[test]
    fn removing_a_slot_releases_its_flow() {
        let flow = id(1);
        let f = fixture(
            FakeEngine::default().with_flow(flow, 2, None),
            None,
            SavedInputs::default(),
        );
        let s = f.inputs.create_slot();
        block_on(f.inputs.activate(connect(&s.key, flow))).unwrap();
        assert_eq!(f.engine.attached_flow("in-1"), Some(flow));
        f.inputs.remove_slot("in-1").unwrap();
        assert_eq!(f.engine.attached_flow("in-1"), None);
    }

    #[test]
    fn connecting_takes_format_from_the_flow() {
        let flow = id(1);
        let f = fixture(
            FakeEngine::default().with_flow(flow, 6, Some("Atmos bed")),
            None,
            SavedInputs::default(),
        );
        f.inputs.create_slot();
        let mut events = f.inputs.subscribe();
        block_on(f.inputs.activate(connect("in-1", flow))).unwrap();
        let v = f.inputs.get("in-1").unwrap();
        match v.connection {
            Connection::Connected { info, .. } => assert_eq!(info.channels, 6),
            other => panic!("{other:?}"),
        }
        assert_eq!(v.name.as_deref(), Some("Atmos bed"));
        assert_eq!(f.inputs.connected_channels(), 6);
        assert_eq!(
            events.try_recv().unwrap(),
            InputEvent::Connected {
                key: "in-1".into(),
                channels: 6
            }
        );
    }

    #[test]
    fn total_of_64_channels_is_the_limit() {
        let (a, b, c) = (id(1), id(2), id(3));
        let f = fixture(
            FakeEngine::default()
                .with_flow(a, 60, None)
                .with_flow(b, 4, None)
                .with_flow(c, 1, None),
            None,
            SavedInputs::default(),
        );
        for _ in 0..3 {
            f.inputs.create_slot();
        }
        block_on(async {
            f.inputs.activate(connect("in-1", a)).await.unwrap();
            f.inputs.activate(connect("in-2", b)).await.unwrap(); // exactly 64
            let err = f.inputs.activate(connect("in-3", c)).await.unwrap_err();
            assert_eq!(
                err,
                InputError::TooManyChannels {
                    requested: 1,
                    elsewhere: 64
                }
            );
            assert!(err.to_string().contains("limit is 64"));
        });
        // The refused flow is not left attached, the others are unchanged.
        assert_eq!(f.engine.attached_flow("in-3"), None);
        assert_eq!(f.inputs.connected_channels(), 64);
        // Freeing channels makes room.
        block_on(async {
            f.inputs.activate(disconnect("in-1")).await.unwrap();
            f.inputs.activate(connect("in-3", c)).await.unwrap();
        });
        assert_eq!(f.inputs.connected_channels(), 5);
    }

    #[test]
    fn a_refused_switch_keeps_the_previous_flow() {
        let (small, big, other) = (id(1), id(2), id(3));
        let f = fixture(
            FakeEngine::default()
                .with_flow(small, 2, None)
                .with_flow(big, 60, None)
                .with_flow(other, 10, None),
            None,
            SavedInputs::default(),
        );
        f.inputs.create_slot();
        f.inputs.create_slot();
        block_on(async {
            f.inputs.activate(connect("in-1", small)).await.unwrap();
            f.inputs.activate(connect("in-2", other)).await.unwrap();
            assert!(f.inputs.activate(connect("in-1", big)).await.is_err());
        });
        assert_eq!(f.engine.attached_flow("in-1"), Some(small));
        assert_eq!(f.inputs.connected_channels(), 12);
    }

    #[test]
    fn a_flow_outside_1_to_64_channels_or_48k_is_refused() {
        let (z, big, rate) = (id(1), id(2), id(3));
        let engine = FakeEngine::default()
            .with_flow(z, 0, None)
            .with_flow(big, 65, None)
            .with_flow(rate, 2, None);
        engine
            .flows
            .lock()
            .unwrap()
            .get_mut(&rate)
            .unwrap()
            .sample_rate = 44_100;
        let f = fixture(engine, None, SavedInputs::default());
        f.inputs.create_slot();
        for flow in [z, big, rate] {
            let e = block_on(f.inputs.activate(connect("in-1", flow))).unwrap_err();
            assert!(matches!(e, InputError::BadFormat(_)), "{e:?}");
        }
        assert_eq!(f.engine.attached_flow("in-1"), None);
    }

    #[test]
    fn locked_while_armed_recording_or_in_show_mode() {
        let flow = id(1);
        let f = fixture(
            FakeEngine::default().with_flow(flow, 2, None),
            None,
            SavedInputs::default(),
        );
        f.inputs.create_slot();
        for reason in [
            LockReason::Armed,
            LockReason::Recording,
            LockReason::ShowMode,
        ] {
            f.policy.lock_with(Some(reason));
            let e = block_on(f.inputs.activate(connect("in-1", flow))).unwrap_err();
            assert_eq!(e, InputError::Locked(reason));
            assert!(f.engine.calls().is_empty(), "no engine call while locked");
            assert_eq!(
                f.inputs.remove_slot("in-1"),
                Err(InputError::Locked(reason))
            );
        }
        f.policy.lock_with(None);
        block_on(f.inputs.activate(connect("in-1", flow))).unwrap();
        // Disconnecting is a change as well.
        f.policy.lock_with(Some(LockReason::Armed));
        assert!(block_on(f.inputs.activate(disconnect("in-1"))).is_err());
        assert_eq!(f.engine.attached_flow("in-1"), Some(flow));
        // The same activation again is no change.
        block_on(f.inputs.activate(connect("in-1", flow))).unwrap();
    }

    #[test]
    fn restore_ignores_the_policy() {
        let flow = id(1);
        let f = fixture(
            FakeEngine::default().with_flow(flow, 2, None),
            None,
            SavedInputs::default(),
        );
        f.inputs.create_slot();
        f.policy.lock_with(Some(LockReason::ShowMode));
        let mut r = connect("in-1", flow);
        r.restore = true;
        block_on(f.inputs.activate(r)).unwrap();
        assert_eq!(f.inputs.connected_channels(), 2);
    }

    #[test]
    fn armed_is_kept_persisted_and_announced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("inputs.json");
        let f = fixture(
            FakeEngine::default(),
            Some(path.clone()),
            SavedInputs::default(),
        );
        f.inputs.create_slot();
        let mut events = f.inputs.subscribe();
        assert!(!f.inputs.get("in-1").unwrap().armed);
        assert_eq!(f.inputs.set_armed("in-1", true), Ok(true));
        assert_eq!(f.inputs.set_armed("in-1", true), Ok(false));
        assert!(f.inputs.get("in-1").unwrap().armed);
        assert_eq!(
            events.try_recv().unwrap(),
            InputEvent::ArmedChanged {
                key: "in-1".into(),
                armed: true
            }
        );
        assert!(events.try_recv().is_err(), "no event when nothing changed");
        assert_eq!(
            f.inputs.set_armed("in-9", true),
            Err(InputError::UnknownSlot("in-9".into()))
        );
        // A new registry on the same file has the slot armed (no connection yet).
        let saved = state::load_inputs(&path).unwrap();
        let again = fixture(FakeEngine::default(), Some(path), saved);
        let v = again.inputs.get("in-1").unwrap();
        assert!(v.armed);
        assert_eq!(v.connection, Connection::Disconnected);
    }

    #[test]
    fn master_enable_false_releases_the_flow() {
        let flow = id(1);
        let f = fixture(
            FakeEngine::default().with_flow(flow, 2, Some("Mic")),
            None,
            SavedInputs::default(),
        );
        f.inputs.create_slot();
        block_on(async {
            f.inputs.activate(connect("in-1", flow)).await.unwrap();
            f.inputs.activate(disconnect("in-1")).await.unwrap();
        });
        assert_eq!(f.engine.attached_flow("in-1"), None);
        let v = f.inputs.get("in-1").unwrap();
        assert_eq!(v.connection, Connection::Disconnected);
        // The name taken earlier stays.
        assert_eq!(v.name.as_deref(), Some("Mic"));
        assert_eq!(f.inputs.connected_channels(), 0);
    }

    #[test]
    fn enabling_without_ids_and_unknown_slots_are_refused() {
        let f = fixture(FakeEngine::default(), None, SavedInputs::default());
        f.inputs.create_slot();
        let mut r = connect("in-1", id(1));
        r.flow_id = None;
        assert_eq!(block_on(f.inputs.activate(r)), Err(InputError::MissingIds));
        assert_eq!(
            block_on(f.inputs.activate(connect("in-9", id(1)))),
            Err(InputError::UnknownSlot("in-9".into()))
        );
    }

    #[test]
    fn name_comes_from_sender_then_flow_and_never_over_a_user_name() {
        let (flow, flow2) = (id(1), id(2));
        let sender = id(50);
        let f = fixture(
            FakeEngine::default()
                .with_flow(flow, 2, Some("Flow label"))
                .with_flow(flow2, 2, Some("Other flow")),
            None,
            SavedInputs::default(),
        );
        f.labels
            .0
            .lock()
            .unwrap()
            .insert(sender, "Sender label".into());
        f.inputs.create_slot();
        let mut r = connect("in-1", flow);
        r.sender_id = Some(sender);
        block_on(f.inputs.activate(r)).unwrap();
        assert_eq!(
            f.inputs.get("in-1").unwrap().name.as_deref(),
            Some("Sender label")
        );
        // An unknown sender falls back to the flow label.
        let mut r = connect("in-1", flow2);
        r.sender_id = Some(id(51));
        block_on(f.inputs.activate(r)).unwrap();
        assert_eq!(
            f.inputs.get("in-1").unwrap().name.as_deref(),
            Some("Other flow")
        );
        // The user names the track: a new connection does not overwrite it.
        f.inputs.set_user_name("in-1", Some("Kick".into())).unwrap();
        let mut r = connect("in-1", flow);
        r.sender_id = Some(sender);
        block_on(f.inputs.activate(r)).unwrap();
        let v = f.inputs.get("in-1").unwrap();
        assert_eq!((v.name.as_deref(), v.name_user_set), (Some("Kick"), true));
        // Releasing the user name lets the next connection name the track again.
        f.inputs.set_user_name("in-1", None).unwrap();
        block_on(f.inputs.activate(connect("in-1", flow2))).unwrap();
        assert_eq!(
            f.inputs.get("in-1").unwrap().name.as_deref(),
            Some("Other flow")
        );
    }

    #[test]
    fn a_flow_that_does_not_exist_yet_is_accepted_and_waits() {
        let flow = id(1);
        let f = fixture(FakeEngine::default(), None, SavedInputs::default());
        f.inputs.create_slot();
        block_on(f.inputs.activate(connect("in-1", flow))).unwrap();
        assert!(matches!(
            f.inputs.get("in-1").unwrap().connection,
            Connection::Pending(_)
        ));
        assert_eq!(f.inputs.connected_channels(), 0);
        // The flow appears.
        f.engine.flows.lock().unwrap().insert(
            flow,
            FlowInfo {
                channels: 2,
                sample_rate: SAMPLE_RATE,
                label: Some("Late".into()),
            },
        );
        block_on(f.inputs.retry_pending());
        assert!(matches!(
            f.inputs.get("in-1").unwrap().connection,
            Connection::Connected { .. }
        ));
        assert_eq!(f.inputs.get("in-1").unwrap().name.as_deref(), Some("Late"));
    }

    #[test]
    fn engine_errors_refuse_the_activation_with_the_reason() {
        let f = fixture(FakeEngine::default(), None, SavedInputs::default());
        f.inputs.create_slot();
        *f.engine.fail_with.lock().unwrap() =
            Some(AttachError::Unsupported("flow is video".into()));
        let e = block_on(f.inputs.activate(connect("in-1", id(1)))).unwrap_err();
        assert_eq!(e.to_string(), "the flow cannot be opened: flow is video");
        assert_eq!(
            f.inputs.get("in-1").unwrap().connection,
            Connection::Disconnected
        );
    }

    #[test]
    fn names_and_slots_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("inputs.json");
        let flow = id(1);
        let f = fixture(
            FakeEngine::default().with_flow(flow, 2, Some("Mic")),
            Some(path.clone()),
            SavedInputs::default(),
        );
        f.inputs.create_slot();
        f.inputs.create_slot();
        block_on(f.inputs.activate(connect("in-1", flow))).unwrap();
        f.inputs.set_user_name("in-2", Some("Bass".into())).unwrap();
        drop(f);
        let f = fixture(
            FakeEngine::default(),
            Some(path.clone()),
            state::load_inputs(&path).unwrap(),
        );
        let s = f.inputs.snapshot();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].name.as_deref(), Some("Mic"));
        assert!(!s[0].name_user_set);
        assert_eq!(
            (s[1].name.as_deref(), s[1].name_user_set),
            (Some("Bass"), true)
        );
        // Connections come back through IS-05, not from this file.
        assert_eq!(s[0].connection, Connection::Disconnected);
    }
}
