//! NMOS senders of the pass-through (SPECIFICATION.md 3.4): one IS-04 Source, Flow and
//! Sender per connected input, in the own output domain, and the IS-05 state of the
//! sender, whose `master_enable` mirrors the input's `thru` switch.
//!
//! Origin: the way the resources are registered, updated and erased, and the IS-05 state
//! after a format change, follow `src/outputs.rs` of `LeeO86/mxl-audio-mixer` (MIT).
//! Everything here is a proposal (see SPECIFICATION.md 3.4).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use mxl_nmos::{
    media_types, ActiveConnection, Channel, Flow, Node, Rational, ResourceType, Role, Sender,
    Source, StagedConnection,
};
use uuid::Uuid;

use crate::engine::libmxl::output_flow_id;
use crate::inputs::{Connection, SlotView, SAMPLE_RATE};
use crate::nmos::DEVICE_KEY;

/// Prefix of the key of a sender; the rest is the number of the slot (`in-<n>`).
pub const KEY_PREFIX: &str = "out-";

/// Key of the sender of slot `number` (`out-<n>`). The IS-04 ids derive from it and
/// `NMOS_SEED`.
pub fn sender_key(number: u32) -> String {
    format!("{KEY_PREFIX}{number}")
}

/// Sender, flow and source label: `<NMOS_LABEL> Ausgang N` (proposal, like the receiver
/// label `<NMOS_LABEL> Eingang N`). `N` is the number of the slot, which is never reused.
pub fn sender_label(node_label: &str, number: u32) -> String {
    format!("{node_label} Ausgang {number}")
}

/// The pass-through side the senders need: the own output domain and the switch.
pub trait ThruOutput: Send + Sync {
    /// Id of the own output domain. `None`: there is no output (no `MXL_OUTPUT_DOMAIN_DIR`,
    /// no libmxl, or the domain is unusable): then there are no senders.
    fn domain_id(&self) -> Option<Uuid>;
    /// Switch the pass-through of a slot in the engine (the registry's copy is set by the
    /// caller).
    fn set_thru(&self, slot_key: &str, on: bool) -> Result<(), String>;
}

/// What a published sender is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    pub slot_key: String,
    pub number: u32,
    pub channels: u16,
    pub domain: Uuid,
    /// The MXL flow id of the output flow (not the IS-04 flow id).
    pub flow: Uuid,
}

/// The published senders by sender key (`out-<n>`), shared with the activation callback.
pub type PublishedSenders = Arc<Mutex<BTreeMap<String, Published>>>;

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A sender that should exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Want {
    pub published: Published,
    pub thru: bool,
}

/// Which senders should exist: one per connected slot with a known channel count, if
/// there is an output domain.
pub fn plan(views: &[SlotView], domain: Option<Uuid>) -> Vec<Want> {
    let Some(domain) = domain else {
        return Vec::new();
    };
    views
        .iter()
        .filter_map(|v| match &v.connection {
            Connection::Connected { info, .. } if info.channels > 0 => Some(Want {
                published: Published {
                    slot_key: v.key.clone(),
                    number: v.number,
                    channels: info.channels,
                    domain,
                    flow: output_flow_id(domain, &v.key, usize::from(info.channels)),
                },
                thru: v.thru,
            }),
            _ => None,
        })
        .collect()
}

fn description(p: &Published) -> String {
    format!(
        "aRec pass-through of input {}, {} channel{}",
        p.number,
        p.channels,
        if p.channels == 1 { "" } else { "s" }
    )
}

/// Register (or update) Source, Flow and Sender of `p`. The keys stay, so the IS-04 ids
/// stay; the Source takes the new channels and the Sender the new `mxl_flow_id`.
fn register(node: &Node, key: &str, label: &str, p: &Published) -> Result<(), mxl_nmos::Error> {
    let description = description(p);
    let channels = (1..=p.channels)
        .map(|c| Channel::new(c.to_string()))
        .collect();
    let mut source = Source::audio(key, DEVICE_KEY, channels);
    source.label = label.to_string();
    source.description = description.clone();
    mxl_nmos::add_group_hint(&mut source.tags, label, "Audio");
    node.insert_source(source)?;
    let mut flow = Flow::audio(
        key,
        key,
        DEVICE_KEY,
        media_types::AUDIO_FLOAT32,
        Rational::new(SAMPLE_RATE, 1),
        Some(32),
    );
    flow.label = label.to_string();
    flow.description = description.clone();
    mxl_nmos::add_group_hint(&mut flow.tags, label, "Audio");
    node.insert_flow(flow)?;
    let mut sender = Sender::mxl(key, key, DEVICE_KEY);
    sender.label = label.to_string();
    sender.description = description;
    sender.mxl_domain_id = Some(p.domain);
    sender.mxl_flow_id = Some(p.flow);
    mxl_nmos::add_group_hint(&mut sender.tags, label, "Audio");
    node.insert_sender(sender)
}

/// Make the IS-05 state of the sender equal to the switch and the output flow. What a
/// controller has staged is left alone while the state is right already.
fn mirror(node: &Node, key: &str, p: &Published, thru: bool) -> Result<(), mxl_nmos::Error> {
    let (Some(staged), Some(active)) = (
        node.staged(Role::Sender, key),
        node.active(Role::Sender, key),
    ) else {
        return Ok(());
    };
    let right = active.master_enable == thru
        && active.mxl_domain_id == Some(p.domain)
        && active.mxl_flow_id == Some(p.flow);
    if right {
        return Ok(());
    }
    node.set_staged(
        Role::Sender,
        key,
        StagedConnection {
            master_enable: thru,
            mxl_domain_id: Some(p.domain).into(),
            mxl_flow_id: Some(p.flow).into(),
            ..staged
        },
    )?;
    node.set_active(
        Role::Sender,
        key,
        ActiveConnection {
            master_enable: thru,
            mxl_domain_id: Some(p.domain),
            mxl_flow_id: Some(p.flow),
            ..active
        },
    )
}

/// Bring the senders of `node` in line with `wants`: register new ones and changed ones,
/// erase those that are gone, mirror `thru` into IS-05. Returns the errors.
pub fn sync(
    node: &Node,
    published: &PublishedSenders,
    node_label: &str,
    wants: &[Want],
) -> Vec<String> {
    let mut errors = Vec::new();
    let mut map = lock(published);
    let gone: Vec<String> = map
        .iter()
        .filter(|(_, p)| !wants.iter().any(|w| w.published.slot_key == p.slot_key))
        .map(|(k, _)| k.clone())
        .collect();
    for key in gone {
        // Erasing the Source takes Flow and Sender (and their IS-05 state) with it.
        if let Err(e) = node.erase(ResourceType::Source, &key) {
            errors.push(format!("{key}: erasing the sender failed: {e}"));
        }
        map.remove(&key);
    }
    for w in wants {
        let key = sender_key(w.published.number);
        if map.get(&key) != Some(&w.published) {
            let label = sender_label(node_label, w.published.number);
            if let Err(e) = register(node, &key, &label, &w.published) {
                errors.push(format!("{key}: registering the sender failed: {e}"));
                continue;
            }
            map.insert(key.clone(), w.published.clone());
        }
        if let Err(e) = mirror(node, &key, &w.published, w.thru) {
            errors.push(format!("{key}: IS-05 state of the sender: {e}"));
        }
    }
    errors
}

/// Attrappe for tests.
pub mod testing {
    use super::*;

    /// A [`ThruOutput`] with a fixed output domain that records the switch calls.
    pub struct FakeThru {
        pub domain: Mutex<Option<Uuid>>,
        pub calls: Mutex<Vec<(String, bool)>>,
        pub fail_with: Mutex<Option<String>>,
    }

    impl FakeThru {
        pub fn new(domain: Option<Uuid>) -> Self {
            Self {
                domain: Mutex::new(domain),
                calls: Mutex::new(Vec::new()),
                fail_with: Mutex::new(None),
            }
        }

        pub fn calls(&self) -> Vec<(String, bool)> {
            lock(&self.calls).clone()
        }
    }

    impl ThruOutput for FakeThru {
        fn domain_id(&self) -> Option<Uuid> {
            *lock(&self.domain)
        }

        fn set_thru(&self, slot_key: &str, on: bool) -> Result<(), String> {
            if let Some(e) = lock(&self.fail_with).clone() {
                return Err(e);
            }
            lock(&self.calls).push((slot_key.to_string(), on));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inputs::{FlowInfo, Target};

    fn view(n: u32, channels: Option<u16>, thru: bool) -> SlotView {
        SlotView {
            key: format!("in-{n}"),
            number: n,
            name: None,
            name_user_set: false,
            armed: false,
            thru,
            connection: match channels {
                None => Connection::Disconnected,
                Some(c) => Connection::Connected {
                    target: Target {
                        domain_id: Uuid::nil(),
                        flow_id: Uuid::nil(),
                        sender_id: None,
                    },
                    info: FlowInfo {
                        channels: c,
                        sample_rate: SAMPLE_RATE,
                        label: None,
                    },
                },
            },
        }
    }

    #[test]
    fn labels_and_keys() {
        assert_eq!(sender_key(3), "out-3");
        assert_eq!(sender_label("aRec", 3), "aRec Ausgang 3");
    }

    #[test]
    fn plan_has_one_sender_per_connected_slot_and_none_without_a_domain() {
        let domain = Uuid::from_u128(7);
        let views = [
            view(1, Some(2), true),
            view(2, None, true),
            view(3, Some(6), false),
            view(4, Some(0), true),
        ];
        let p = plan(&views, Some(domain));
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].published.slot_key, "in-1");
        assert_eq!(p[0].published.channels, 2);
        assert!(p[0].thru);
        assert_eq!(p[0].published.flow, output_flow_id(domain, "in-1", 2));
        // thru off: the sender stays, switched off.
        assert_eq!(p[1].published.number, 3);
        assert!(!p[1].thru);
        assert!(plan(&views, None).is_empty());
    }

    #[test]
    fn another_channel_count_is_another_mxl_flow_of_the_same_sender() {
        let domain = Uuid::from_u128(7);
        let a = plan(&[view(1, Some(2), true)], Some(domain));
        let b = plan(&[view(1, Some(4), true)], Some(domain));
        assert_ne!(a[0].published.flow, b[0].published.flow);
        assert_eq!(
            sender_key(a[0].published.number),
            sender_key(b[0].published.number)
        );
    }
}
