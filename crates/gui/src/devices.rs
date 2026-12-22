//! What the keyboard setup and the menu in the bar say about a `DeviceEntry`: its state with the one thing to do, its
//! layout, the layout list. Plain data, so the rules are tested without a window.

use led_core::{
    DeviceId, LayoutStatus, LayoutVariant,
    device::{DeviceEntry, DeviceStatus, SdkOffer},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ok,
    Warn,
    Neutral,
    Err,
}

/// How a keyboard is, in one sentence, and the one thing to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub text: String,
    /// It cannot be lit as it is.
    pub trouble: bool,
    pub action: Option<BannerAction>,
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
    /// Opens the consent dialog of the driver the keyboard needs.
    InstallSdk,
}

impl BannerAction {
    pub fn label(self) -> &'static str {
        match self {
            BannerAction::CheckLayout => "Check it",
            BannerAction::Retry => "Try again",
            BannerAction::InstallSdk => "Install driver",
        }
    }
}

/// The layout in use and how sure that is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutLine {
    pub name: String,
    pub line: &'static str,
    /// Keys may light in the wrong place: the layout check is the thing to do.
    pub doubt: bool,
}

/// One entry of the layout list: `id` is empty for "Automatic".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutItem {
    pub id: String,
    pub name: String,
    pub note: String,
    pub current: bool,
}

/// The download that fixes a missing driver, when the catalog has one for this computer.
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

/// The state in a word or two, for a row of a menu.
pub fn status_text(status: &DeviceStatus) -> &'static str {
    match status {
        DeviceStatus::Ready => "Connected",
        DeviceStatus::SdkMissing => "Needs a driver",
        DeviceStatus::LayoutGuessed => "Layout not checked yet",
        DeviceStatus::UnknownModel => "Model not known",
        DeviceStatus::Disconnected => "Unplugged",
        DeviceStatus::Error(_) => "Not working",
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

/// The line under the name of the keyboard in its setup. Doubt about the layout is told where the layout is.
pub fn state(entry: &DeviceEntry) -> State {
    let trouble = |text: &str, action| State {
        text: text.to_owned(),
        trouble: true,
        action,
    };
    match &entry.status {
        DeviceStatus::Ready | DeviceStatus::LayoutGuessed => State {
            text: "Connected".into(),
            trouble: false,
            action: None,
        },
        DeviceStatus::SdkMissing if entry.sdk_offer.is_some() => trouble(
            "This keyboard needs a driver before led-setter can light it.",
            Some(BannerAction::InstallSdk),
        ),
        DeviceStatus::SdkMissing => trouble(
            "There is no driver for this keyboard on this computer yet.",
            None,
        ),
        DeviceStatus::UnknownModel => State {
            text: "Connected. The driver does not know this model, so its keys are a plain grid."
                .into(),
            trouble: false,
            action: None,
        },
        DeviceStatus::Disconnected => trouble(
            "Unplugged. Its light comes back when you plug it in.",
            Some(BannerAction::Retry),
        ),
        DeviceStatus::Error(why) => trouble(
            &format!("The keyboard stopped answering. {why}"),
            Some(BannerAction::Retry),
        ),
    }
}

/// What a layout is called next to the others of its keyboard: "ANSI", not "Wooting 60HE ANSI".
fn choice_name(entry: &DeviceEntry, id: &str) -> Option<String> {
    let layout = entry.layout.as_ref()?;
    let choice = layout.choices.iter().find(|c| c.id == id)?;
    // The one grid of an unknown model is no variant of anything.
    Some(if layout.status == LayoutStatus::Unknown {
        choice.name.clone()
    } else {
        choice.variant.label().into()
    })
}

/// The name of layout `id` of this keyboard, or `other` when it is not in its list.
pub fn layout_name(entry: &DeviceEntry, id: &str, other: &str) -> String {
    choice_name(entry, id).unwrap_or_else(|| other.to_owned())
}

pub fn layout_line(entry: &DeviceEntry) -> LayoutLine {
    let Some(layout) = &entry.layout else {
        return LayoutLine {
            name: "Not known yet".into(),
            line: match entry.status {
                DeviceStatus::SdkMissing => "Needs the driver first",
                _ => "Needs the keyboard first",
            },
            doubt: false,
        };
    };
    let (line, doubt) = match layout.status {
        LayoutStatus::Exact if layout.verified => ("Reported by the keyboard", false),
        LayoutStatus::Exact => ("Reported, not checked yet", true),
        LayoutStatus::Guessed => ("A guess, not checked yet", true),
        LayoutStatus::Unknown => ("Not reported by the keyboard", true),
        LayoutStatus::UserOverride => ("Chosen by you", false),
    };
    LayoutLine {
        name: layout_name(entry, &layout.id, &layout.id),
        line,
        doubt,
    }
}

/// The banner over the stage for the device Lighting draws; `None` when the keyboard is fine. It stays as long as
/// the problem does.
pub fn banner(entry: &DeviceEntry) -> Option<Banner> {
    let (message, action) = match &entry.status {
        DeviceStatus::Ready => return None,
        DeviceStatus::SdkMissing => (
            "needs a driver before led-setter can light it.".to_owned(),
            install_offer(entry).map(|_| BannerAction::InstallSdk),
        ),
        DeviceStatus::LayoutGuessed => (
            "layout is a guess. Check it, so keys light in the right place.".to_owned(),
            Some(BannerAction::CheckLayout),
        ),
        DeviceStatus::UnknownModel => ("is a model the driver does not know.".to_owned(), None),
        DeviceStatus::Disconnected => (
            "is unplugged. Its light comes back when you plug it in.".to_owned(),
            Some(BannerAction::Retry),
        ),
        DeviceStatus::Error(why) => (
            format!("stopped answering. {why}"),
            Some(BannerAction::Retry),
        ),
    };
    Some(Banner {
        name: entry.name.clone(),
        message,
        kind: status_kind(&entry.status),
        action,
    })
}

/// How to tell a layout by its keys.
fn variant_note(variant: LayoutVariant) -> &'static str {
    match variant {
        LayoutVariant::Ansi => "Wide Enter, long left Shift",
        LayoutVariant::Iso => "Tall Enter, key next to left Shift",
        LayoutVariant::Jis => "Short space bar, keys on both sides",
        LayoutVariant::AnsiSplit => "Wide Enter, space bar in parts",
        LayoutVariant::IsoSplit => "Tall Enter, space bar in parts",
    }
}

/// The layout list of a device: "Automatic" first, then every choice. Empty when there is nothing to choose.
pub fn layout_items(entry: &DeviceEntry) -> Vec<LayoutItem> {
    let Some(layout) = entry.layout.as_ref().filter(|l| !l.choices.is_empty()) else {
        return Vec::new();
    };
    let overridden = layout.status == LayoutStatus::UserOverride;
    let mut items = vec![LayoutItem {
        id: String::new(),
        name: "Automatic".into(),
        note: "What the keyboard reports".into(),
        current: !overridden,
    }];
    items.extend(layout.choices.iter().map(|c| LayoutItem {
        id: c.id.clone(),
        name: layout_name(entry, &c.id, &c.name),
        note: if layout.status == LayoutStatus::Unknown {
            String::new()
        } else {
            variant_note(c.variant).into()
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
    fn every_status_has_its_words() {
        let cases = [
            (DeviceStatus::Ready, "Connected", Kind::Ok),
            (DeviceStatus::SdkMissing, "Needs a driver", Kind::Warn),
            (
                DeviceStatus::LayoutGuessed,
                "Layout not checked yet",
                Kind::Warn,
            ),
            (DeviceStatus::UnknownModel, "Model not known", Kind::Neutral),
            (DeviceStatus::Disconnected, "Unplugged", Kind::Neutral),
            (DeviceStatus::Error("x".into()), "Not working", Kind::Err),
        ];
        for (status, text, kind) in cases {
            assert_eq!((status_text(&status), status_kind(&status)), (text, kind));
        }
    }

    #[test]
    fn the_layout_says_how_sure_it_is() {
        let line = |status, layout| {
            let l = layout_line(&entry("a", status, layout));
            (l.name, l.line, l.doubt)
        };
        assert_eq!(
            line(DeviceStatus::Ready, LayoutStatus::Exact),
            ("ISO".into(), "Reported by the keyboard", false)
        );
        assert_eq!(
            line(DeviceStatus::LayoutGuessed, LayoutStatus::Guessed),
            ("ISO".into(), "A guess, not checked yet", true)
        );
        assert_eq!(
            line(DeviceStatus::Ready, LayoutStatus::UserOverride),
            ("ISO".into(), "Chosen by you", false)
        );
        assert!(line(DeviceStatus::UnknownModel, LayoutStatus::Unknown).2);
        // An unverified layout on a board that reports it.
        let mut e = entry("a", DeviceStatus::Ready, LayoutStatus::Exact);
        e.layout.as_mut().unwrap().verified = false;
        let l = layout_line(&e);
        assert_eq!((l.line, l.doubt), ("Reported, not checked yet", true));
        // Without a driver nothing is known.
        assert_eq!(
            line(DeviceStatus::SdkMissing, LayoutStatus::Exact),
            ("Not known yet".into(), "Needs the driver first", false)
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
    fn a_missing_driver_with_a_download_offers_the_install() {
        let mut e = entry("a", DeviceStatus::SdkMissing, LayoutStatus::Exact);
        // No build for this computer: the line explains and offers nothing.
        assert!(state(&e).trouble && state(&e).action.is_none());
        assert_eq!(banner(&e).unwrap().action, None);
        e.sdk_offer = Some(Box::new(offer()));
        assert_eq!(state(&e).action, Some(BannerAction::InstallSdk));
        assert_eq!(
            state(&e).text,
            "This keyboard needs a driver before led-setter can light it."
        );
        assert_eq!(banner(&e).unwrap().action, Some(BannerAction::InstallSdk));
        assert_eq!(BannerAction::InstallSdk.label(), "Install driver");
        // A ready keyboard never offers it, even with a stale offer.
        e.status = DeviceStatus::Ready;
        assert_eq!(state(&e).action, None);
        assert!(install_offer(&e).is_none());
    }

    #[test]
    fn the_state_names_the_trouble_and_at_most_one_action() {
        let s = |status: DeviceStatus| state(&entry("a", status, LayoutStatus::Exact));
        assert_eq!(
            s(DeviceStatus::Ready),
            State {
                text: "Connected".into(),
                trouble: false,
                action: None
            }
        );
        assert!(!s(DeviceStatus::LayoutGuessed).trouble);
        assert!(!s(DeviceStatus::UnknownModel).trouble);
        assert_eq!(
            s(DeviceStatus::Disconnected).action,
            Some(BannerAction::Retry)
        );
        let failed = s(DeviceStatus::Error("Windows blocked access.".into()));
        assert!(failed.trouble && failed.text.ends_with("Windows blocked access."));
        assert_eq!(failed.action, Some(BannerAction::Retry));
    }

    #[test]
    fn the_banner_names_the_problem_and_offers_at_most_one_action() {
        let b = |status: DeviceStatus| banner(&entry("a", status, LayoutStatus::Exact));
        assert_eq!(b(DeviceStatus::Ready), None);
        let sdk = b(DeviceStatus::SdkMissing).unwrap();
        assert_eq!((sdk.kind, sdk.name.as_str()), (Kind::Warn, "Wooting a"));
        let guessed = b(DeviceStatus::LayoutGuessed).unwrap();
        assert_eq!(guessed.action, Some(BannerAction::CheckLayout));
        assert_eq!(b(DeviceStatus::UnknownModel).unwrap().action, None);
        let gone = b(DeviceStatus::Disconnected).unwrap();
        assert_eq!(gone.action, Some(BannerAction::Retry));
        let failed = b(DeviceStatus::Error("Windows blocked access.".into())).unwrap();
        assert_eq!(failed.kind, Kind::Err);
        assert!(failed.message.ends_with("Windows blocked access."));
        assert_eq!(failed.action, Some(BannerAction::Retry));
    }

    #[test]
    fn only_a_working_keyboard_with_a_layout_is_usable() {
        let usable = |status| is_usable(&entry("a", status, LayoutStatus::Exact));
        assert!(usable(DeviceStatus::Ready) && usable(DeviceStatus::LayoutGuessed));
        assert!(usable(DeviceStatus::UnknownModel));
        assert!(!usable(DeviceStatus::Disconnected) && !usable(DeviceStatus::SdkMissing));
        assert!(!usable(DeviceStatus::Error("hid read failed".into())));
    }

    #[test]
    fn layout_list_starts_with_automatic_and_tells_the_layouts_apart() {
        let e = entry("a", DeviceStatus::Ready, LayoutStatus::Exact);
        let items = layout_items(&e);
        assert_eq!(
            items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(),
            ["Automatic", "ANSI", "ISO"]
        );
        assert!(items[0].current && !items[1].current && !items[2].current);
        assert_eq!(items[2].note, "Tall Enter, key next to left Shift");

        let e = entry("a", DeviceStatus::Ready, LayoutStatus::UserOverride);
        let items = layout_items(&e);
        assert!(!items[0].current && items[2].current);
        // An unplugged keyboard keeps its list; one without a layout has none.
        let off = entry("a", DeviceStatus::Disconnected, LayoutStatus::Exact);
        assert_eq!(layout_items(&off).len(), 3);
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
