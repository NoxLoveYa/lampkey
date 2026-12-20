//! What the Devices screen and the title bar menu show for a `DeviceEntry`: status chip, note, layout label,
//! actions. Plain data, so the rules are tested without a window.

use led_core::{
    DeviceId, LayoutStatus,
    device::{DeviceEntry, DeviceStatus, SdkOffer},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ok,
    Warn,
    Neutral,
    Err,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: DeviceId,
    pub name: String,
    /// `31E3:1400 · Wooting RGB SDK`
    pub meta: String,
    pub note: String,
    pub note_kind: Kind,
    pub status: &'static str,
    pub kind: Kind,
    /// Empty when the device has no layout to show.
    pub layout_label: String,
    pub can_pick_layout: bool,
    pub can_check: bool,
    /// Disconnected or in error: Retry asks the daemon for the list again.
    pub can_retry: bool,
    pub sdk_missing: bool,
    /// "Install Wooting support": set when the SDK is missing and the catalog has a download for it.
    pub install_label: String,
    pub in_use: bool,
    pub usable: bool,
}

/// What the strip over the Lighting stage says about the selected device: `{name} {message}`, and the one action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Banner {
    pub name: String,
    pub message: String,
    pub kind: Kind,
    pub action: Option<BannerAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerAction {
    CheckLayout,
    Retry,
    /// Opens the consent dialog of the SDK the keyboard needs.
    InstallSdk,
}

impl BannerAction {
    pub fn label(self) -> &'static str {
        match self {
            BannerAction::CheckLayout => "Check layout",
            BannerAction::Retry => "Retry",
            BannerAction::InstallSdk => "Install support",
        }
    }
}

/// One entry of the layout list: `id` is empty for "Auto".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutItem {
    pub id: String,
    pub name: String,
    pub note: String,
    pub current: bool,
}

fn provider_name(provider: &str) -> String {
    match provider {
        "wooting-rgb" => "Wooting RGB SDK".into(),
        other => other.to_owned(),
    }
}

/// The download that fixes a missing SDK, when the catalog has one for this computer.
pub fn install_offer(entry: &DeviceEntry) -> Option<&SdkOffer> {
    match entry.status {
        DeviceStatus::SdkMissing => entry.sdk_offer.as_deref(),
        _ => None,
    }
}

/// Lighting can draw and paint this device: it has a layout and the board answers.
pub fn is_usable(entry: &DeviceEntry) -> bool {
    entry.layout.is_some()
        && matches!(
            entry.status,
            DeviceStatus::Ready | DeviceStatus::LayoutGuessed | DeviceStatus::UnknownModel
        )
}

/// The keyboard needs the user to do something: the Devices badge in the nav rail counts these.
pub fn needs_attention(entry: &DeviceEntry) -> bool {
    matches!(
        entry.status,
        DeviceStatus::SdkMissing | DeviceStatus::LayoutGuessed | DeviceStatus::Error(_)
    )
}

pub fn status_text(status: &DeviceStatus) -> &'static str {
    match status {
        DeviceStatus::Ready => "Ready",
        DeviceStatus::SdkMissing => "SDK needed",
        DeviceStatus::LayoutGuessed => "Layout guessed",
        DeviceStatus::UnknownModel => "Unknown model",
        DeviceStatus::Disconnected => "Disconnected",
        DeviceStatus::Error(_) => "Error",
    }
}

pub fn status_kind(status: &DeviceStatus) -> Kind {
    match status {
        DeviceStatus::Ready => Kind::Ok,
        DeviceStatus::SdkMissing | DeviceStatus::LayoutGuessed => Kind::Warn,
        DeviceStatus::UnknownModel | DeviceStatus::Disconnected => Kind::Neutral,
        DeviceStatus::Error(_) => Kind::Err,
    }
}

/// Name of the layout in use: from the choices when listed, else the id.
fn layout_name(entry: &DeviceEntry) -> Option<String> {
    let layout = entry.layout.as_ref()?;
    Some(
        layout
            .choices
            .iter()
            .find(|c| c.id == layout.id)
            .map_or_else(|| layout.id.clone(), |c| c.name.clone()),
    )
}

fn note(entry: &DeviceEntry) -> (String, Kind) {
    match &entry.status {
        DeviceStatus::Error(message) => (message.clone(), Kind::Err),
        DeviceStatus::SdkMissing => match &entry.sdk_offer {
            Some(offer) => (
                format!("Needs the {}. It isn't installed yet.", offer.name),
                Kind::Neutral,
            ),
            None => (
                "Support for this keyboard isn't available on this computer yet.".into(),
                Kind::Neutral,
            ),
        },
        DeviceStatus::Disconnected => (
            "Unplugged. Colors come back when it is plugged in again.".into(),
            Kind::Neutral,
        ),
        DeviceStatus::UnknownModel => (
            "Newer model than this SDK knows: showing a generic grid.".into(),
            Kind::Neutral,
        ),
        DeviceStatus::LayoutGuessed => ("Layout not verified yet".into(), Kind::Warn),
        DeviceStatus::Ready if entry.layout.as_ref().is_some_and(|l| !l.verified) => {
            ("Unverified layout".into(), Kind::Warn)
        }
        DeviceStatus::Ready => (String::new(), Kind::Neutral),
    }
}

pub fn row(entry: &DeviceEntry, in_use: bool) -> Row {
    let (note, note_kind) = note(entry);
    let layout = entry.layout.as_ref();
    let layout_label = match (layout, layout_name(entry)) {
        (Some(l), Some(name)) => match l.status {
            LayoutStatus::Exact | LayoutStatus::Unknown => format!("Auto: {name}"),
            LayoutStatus::Guessed => format!("Guess: {name}"),
            LayoutStatus::UserOverride => format!("Custom: {name}"),
        },
        _ => String::new(),
    };
    let live = !matches!(
        entry.status,
        DeviceStatus::SdkMissing | DeviceStatus::Error(_)
    );
    let needs_check = layout.is_some_and(|l| {
        matches!(l.status, LayoutStatus::Guessed | LayoutStatus::Unknown) || !l.verified
    });
    Row {
        id: entry.id.clone(),
        name: entry.name.clone(),
        meta: format!(
            "{:04X}:{:04X} · {}",
            entry.usb.0,
            entry.usb.1,
            provider_name(&entry.provider)
        ),
        note,
        note_kind,
        status: status_text(&entry.status),
        kind: status_kind(&entry.status),
        layout_label,
        can_pick_layout: live && layout.is_some_and(|l| !l.choices.is_empty()),
        can_check: is_usable(entry) && needs_check,
        can_retry: matches!(
            entry.status,
            DeviceStatus::Disconnected | DeviceStatus::Error(_)
        ),
        sdk_missing: entry.status == DeviceStatus::SdkMissing,
        install_label: install_offer(entry)
            .map(|o| format!("Install {} support", o.vendor))
            .unwrap_or_default(),
        in_use,
        usable: is_usable(entry),
    }
}

/// The banner over the stage for the device Lighting draws; `None` when the keyboard is fine. It stays as long as
/// the problem does.
pub fn banner(entry: &DeviceEntry) -> Option<Banner> {
    let (message, kind, action) = match &entry.status {
        DeviceStatus::Ready => return None,
        DeviceStatus::SdkMissing => (
            "needs lighting support before changes reach it.".to_owned(),
            Kind::Warn,
            install_offer(entry).map(|_| BannerAction::InstallSdk),
        ),
        DeviceStatus::LayoutGuessed => (
            "layout is a guess. Check it so keys light in the right place.".to_owned(),
            Kind::Warn,
            Some(BannerAction::CheckLayout),
        ),
        DeviceStatus::UnknownModel => (
            "is not supported yet. You can still edit the profile.".to_owned(),
            Kind::Neutral,
            None,
        ),
        DeviceStatus::Disconnected => (
            "is disconnected. Changes apply when it is back.".to_owned(),
            Kind::Neutral,
            Some(BannerAction::Retry),
        ),
        DeviceStatus::Error(why) => (
            format!("can't be lit. {why}"),
            Kind::Err,
            Some(BannerAction::Retry),
        ),
    };
    Some(Banner {
        name: entry.name.clone(),
        message,
        kind,
        action,
    })
}

/// The layout list of a device: "Auto" first, then every choice.
pub fn layout_items(entry: &DeviceEntry) -> Vec<LayoutItem> {
    let Some(layout) = &entry.layout else {
        return Vec::new();
    };
    let overridden = layout.status == LayoutStatus::UserOverride;
    let mut items = vec![LayoutItem {
        id: String::new(),
        name: "Auto (detected)".into(),
        note: "What the keyboard reports".into(),
        current: !overridden,
    }];
    items.extend(layout.choices.iter().map(|c| LayoutItem {
        id: c.id.clone(),
        name: c.name.clone(),
        note: if c.verified {
            String::new()
        } else {
            "Not verified yet".into()
        },
        current: overridden && c.id == layout.id,
    }));
    items
}

/// The device Lighting should draw: `current` while it is still listed and usable, else the first usable
/// device, else the first one (so the title bar still names a keyboard that isn't ready).
pub fn default_selection(devices: &[DeviceEntry], current: Option<&DeviceId>) -> Option<DeviceId> {
    let kept = current.and_then(|id| devices.iter().find(|d| &d.id == id));
    kept.filter(|d| is_usable(d))
        .or_else(|| devices.iter().find(|d| is_usable(d)))
        .or(kept)
        .or_else(|| devices.first())
        .map(|d| d.id.clone())
}

#[cfg(test)]
mod tests {
    use led_core::{
        LayoutVariant,
        device::DeviceLayout,
        provider::{Capabilities, LayoutChoice, Lighting},
    };

    use super::*;

    pub fn entry(id: &str, status: DeviceStatus, layout_status: LayoutStatus) -> DeviceEntry {
        let layout = !matches!(status, DeviceStatus::SdkMissing | DeviceStatus::Error(_));
        DeviceEntry {
            id: DeviceId(id.into()),
            provider: "wooting-rgb".into(),
            name: format!("Wooting {id}"),
            usb: (0x31E3, 0x1400),
            status,
            layout: layout.then(|| DeviceLayout {
                id: "wooting-80he-iso".into(),
                status: layout_status,
                verified: layout_status != LayoutStatus::Guessed,
                choices: vec![
                    LayoutChoice {
                        id: "wooting-80he-ansi".into(),
                        name: "ANSI".into(),
                        variant: LayoutVariant::Ansi,
                        verified: true,
                    },
                    LayoutChoice {
                        id: "wooting-80he-iso".into(),
                        name: "ISO".into(),
                        variant: LayoutVariant::Iso,
                        verified: false,
                    },
                ],
            }),
            caps: Some(Capabilities {
                lighting: Lighting::PerKey,
                max_fps: 60,
            }),
            sdk_offer: None,
            switch: None,
        }
    }

    #[test]
    fn one_status_chip_per_status() {
        let cases = [
            (DeviceStatus::Ready, "Ready", Kind::Ok),
            (DeviceStatus::SdkMissing, "SDK needed", Kind::Warn),
            (DeviceStatus::LayoutGuessed, "Layout guessed", Kind::Warn),
            (DeviceStatus::UnknownModel, "Unknown model", Kind::Neutral),
            (DeviceStatus::Disconnected, "Disconnected", Kind::Neutral),
            (DeviceStatus::Error("x".into()), "Error", Kind::Err),
        ];
        for (status, text, kind) in cases {
            let r = row(&entry("a", status, LayoutStatus::Exact), false);
            assert_eq!((r.status, r.kind), (text, kind));
        }
    }

    #[test]
    fn ready_device_has_no_note_and_no_check() {
        let mut e = entry("a", DeviceStatus::Ready, LayoutStatus::Exact);
        e.layout.as_mut().unwrap().verified = true;
        let r = row(&e, true);
        assert_eq!(r.note, "");
        assert!(!r.can_check && r.can_pick_layout && r.usable && r.in_use);
        assert_eq!(r.layout_label, "Auto: ISO");
        assert_eq!(r.meta, "31E3:1400 · Wooting RGB SDK");
    }

    #[test]
    fn guessed_and_unknown_offer_the_layout_check() {
        let r = row(
            &entry("a", DeviceStatus::LayoutGuessed, LayoutStatus::Guessed),
            false,
        );
        assert!(r.can_check);
        assert_eq!(r.layout_label, "Guess: ISO");
        assert_eq!(r.note, "Layout not verified yet");
        let r = row(
            &entry("a", DeviceStatus::UnknownModel, LayoutStatus::Unknown),
            false,
        );
        assert!(r.can_check);
        // Unverified layout on a Ready board.
        let mut e = entry("a", DeviceStatus::Ready, LayoutStatus::Exact);
        e.layout.as_mut().unwrap().verified = false;
        let r = row(&e, false);
        assert!(r.can_check);
        assert_eq!(
            (r.note.as_str(), r.note_kind),
            ("Unverified layout", Kind::Warn)
        );
    }

    #[test]
    fn user_override_reads_custom() {
        let r = row(
            &entry("a", DeviceStatus::Ready, LayoutStatus::UserOverride),
            false,
        );
        assert_eq!(r.layout_label, "Custom: ISO");
    }

    #[test]
    fn sdk_missing_has_no_layout_no_check_and_the_install_slot() {
        let r = row(
            &entry("a", DeviceStatus::SdkMissing, LayoutStatus::Exact),
            false,
        );
        assert!(r.sdk_missing && !r.can_check && !r.can_pick_layout && !r.usable);
        assert_eq!(r.layout_label, "");
        // The catalog has no build for this computer: nothing to install.
        assert_eq!(r.install_label, "");
        assert_eq!(
            r.note,
            "Support for this keyboard isn't available on this computer yet."
        );
    }

    fn offer() -> SdkOffer {
        SdkOffer {
            provider: "wooting-rgb".into(),
            name: "Wooting RGB SDK".into(),
            vendor: "Wooting".into(),
            version: "1.8.0".into(),
            license: "MPL-2.0".into(),
            license_url: "https://example.test/license".into(),
            download_host: "example.test".into(),
            size: 1,
            sha256: "00".into(),
            requires: None,
        }
    }

    #[test]
    fn a_missing_sdk_with_a_download_offers_the_install_on_the_row_and_the_banner() {
        let mut e = entry("a", DeviceStatus::SdkMissing, LayoutStatus::Exact);
        e.sdk_offer = Some(Box::new(offer()));
        let r = row(&e, false);
        assert_eq!(r.install_label, "Install Wooting support");
        assert_eq!(r.note, "Needs the Wooting RGB SDK. It isn't installed yet.");
        let b = banner(&e).unwrap();
        assert_eq!(b.action, Some(BannerAction::InstallSdk));
        assert_eq!(BannerAction::InstallSdk.label(), "Install support");
        // A ready keyboard never offers it, even with a stale offer.
        e.status = DeviceStatus::Ready;
        assert_eq!(row(&e, false).install_label, "");
    }

    #[test]
    fn only_a_disconnected_or_failed_device_offers_retry() {
        let can_retry =
            |status: DeviceStatus| row(&entry("a", status, LayoutStatus::Exact), false).can_retry;
        assert!(can_retry(DeviceStatus::Disconnected));
        assert!(can_retry(DeviceStatus::Error("x".into())));
        assert!(!can_retry(DeviceStatus::Ready));
        assert!(!can_retry(DeviceStatus::SdkMissing));
        assert!(!can_retry(DeviceStatus::LayoutGuessed));
    }

    #[test]
    fn only_a_device_that_needs_the_user_counts_for_the_badge() {
        let counts =
            |status: DeviceStatus| needs_attention(&entry("a", status, LayoutStatus::Exact));
        assert!(counts(DeviceStatus::SdkMissing));
        assert!(counts(DeviceStatus::LayoutGuessed));
        assert!(counts(DeviceStatus::Error("x".into())));
        assert!(!counts(DeviceStatus::Ready));
        assert!(!counts(DeviceStatus::UnknownModel));
        assert!(!counts(DeviceStatus::Disconnected));
    }

    #[test]
    fn the_banner_names_the_problem_and_offers_at_most_one_action() {
        let b = |status: DeviceStatus| banner(&entry("a", status, LayoutStatus::Exact));
        assert_eq!(b(DeviceStatus::Ready), None);
        let sdk = b(DeviceStatus::SdkMissing).unwrap();
        // No download for this computer: the banner explains and offers nothing.
        assert_eq!((sdk.kind, sdk.action), (Kind::Warn, None));
        assert_eq!(sdk.name, "Wooting a");
        let guessed = b(DeviceStatus::LayoutGuessed).unwrap();
        assert_eq!(guessed.action, Some(BannerAction::CheckLayout));
        let unknown = b(DeviceStatus::UnknownModel).unwrap();
        assert_eq!(unknown.action, None);
        let gone = b(DeviceStatus::Disconnected).unwrap();
        assert_eq!(gone.action, Some(BannerAction::Retry));
        let failed = b(DeviceStatus::Error("Windows blocked access.".into())).unwrap();
        assert_eq!(failed.kind, Kind::Err);
        assert!(failed.message.ends_with("Windows blocked access."));
        assert_eq!(failed.action, Some(BannerAction::Retry));
    }

    #[test]
    fn error_shows_the_message_and_disconnected_keeps_the_layout_select() {
        let r = row(
            &entry(
                "a",
                DeviceStatus::Error("hid read failed".into()),
                LayoutStatus::Exact,
            ),
            false,
        );
        assert_eq!(
            (r.note.as_str(), r.note_kind),
            ("hid read failed", Kind::Err)
        );
        assert!(!r.usable && !r.can_pick_layout);
        let r = row(
            &entry("a", DeviceStatus::Disconnected, LayoutStatus::Exact),
            false,
        );
        assert!(r.can_pick_layout && !r.usable && !r.can_check);
    }

    #[test]
    fn layout_list_starts_with_auto() {
        let e = entry("a", DeviceStatus::Ready, LayoutStatus::Exact);
        let items = layout_items(&e);
        assert_eq!(
            items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(),
            ["Auto (detected)", "ANSI", "ISO"]
        );
        assert!(items[0].current && !items[1].current && !items[2].current);
        assert_eq!(items[2].note, "Not verified yet");

        let e = entry("a", DeviceStatus::Ready, LayoutStatus::UserOverride);
        let items = layout_items(&e);
        assert!(!items[0].current && items[2].current);
        assert!(
            layout_items(&entry("a", DeviceStatus::SdkMissing, LayoutStatus::Exact)).is_empty()
        );
    }

    #[test]
    fn selection_prefers_the_kept_usable_device() {
        let a = entry("a", DeviceStatus::Ready, LayoutStatus::Exact);
        let b = entry("b", DeviceStatus::Ready, LayoutStatus::Exact);
        let devices = [a.clone(), b.clone()];
        assert_eq!(default_selection(&devices, Some(&b.id)), Some(b.id.clone()));
        assert_eq!(default_selection(&devices, None), Some(a.id.clone()));
        assert_eq!(
            default_selection(&devices, Some(&DeviceId("gone".into()))),
            Some(a.id.clone())
        );
        assert_eq!(default_selection(&[], None), None);
    }

    #[test]
    fn selection_moves_off_a_device_that_stopped_being_usable() {
        let a = entry("a", DeviceStatus::Disconnected, LayoutStatus::Exact);
        let b = entry("b", DeviceStatus::Ready, LayoutStatus::Exact);
        assert_eq!(
            default_selection(&[a.clone(), b.clone()], Some(&a.id)),
            Some(b.id)
        );
        // Nothing usable: keep the one the user had, so the title bar still names it.
        let c = entry("c", DeviceStatus::SdkMissing, LayoutStatus::Exact);
        assert_eq!(
            default_selection(&[a.clone(), c.clone()], Some(&c.id)),
            Some(c.id.clone())
        );
        assert_eq!(default_selection(&[a.clone(), c], None), Some(a.id));
    }
}
