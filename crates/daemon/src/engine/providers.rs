//! The daemon half of the vendor SDK install flow: `UnloadProvider`, `ReloadProvider`, and telling the user that a
//! keyboard needs its SDK. The download and the files are the GUI's (`catalog` crate); the daemon only loads what
//! `installed.json` lists and never builds the HTTP client.

use std::mem;

use led_core::{
    DeviceId,
    device::{DeviceStatus, Event, SdkOffer},
    ipc::Response,
};
use platform::tray::{Notice, TrayInstall};

use super::{Engine, SlotState, devices::Device, load_provider};
use crate::client::Client;

/// What a device request gets while its provider's library is out for replacement.
pub(super) const BEING_UPDATED: &str = "provider is being updated";

impl Engine {
    fn slot_of(&self, id: &str) -> Result<usize, String> {
        self.slots
            .iter()
            .position(|s| s.factory.id() == id)
            .ok_or_else(|| format!("unknown provider {id:?}"))
    }

    /// Another connection has this provider's library out for replacement.
    fn held_by_other(&self, slot: usize, client: &Client) -> Option<String> {
        self.slots[slot]
            .held
            .filter(|&owner| owner != client.id)
            .map(|_| format!("{BEING_UPDATED} by another window"))
    }

    /// Whether the provider with factory id `provider` is out for replacement.
    pub(super) fn is_held(&self, provider: &str) -> bool {
        self.slots
            .iter()
            .any(|s| s.factory.id() == provider && s.held.is_some())
    }

    /// `UnloadProvider`: the boards go back to their own lighting, the library is unloaded (the files can then be
    /// replaced or deleted), and the boards stay listed as `SdkMissing`. Nothing loads it again until its
    /// `ReloadProvider` or until this connection closes.
    pub(super) fn unload_provider(&mut self, client: &Client, id: &str) -> Response {
        let slot = match self.slot_of(id) {
            Ok(slot) => slot,
            Err(message) => return Response::Error(message),
        };
        // It holds no library, so no file waits for it and its boards can stay as they are.
        if !self.slots[slot].factory.needs_library() {
            return Response::Ok;
        }
        if let Some(message) = self.held_by_other(slot, client) {
            return Response::Error(message);
        }
        let was_held = self.slots[slot].held.replace(client.id).is_some();
        let was_loaded = self.unload_slot(slot);
        if was_loaded || !was_held {
            self.bus.push(Event::ProviderChanged {
                provider: id.to_owned(),
            });
        }
        Response::Ok
    }

    /// `ReloadProvider`: loads the library `installed.json` names now (a loaded one is unloaded first, so two
    /// versions never share the process), checks its hash, lists the boards again and shows them the profile.
    /// A failed load leaves the boards `SdkMissing`; the reply says why.
    pub(super) fn reload_provider(&mut self, client: &Client, id: &str) -> Response {
        let slot = match self.slot_of(id) {
            Ok(slot) => slot,
            Err(message) => return Response::Error(message),
        };
        // Nothing was installed or replaced: list its boards again.
        if !self.slots[slot].factory.needs_library() {
            self.refresh_slot(slot, 0);
            return Response::Ok;
        }
        if let Some(message) = self.held_by_other(slot, client) {
            return Response::Error(message);
        }
        self.slots[slot].held = None;
        self.unload_slot(slot);
        let factory = self.slots[slot].factory;
        let reply = match load_provider(factory, self.installs.as_ref()) {
            Ok(provider) => {
                self.slots[slot].state = SlotState::Loaded(provider);
                // Lists the boards, drops the placeholders, and sends what `reconcile` renders next.
                self.refresh_slot(slot, 0);
                Response::Ok
            }
            Err(e) => Response::Error(format!("cannot load the {id} SDK: {e}")),
        };
        self.bus.push(Event::ProviderChanged {
            provider: id.to_owned(),
        });
        reply
    }

    /// The connection `client` is gone: a provider it left unloaded loads again from what `installed.json` says.
    pub(super) fn release_holds(&mut self, client: u64) {
        for slot in 0..self.slots.len() {
            if self.slots[slot].held != Some(client) {
                continue;
            }
            self.slots[slot].held = None;
            log::info!(
                "{}: the window that was updating it closed",
                self.slots[slot].factory.id()
            );
            self.refresh_slot(slot, 0);
            self.bus.push(Event::ProviderChanged {
                provider: self.slots[slot].factory.id().to_owned(),
            });
        }
    }

    /// Releases the slot's provider and drops it, which unloads the library. Its boards leave the list and, when
    /// plugged in, come back as `SdkMissing` placeholders. Returns whether a provider was loaded.
    fn unload_slot(&mut self, slot: usize) -> bool {
        self.pending.retain(|p| p.slot != slot);
        let state = mem::replace(
            &mut self.slots[slot].state,
            SlotState::Unavailable(DeviceStatus::SdkMissing),
        );
        let SlotState::Loaded(provider) = state else {
            self.sync_placeholders(slot, Some(DeviceStatus::SdkMissing));
            return false;
        };
        let id = self.slots[slot].factory.id();
        // Dropping releases the SDK (the provider's `Drop`) and unmaps the library, before anything answers: the
        // caller may delete its files next.
        drop(provider);
        log::info!("{id}: unloaded");
        let mut i = 0;
        while i < self.devices.len() {
            if self.devices[i]
                .live
                .as_ref()
                .is_some_and(|l| l.slot == slot)
            {
                let gone = self.devices.remove(i);
                // The board comes back without a frame: its scene must render again, not look up to date.
                self.scenes.remove(&gone.id);
                self.bus.push(Event::DeviceRemoved(gone.id));
            } else {
                i += 1;
            }
        }
        self.sync_placeholders(slot, Some(DeviceStatus::SdkMissing));
        true
    }

    /// Boards seen on USB whose SDK is missing, that the catalog has a build for, and whose provider is not being
    /// updated by a window right now.
    fn needing_sdk(&self) -> impl Iterator<Item = (&Device, &SdkOffer)> {
        self.devices
            .iter()
            .filter(|d| d.placeholder && d.status == DeviceStatus::SdkMissing)
            .filter(|d| !self.is_held(d.provider))
            .filter_map(|d| Some((d, d.offer.as_ref()?)))
    }

    /// One "Install <vendor> support…" item per provider that has a board waiting.
    pub(super) fn tray_installs(&self) -> Vec<TrayInstall> {
        let mut items: Vec<TrayInstall> = Vec::new();
        for (_, offer) in self.needing_sdk() {
            if !items.iter().any(|i| i.provider == offer.provider) {
                items.push(TrayInstall {
                    provider: offer.provider.clone(),
                    label: format!("Install {} support\u{2026}", offer.vendor),
                });
            }
        }
        items
    }

    /// The tray's status line while a board waits for its SDK and none works: the SDK is not there, so the model
    /// of the board is unknown and the vendor stands in for it.
    pub(super) fn missing_sdk_status(&self) -> Option<String> {
        let (_, offer) = self.needing_sdk().next()?;
        Some(format!(
            "{vendor} keyboard needs {vendor} support",
            vendor = offer.vendor
        ))
    }

    /// One notification per waiting board and run, unless the user said not to ask. A board that leaves and comes
    /// back does not get a second one; the tray's menu item stays for as long as it waits.
    pub(super) fn announce_missing_sdks(&mut self) {
        if self.profiles.settings().dont_ask_sdk_install {
            return;
        }
        let fresh: Vec<(DeviceId, SdkOffer)> = self
            .needing_sdk()
            .filter(|(d, _)| !self.notified.contains(&d.id))
            .map(|(d, offer)| (d.id.clone(), offer.clone()))
            .collect();
        for (id, offer) in fresh {
            self.notified.insert(id);
            self.host.notify(Notice {
                provider: offer.provider,
                title: format!("{} keyboard found", offer.vendor),
                text: format!(
                    "Install {} support to control its lighting. Click here to install.",
                    offer.vendor
                ),
            });
        }
    }
}
