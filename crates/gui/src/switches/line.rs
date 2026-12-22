//! What the setup of a keyboard says about its switches (`docs/SWITCHES.md` §6).

use led_core::{
    device::{DeviceEntry, DeviceStatus},
    switches::{NEUTRAL, Status, SwitchSetting},
};

use super::{
    assign::{NONE_ID, NONE_NAME},
    lists::Lists,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub name: String,
    /// `None` for "No correction".
    pub status: Option<Status>,
    /// How far the correction can be trusted, and how many keys have another switch.
    pub text: String,
    /// False for a keyboard that can't be lit (no driver, an error): there is nothing to correct.
    pub can_choose: bool,
    pub can_calibrate: bool,
    /// Why the calibration is off; empty when it is on.
    pub why_not: &'static str,
}

/// The status of the switch a board has: the list's word for its id, else what the stored gains say.
pub fn status_of(setting: &SwitchSetting, lists: &Lists) -> Status {
    match lists.find(&setting.id) {
        Some(e) => e.status,
        None if setting.gains == NEUTRAL => Status::Unmeasured,
        None => Status::Unverified,
    }
}

pub fn line(entry: &DeviceEntry, lists: &Lists) -> Line {
    let why_not = match entry.status {
        DeviceStatus::SdkMissing => "Install the driver first",
        DeviceStatus::Error(_) | DeviceStatus::Disconnected => "Connect the keyboard first",
        _ => "",
    };
    if entry.switch.is_none() && matches!(entry.status, DeviceStatus::SdkMissing) {
        return Line {
            name: "Not known yet".into(),
            status: None,
            text: "Needs the driver first".into(),
            can_choose: false,
            can_calibrate: false,
            why_not,
        };
    }
    let setting = entry.switch.as_ref().filter(|s| s.id != NONE_ID);
    let status = setting.map(|s| status_of(s, lists));
    let trust = match status {
        None => "Colours are sent as they are",
        Some(Status::Unmeasured) => "Not measured yet",
        Some(Status::Unverified) => "Measured by one person",
        Some(Status::Verified) => "Measured",
    };
    let differing = entry.switch.as_ref().map_or(0, |s| s.keys.len());
    Line {
        name: setting.map_or(NONE_NAME, |s| s.name.as_str()).into(),
        status,
        text: match differing {
            0 => trust.into(),
            1 => format!("{trust}, 1 key differs"),
            n => format!("{trust}, {n} keys differ"),
        },
        can_choose: !matches!(
            entry.status,
            DeviceStatus::SdkMissing | DeviceStatus::Error(_)
        ),
        can_calibrate: why_not.is_empty(),
        why_not,
    }
}

#[cfg(test)]
mod tests {
    use led_core::{
        DeviceId, KeyId, LayoutStatus,
        device::DeviceLayout,
        provider::{Capabilities, Lighting},
        switches::KeySwitch,
    };

    use super::*;
    use crate::switches::lists::Entry;

    fn device(status: DeviceStatus, switch: Option<SwitchSetting>) -> DeviceEntry {
        DeviceEntry {
            id: DeviceId("d".into()),
            provider: "wooting-rgb".into(),
            name: "Board".into(),
            usb: (0x31E3, 0x1400),
            status,
            layout: Some(DeviceLayout {
                id: "l".into(),
                status: LayoutStatus::Exact,
                verified: true,
                choices: Vec::new(),
            }),
            caps: Some(Capabilities {
                lighting: Lighting::PerKey,
                max_fps: 60,
            }),
            sdk_offer: None,
            switch: switch.map(std::sync::Arc::new),
        }
    }

    fn lists() -> Lists {
        let mut l = Lists::default();
        let entry = |id: &str, name: &str, gains, status| Entry {
            id: id.into(),
            name: name.into(),
            maker: "Maker".into(),
            housing: String::new(),
            wootility: None,
            gains,
            status,
            yours: false,
        };
        l.builtin
            .push(entry("gateron/jade", "Jade", None, Status::Unmeasured));
        l.builtin.push(entry(
            "wooting/lekker",
            "Lekker",
            Some([1.0, 0.9, 0.9]),
            Status::Verified,
        ));
        l
    }

    fn of(switch: Option<SwitchSetting>) -> Line {
        line(&device(DeviceStatus::Ready, switch), &lists())
    }

    #[test]
    fn no_switch_says_colours_are_sent_as_they_are() {
        let l = of(None);
        assert_eq!(l.name, "No correction");
        assert_eq!(l.text, "Colours are sent as they are");
        assert!(l.status.is_none() && l.can_choose && l.can_calibrate);
    }

    #[test]
    fn a_switch_says_how_far_it_was_measured() {
        let l = of(Some(SwitchSetting::new("gateron/jade", "Jade", NEUTRAL)));
        assert_eq!(
            (l.name.as_str(), l.text.as_str()),
            ("Jade", "Not measured yet")
        );
        let l = of(Some(SwitchSetting::new(
            "wooting/lekker",
            "Lekker",
            [1.0, 0.9, 0.85],
        )));
        assert_eq!(
            (l.status, l.text.as_str()),
            (Some(Status::Verified), "Measured")
        );
    }

    #[test]
    fn a_switch_missing_from_the_list_is_judged_by_its_gains() {
        let l = of(Some(SwitchSetting::new(
            "yours/old",
            "Old",
            [1.0, 0.8, 0.8],
        )));
        assert_eq!(l.status, Some(Status::Unverified));
        assert_eq!(l.text, "Measured by one person");
        let l = of(Some(SwitchSetting::new("x/y", "Flat", NEUTRAL)));
        assert_eq!(l.status, Some(Status::Unmeasured));
    }

    #[test]
    fn a_none_base_with_keys_reads_as_no_correction_and_counts_the_keys() {
        let mut s = SwitchSetting::new(NONE_ID, NONE_NAME, NEUTRAL);
        let lekker = || KeySwitch::new("wooting/lekker", "Lekker", [1.0, 0.9, 0.9]);
        s.keys.insert(KeyId::KeyW, lekker());
        let l = of(Some(s.clone()));
        assert_eq!((l.name.as_str(), l.status), ("No correction", None));
        assert_eq!(l.text, "Colours are sent as they are, 1 key differs");
        s.keys.insert(KeyId::KeyA, lekker());
        assert!(of(Some(s)).text.ends_with(", 2 keys differ"));
    }

    #[test]
    fn only_a_keyboard_that_can_be_lit_is_corrected() {
        let l = line(&device(DeviceStatus::SdkMissing, None), &lists());
        assert!(!l.can_choose && !l.can_calibrate);
        assert_eq!(l.why_not, "Install the driver first");
        let l = line(&device(DeviceStatus::Error("x".into()), None), &lists());
        assert!(!l.can_choose && !l.can_calibrate);
        let l = line(&device(DeviceStatus::Disconnected, None), &lists());
        assert!(l.can_choose, "a board that is unplugged keeps its setting");
        assert!(!l.can_calibrate);
        assert_eq!(l.why_not, "Connect the keyboard first");
    }
}
