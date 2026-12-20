//! What a keyboard's row says about its switch (`docs/SWITCHES.md` §6 "Devices row").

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
    /// False for a keyboard that can't be lit (SDK missing, error): there is nothing to correct.
    pub shown: bool,
    /// On the picker button.
    pub name: String,
    /// `None` for "No correction".
    pub status: Option<Status>,
    pub yours: bool,
    /// The correction itself: `R 1.00 · G 0.78 · B 0.76`; empty when there is none.
    pub gains: String,
    pub note: String,
    pub note_warn: bool,
    /// The link under the note; empty when the keyboard has no layout to pick keys on.
    pub keys_link: String,
    /// "Calibrate…" works: the keyboard is connected. Unplugged, the note says to connect it.
    pub can_calibrate: bool,
    /// "Calibrate…" is the main button of the row: the switch has no measured correction yet.
    pub calibrate_primary: bool,
}

const CONNECT_TO_CALIBRATE: &str = "Connect the keyboard to calibrate";

fn gains_text(g: [f32; 3]) -> String {
    format!("R {:.2} · G {:.2} · B {:.2}", g[0], g[1], g[2])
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
    let mut line = describe(entry, lists);
    if entry.status == DeviceStatus::Disconnected {
        line.can_calibrate = false;
        line.calibrate_primary = false;
        line.note = if line.note.is_empty() {
            CONNECT_TO_CALIBRATE.into()
        } else {
            format!("{} · {CONNECT_TO_CALIBRATE}", line.note)
        };
    }
    line
}

fn describe(entry: &DeviceEntry, lists: &Lists) -> Line {
    let shown = !matches!(
        entry.status,
        DeviceStatus::SdkMissing | DeviceStatus::Error(_)
    );
    let differing = entry.switch.as_ref().map_or(0, |s| s.keys.len());
    let keys_link = match (entry.layout.is_some(), differing) {
        (false, _) => String::new(),
        (true, 0) => "Different switches on some keys…".into(),
        (true, 1) => "1 key has another switch · Change…".into(),
        (true, n) => format!("{n} keys have other switches · Change…"),
    };
    let mut line = Line {
        shown,
        name: NONE_NAME.into(),
        status: None,
        yours: false,
        gains: String::new(),
        note: "Colours are sent as they are".into(),
        note_warn: false,
        keys_link,
        can_calibrate: shown,
        calibrate_primary: false,
    };
    let Some(setting) = entry.switch.as_ref().filter(|s| s.id != NONE_ID) else {
        return line;
    };
    let status = status_of(setting, lists);
    line.name = setting.name.clone();
    line.status = Some(status);
    line.yours = setting.id.starts_with("yours/");
    line.calibrate_primary = status == Status::Unmeasured;
    match status {
        Status::Unmeasured => {
            line.note = "No correction measured for this switch yet".into();
            line.note_warn = true;
        }
        _ => {
            line.note = String::new();
            line.gains = gains_text(setting.gains);
        }
    }
    line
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

    fn device(status: DeviceStatus, switch: Option<SwitchSetting>, layout: bool) -> DeviceEntry {
        DeviceEntry {
            id: DeviceId("d".into()),
            provider: "wooting-rgb".into(),
            name: "Board".into(),
            usb: (0x31E3, 0x1400),
            status,
            layout: layout.then(|| DeviceLayout {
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
            switch,
        }
    }

    fn lists() -> Lists {
        let mut l = Lists::default();
        l.builtin.push(Entry {
            id: "gateron/jade".into(),
            name: "Jade".into(),
            maker: "Gateron".into(),
            housing: String::new(),
            wootility: None,
            gains: None,
            status: Status::Unmeasured,
            yours: false,
        });
        l.builtin.push(Entry {
            id: "wooting/lekker".into(),
            name: "Lekker".into(),
            maker: "Wooting".into(),
            housing: String::new(),
            wootility: None,
            gains: Some([1.0, 0.9, 0.9]),
            status: Status::Verified,
            yours: false,
        });
        l
    }

    #[test]
    fn no_switch_says_colours_are_sent_as_they_are() {
        let l = line(&device(DeviceStatus::Ready, None, true), &lists());
        assert_eq!(l.name, "No correction");
        assert_eq!(l.note, "Colours are sent as they are");
        assert!(l.shown && l.status.is_none() && !l.note_warn);
        assert_eq!(l.keys_link, "Different switches on some keys…");
    }

    #[test]
    fn an_unmeasured_switch_warns() {
        let s = SwitchSetting::new("gateron/jade", "Jade", NEUTRAL);
        let l = line(&device(DeviceStatus::Ready, Some(s), true), &lists());
        assert_eq!(
            (l.name.as_str(), l.status),
            ("Jade", Some(Status::Unmeasured))
        );
        assert!(l.note_warn);
        assert_eq!(l.note, "No correction measured for this switch yet");
        assert!(l.gains.is_empty());
        assert!(
            l.can_calibrate && l.calibrate_primary,
            "Calibrate is the main button"
        );
        let measured = SwitchSetting::new("wooting/lekker", "Lekker", [1.0, 0.9, 0.85]);
        let l = line(&device(DeviceStatus::Ready, Some(measured), true), &lists());
        assert!(l.can_calibrate && !l.calibrate_primary);
    }

    #[test]
    fn a_measured_switch_shows_its_status_and_gains() {
        let s = SwitchSetting::new("wooting/lekker", "Lekker", [1.0, 0.9, 0.85]);
        let l = line(&device(DeviceStatus::Ready, Some(s), true), &lists());
        assert_eq!(l.status, Some(Status::Verified));
        assert_eq!(
            l.gains, "R 1.00 · G 0.90 · B 0.85",
            "the stored snapshot, not the list's"
        );
        assert!(l.note.is_empty() && !l.note_warn && !l.yours);
    }

    #[test]
    fn a_switch_missing_from_the_list_is_judged_by_its_gains() {
        let gone = SwitchSetting::new("yours/old", "Old", [1.0, 0.8, 0.8]);
        let l = line(&device(DeviceStatus::Ready, Some(gone), true), &lists());
        assert_eq!(l.status, Some(Status::Unverified));
        assert!(l.yours);
        let flat = SwitchSetting::new("x/y", "Flat", NEUTRAL);
        let l = line(&device(DeviceStatus::Ready, Some(flat), true), &lists());
        assert_eq!(l.status, Some(Status::Unmeasured));
    }

    #[test]
    fn a_none_base_with_keys_reads_as_no_correction_and_counts_the_keys() {
        let mut s = SwitchSetting::new(NONE_ID, NONE_NAME, NEUTRAL);
        s.keys.insert(
            KeyId::KeyW,
            KeySwitch::new("wooting/lekker", "Lekker", [1.0, 0.9, 0.9]),
        );
        let l = line(
            &device(DeviceStatus::Ready, Some(s.clone()), true),
            &lists(),
        );
        assert_eq!((l.name.as_str(), l.status), ("No correction", None));
        assert_eq!(l.keys_link, "1 key has another switch · Change…");
        s.keys.insert(
            KeyId::KeyA,
            KeySwitch::new("wooting/lekker", "Lekker", [1.0, 0.9, 0.9]),
        );
        let l = line(&device(DeviceStatus::Ready, Some(s), true), &lists());
        assert_eq!(l.keys_link, "2 keys have other switches · Change…");
    }

    #[test]
    fn the_line_is_hidden_when_the_board_cannot_be_lit_and_keys_need_a_layout() {
        assert!(!line(&device(DeviceStatus::SdkMissing, None, false), &lists()).shown);
        assert!(
            !line(
                &device(DeviceStatus::Error("x".into()), None, false),
                &lists()
            )
            .shown
        );
        let off = line(&device(DeviceStatus::Disconnected, None, true), &lists());
        assert!(off.shown, "a board that is unplugged keeps its setting");
        assert!(!off.can_calibrate);
        assert_eq!(
            off.note,
            "Colours are sent as they are · Connect the keyboard to calibrate"
        );
        assert!(
            line(&device(DeviceStatus::Ready, None, false), &lists())
                .keys_link
                .is_empty()
        );
    }
}
