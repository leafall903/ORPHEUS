use std::{collections::BTreeMap, io};

use serde::Deserialize;

use super::catalog::{invalid, keyed_by_guid};

#[derive(Default, Deserialize)]
pub(super) struct RawRayReceiverCatalog {
    bindings: BTreeMap<String, String>,
    receivers: BTreeMap<String, RawRayReceiver>,
}

#[derive(Deserialize)]
struct RawRayReceiver {
    default: [u32; 2],
    overrides: BTreeMap<String, [u32; 2]>,
}

#[derive(Debug)]
pub(super) struct RayReceiverCatalog {
    bindings: BTreeMap<u64, u64>,
    receivers: BTreeMap<u64, RayReceiver>,
}

#[derive(Debug)]
struct RayReceiver {
    default: [u32; 2],
    overrides: BTreeMap<u64, [u32; 2]>,
}

impl RayReceiverCatalog {
    pub(super) fn load(raw: RawRayReceiverCatalog) -> io::Result<Self> {
        let mut receivers = BTreeMap::new();
        for (guid, raw) in keyed_by_guid(raw.receivers)? {
            let overrides = keyed_by_guid(raw.overrides)?;
            if guid >> 48 != 0x0E90 || overrides.keys().any(|profile| profile >> 48 != 0x0690) {
                return Err(invalid("invalid ray receiver or override profile GUID"));
            }
            receivers.insert(
                guid,
                RayReceiver {
                    default: raw.default,
                    overrides,
                },
            );
        }
        let mut bindings = BTreeMap::new();
        for (definition, receiver) in keyed_by_guid(raw.bindings)? {
            let receiver =
                u64::from_str_radix(receiver.trim_start_matches("0x"), 16).map_err(invalid)?;
            if definition >> 48 != 0x0400 || !receivers.contains_key(&receiver) {
                return Err(invalid("invalid entity ray receiver binding"));
            }
            bindings.insert(definition, receiver);
        }
        Ok(Self {
            bindings,
            receivers,
        })
    }

    pub(super) fn flags(&self, definition: u64, profile: u64) -> Option<[u32; 2]> {
        let receiver = self.receivers.get(self.bindings.get(&definition)?)?;
        Some(
            receiver
                .overrides
                .get(&profile)
                .copied()
                .unwrap_or(receiver.default),
        )
    }
}
