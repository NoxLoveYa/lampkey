//! Device state as the GUI sees it: payloads of the IPC messages in `ipc`.

use std::{collections::BTreeMap, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::{
    color::Frame,
    fn_layer::BoardProfile,
    key::KeyId,
    layout::LayoutVariant,
    profile::ActiveProfile,
    provider::{Capabilities, DeviceId, LayoutChoice, LayoutStatus},
    switches::SwitchSetting,
};

/// Shown on the device card, the tray tooltip and as the status chip.
/// Text and icon come from this, never from color alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeviceStatus {
    Ready,
    /// Board found, vendor SDK not installed or not loadable. Action: install support.
    SdkMissing,
    /// Known model, variant guessed. Action: check layout.
    LayoutGuessed,
    /// Newer board than the pinned SDK: generic grid. Action: check layout.
    UnknownModel,
    /// Unplugged; writes stopped. The daemon sends the frame again on replug.
    Disconnected,
    Error(String),
    /// A board without a vendor library whose model or firmware is not known: it is never written. With what is not
    /// known ([`crate::RefusedBoard::why`]).
    Refused(String),
}

impl DeviceStatus {
    /// What is said of a board that is [`DeviceStatus::Refused`].
    pub fn refusal(why: &str) -> String {
        format!("{why}, so it leaves it alone.")
    }

    /// Status of a healthy device from its layout status.
    pub fn from_layout(status: LayoutStatus) -> Self {
        match status {
            LayoutStatus::Exact | LayoutStatus::UserOverride => DeviceStatus::Ready,
            LayoutStatus::Guessed => DeviceStatus::LayoutGuessed,
            LayoutStatus::Unknown => DeviceStatus::UnknownModel,
        }
    }
}

/// The layout of a device that has one (absent while `SdkMissing`, `Disconnected` before first detection, `Error`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceLayout {
    /// Fetch the full layout with `Request::GetLayout`.
    pub id: String,
    pub status: LayoutStatus,
    /// False shows the "unverified layout" note.
    pub verified: bool,
    /// Layouts for the manual override list.
    pub choices: Vec<LayoutChoice>,
}

/// One keyboard in the Devices list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeviceEntry {
    pub id: DeviceId,
    /// Provider catalog id, e.g. `wooting-rgb`.
    pub provider: String,
    pub name: String,
    /// `(vendor id, product id)`.
    pub usb: (u16, u16),
    pub status: DeviceStatus,
    pub layout: Option<DeviceLayout>,
    pub caps: Option<Capabilities>,
    /// Set while `status` is `SdkMissing` and the catalog has a build for this OS: what the consent dialog shows.
    #[serde(default)]
    pub sdk_offer: Option<Box<SdkOffer>>,
    /// The board's colour correction from `devices.json`; `None` sends colours as they are. Shared with the engine's
    /// own copy (serde writes the same JSON as for a plain value).
    #[serde(default)]
    pub switch: Option<Arc<SwitchSetting>>,
}

/// The vendor SDK a board needs, from the catalog the daemon holds (the signed cache, else the embedded copy).
/// The GUI shows it before anything downloads, then fetches a fresh catalog itself and installs what that says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SdkOffer {
    /// Catalog and factory id, e.g. `wooting-rgb`. Also the argument of `lampkey --gui --install <id>`.
    pub provider: String,
    /// SDK name, e.g. `Wooting RGB SDK`.
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub license: String,
    pub license_url: String,
    /// Host of the download URL, e.g. `github.com`.
    pub download_host: String,
    /// Archive size in bytes.
    pub size: u64,
    /// SHA-256 of the archive, lower-case hex.
    pub sha256: String,
    /// A vendor service that must run for the SDK to work.
    pub requires: Option<String>,
}

/// Progress of the layout check. The GUI draws `layout_id` (`Request::GetLayout`), highlights `key`
/// and reads one key press from the user (its own window has focus) for `Request::LayoutCheckAnswer`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum LayoutCheckState {
    /// Key `key` is lit on the keyboard. `step` counts from 1.
    Step {
        step: u8,
        of: u8,
        key: KeyId,
        layout_id: String,
    },
    /// The answers pick this layout. The GUI shows it and applies it with `Request::SetLayoutOverride`.
    Done {
        layout_id: String,
        name: String,
        variant: LayoutVariant,
    },
    /// The answers fit no layout: the GUI offers the manual list.
    Inconclusive,
}

/// Daemon-initiated messages, sent only after `Request::Subscribe`. They can arrive between a
/// request and its reply, so a client reads `Response::Event` apart from the replies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// A device appeared or its status, layout or capabilities changed.
    DeviceChanged(DeviceEntry),
    /// A device left the list (its provider was removed).
    DeviceRemoved(DeviceId),
    /// `Topic::Devices`. The vendor SDK of provider `provider` was loaded, unloaded or failed to load after a
    /// `ReloadProvider` or `UnloadProvider`; its devices also arrive as `DeviceChanged`. Sent to every subscriber, so
    /// a second GUI window learns about an install the first one made.
    ProviderChanged { provider: String },
    /// `Topic::Devices`. The user chose "Install <vendor> support…" in the tray while this GUI is open: show the
    /// consent dialog for provider `provider` (the same one `lampkey --gui --install <provider>` opens).
    OpenInstall { provider: String },
    /// `Topic::Devices`. The light of the keyboards was switched off or on (`Request::SetLight`, the tray). Also right
    /// after `Subscribe` while it is off: a window that hears nothing takes it as on.
    Light(bool),

    /// `Topic::Preview`. What the profile renders on `device` now, before brightness (the colors the
    /// profile designs), and the keys physically down. Sent only while subscribed, when the frame or
    /// the keys change, at most at the profile's frame rate. Static profile: one event per change, then none.
    Preview {
        device: DeviceId,
        frame: Frame,
        keys_down: Vec<KeyId>,
    },
    /// `Topic::Profiles`. Profiles were created, renamed, saved, duplicated, imported or deleted:
    /// the list is stale, send `Request::ListProfiles`.
    ProfilesChanged,
    /// `Topic::Preview`, to the window that sent `Request::ShowLabels` only. The keys of `device` that the user has set
    /// to something else than their caps say, by the active profile of the vendor's app, with a short name for each:
    /// those of its `Fn` layer while `Fn` is held. And that profile, while it is known. All of it: it replaces what was
    /// sent before, empty included.
    Labels {
        device: DeviceId,
        labels: BTreeMap<KeyId, String>,
        profile: Option<BoardProfile>,
    },
    /// `Topic::Profiles`. The active profile changed (tray, `SetActiveProfile`, a delete) or its
    /// `unsaved` mark did (a draft started, was saved or reverted).
    ActiveProfile(ActiveProfile),
}

/// What a client can subscribe to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Topic {
    Devices,
    /// Frames and key states: `Event::Preview`. The GUI subscribes while the Lighting screen is
    /// visible. The daemon registers Raw Input while anyone is subscribed.
    Preview,
    /// `Event::ProfilesChanged` and `Event::ActiveProfile`.
    Profiles,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_from_layout_status() {
        assert_eq!(
            DeviceStatus::from_layout(LayoutStatus::Exact),
            DeviceStatus::Ready
        );
        assert_eq!(
            DeviceStatus::from_layout(LayoutStatus::UserOverride),
            DeviceStatus::Ready
        );
        assert_eq!(
            DeviceStatus::from_layout(LayoutStatus::Guessed),
            DeviceStatus::LayoutGuessed
        );
        assert_eq!(
            DeviceStatus::from_layout(LayoutStatus::Unknown),
            DeviceStatus::UnknownModel
        );
    }
}
