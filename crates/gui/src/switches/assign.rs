//! The `SwitchSetting` a pick sends: the board's switch, the keys that have another one, and the keys left out of the
//! correction.

use std::collections::{BTreeMap, BTreeSet};

use led_core::{
    KeyId,
    switches::{Gains, KeySwitch, NEUTRAL, SwitchSetting},
};

use super::lists::Entry;

/// Id of "No correction" when it has to be stored as a switch: a board whose own switch is none but whose keys
/// differ (`SwitchSetting` always has an id), and a key that has none while the board has one. Its gains are
/// neutral, so the daemon needs no special case.
pub const NONE_ID: &str = "none/none";
pub const NONE_NAME: &str = "No correction";

fn no_correction() -> SwitchSetting {
    SwitchSetting::new(NONE_ID, NONE_NAME, NEUTRAL)
}

/// The setting after the user picks `pick` for the whole board (`None` is "No correction"). Keys that have their
/// own switch keep it, unless it is the one just picked. A key left out of the correction stays left out, also of the
/// switch picked after "No correction". `None` when there is nothing to store.
pub fn with_base(current: Option<&SwitchSetting>, pick: Option<&Entry>) -> Option<SwitchSetting> {
    let mut setting = match pick {
        Some(e) => SwitchSetting::new(&e.id, &e.name, e.gains.unwrap_or(NEUTRAL)),
        None => no_correction(),
    };
    setting.keys = current.map(|s| s.keys.clone()).unwrap_or_default();
    let base = setting.id.clone();
    setting
        .keys
        .retain(|_, ks| ks.id != base || base == NONE_ID);
    simplify(setting)
}

/// The keys left out of the correction: those with "No correction" of their own.
pub fn left_out(setting: &SwitchSetting) -> BTreeSet<KeyId> {
    let none = setting.keys.iter().filter(|(_, ks)| ks.id == NONE_ID);
    none.map(|(key, _)| *key).collect()
}

/// Leaves out `keys` and no others. A key that had another switch and is not left out keeps it.
pub fn leave_out(setting: &mut SwitchSetting, keys: &BTreeSet<KeyId>) {
    setting.keys.retain(|_, ks| ks.id != NONE_ID);
    for key in keys {
        let none = KeySwitch::new(NONE_ID, NONE_NAME, NEUTRAL);
        setting.keys.insert(*key, none);
    }
}

/// The keys with another switch than the board. One left out of a board without a correction does not differ.
pub fn differing(setting: &SwitchSetting) -> impl Iterator<Item = (KeyId, &KeySwitch)> {
    let other = setting.keys.iter().filter(|(_, ks)| ks.id != setting.id);
    other.map(|(key, ks)| (*key, ks))
}

/// `None` when the base is "No correction" and no key differs: nothing to store.
pub fn simplify(setting: SwitchSetting) -> Option<SwitchSetting> {
    (setting.id != NONE_ID || !setting.keys.is_empty()).then_some(setting)
}

/// The draft of the per-key dialog: the stored setting, or a "No correction" base to put overrides on.
pub fn draft_of(current: Option<&SwitchSetting>) -> SwitchSetting {
    current.cloned().unwrap_or_else(no_correction)
}

/// Gives `keys` the switch `pick` (`None` is "No correction"). A key given the board's own switch loses its entry,
/// so the list only holds keys that differ.
pub fn assign(setting: &mut SwitchSetting, keys: &BTreeSet<KeyId>, pick: Option<&Entry>) {
    let (id, name, gains): (&str, &str, Gains) = match pick {
        Some(e) => (&e.id, &e.name, e.gains.unwrap_or(NEUTRAL)),
        None => (NONE_ID, NONE_NAME, NEUTRAL),
    };
    for key in keys {
        if id == setting.id {
            setting.keys.remove(key);
        } else {
            setting.keys.insert(*key, KeySwitch::new(id, name, gains));
        }
    }
}

/// Gives `keys` the board's switch again.
pub fn clear(setting: &mut SwitchSetting, keys: &BTreeSet<KeyId>) {
    for key in keys {
        setting.keys.remove(key);
    }
}

/// The keys that share one other switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub keys: Vec<KeyId>,
}

/// The keys of `setting` that differ, by switch, sorted by name then id; the keys of a group are in key order.
pub fn groups(setting: &SwitchSetting) -> Vec<Group> {
    let mut by_id: BTreeMap<&str, Group> = BTreeMap::new();
    for (key, ks) in differing(setting) {
        by_id
            .entry(&ks.id)
            .or_insert_with(|| Group {
                id: ks.id.clone(),
                name: ks.name.clone(),
                keys: Vec::new(),
            })
            .keys
            .push(key);
    }
    let mut list: Vec<Group> = by_id.into_values().collect();
    list.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
    list
}

#[cfg(test)]
mod tests {
    use led_core::switches::Status;

    use super::*;

    fn entry(id: &str, name: &str, gains: Option<Gains>) -> Entry {
        Entry {
            id: id.into(),
            name: name.into(),
            maker: "Maker".into(),
            housing: String::new(),
            wootility: None,
            gains,
            status: Status::Unverified,
            yours: false,
        }
    }

    fn keys(list: &[KeyId]) -> BTreeSet<KeyId> {
        list.iter().copied().collect()
    }

    #[test]
    fn a_whole_board_pick_keeps_the_keys_that_differ() {
        let jade = entry("gateron/jade", "Jade", Some([1.0, 0.78, 0.76]));
        let red = entry("cherry/red", "Red", Some([1.0, 0.9, 0.9]));
        let mut s = with_base(None, Some(&jade)).unwrap();
        assert_eq!(
            (s.id.as_str(), s.gains),
            ("gateron/jade", [1.0, 0.78, 0.76])
        );
        assign(&mut s, &keys(&[KeyId::KeyA, KeyId::KeyB]), Some(&red));
        let s = with_base(Some(&s), Some(&red)).unwrap();
        assert_eq!(s.id, "cherry/red");
        // The keys that were Red now match the board.
        assert!(s.keys.is_empty());
    }

    #[test]
    fn no_correction_is_stored_only_while_keys_differ() {
        let jade = entry("gateron/jade", "Jade", Some([1.0, 0.78, 0.76]));
        assert_eq!(with_base(None, None), None);
        assert_eq!(with_base(Some(&draft_of(None)), None), None);

        let mut s = draft_of(None);
        assign(&mut s, &keys(&[KeyId::KeyW]), Some(&jade));
        let kept = with_base(Some(&s), None).unwrap();
        assert_eq!((kept.id.as_str(), kept.gains), (NONE_ID, NEUTRAL));
        assert_eq!(kept.keys.len(), 1);
        kept.validate().unwrap();

        let mut s = kept;
        clear(&mut s, &keys(&[KeyId::KeyW]));
        assert_eq!(simplify(s), None);
    }

    #[test]
    fn keys_left_out_stay_so_through_every_switch() {
        let jade = entry("gateron/jade", "Jade", Some([1.0, 0.78, 0.76]));
        let red = entry("cherry/red", "Red", Some([1.0, 0.9, 0.9]));
        let mut s = with_base(None, Some(&jade)).unwrap();
        assign(&mut s, &keys(&[KeyId::KeyA, KeyId::KeyB]), Some(&red));
        leave_out(&mut s, &keys(&[KeyId::Space, KeyId::KeyB]));
        assert_eq!(left_out(&s), keys(&[KeyId::Space, KeyId::KeyB]));
        assert_eq!(s.keys[&KeyId::KeyA].id, "cherry/red");
        s.validate().unwrap();
        // The same choice again changes nothing; another one lets a key go.
        let mut again = s.clone();
        leave_out(&mut again, &left_out(&s));
        assert_eq!(again, s);
        leave_out(&mut again, &keys(&[KeyId::Space]));
        assert_eq!(left_out(&again), keys(&[KeyId::Space]));

        // Another switch, then none: nothing differs then, and the next switch still leaves it out.
        let other = with_base(Some(&again), Some(&red)).unwrap();
        assert_eq!(left_out(&other), keys(&[KeyId::Space]));
        let none = with_base(Some(&other), None).unwrap();
        assert_eq!((none.id.as_str(), groups(&none).len()), (NONE_ID, 0));
        none.validate().unwrap();
        let back = with_base(Some(&none), Some(&jade)).unwrap();
        assert_eq!(left_out(&back), keys(&[KeyId::Space]));
        assert_eq!(groups(&back).len(), 1);
    }

    #[test]
    fn a_key_given_the_boards_switch_loses_its_entry() {
        let jade = entry("gateron/jade", "Jade", Some([1.0, 0.78, 0.76]));
        let red = entry("cherry/red", "Red", None);
        let mut s = with_base(None, Some(&jade)).unwrap();
        assign(&mut s, &keys(&[KeyId::KeyA, KeyId::KeyB]), Some(&red));
        assert_eq!(
            s.keys[&KeyId::KeyA].gains,
            NEUTRAL,
            "unmeasured: neutral gains"
        );
        assign(&mut s, &keys(&[KeyId::KeyA]), Some(&jade));
        assert_eq!(s.keys.keys().copied().collect::<Vec<_>>(), [KeyId::KeyB]);
        // "No correction" on a key is an entry of its own while the board has a switch.
        assign(&mut s, &keys(&[KeyId::KeyC]), None);
        assert_eq!(s.keys[&KeyId::KeyC].id, NONE_ID);
        s.validate().unwrap();
    }

    #[test]
    fn groups_are_by_switch_sorted_by_name() {
        let jade = entry("gateron/jade", "Jade", Some([1.0, 0.78, 0.76]));
        let red = entry("cherry/red", "red", None);
        let mut s = draft_of(None);
        assign(&mut s, &keys(&[KeyId::KeyB, KeyId::KeyA]), Some(&red));
        assign(&mut s, &keys(&[KeyId::KeyC]), Some(&jade));
        let g = groups(&s);
        assert_eq!(
            g.iter()
                .map(|g| (g.name.as_str(), g.keys.len()))
                .collect::<Vec<_>>(),
            [("Jade", 1), ("red", 2)]
        );
        assert_eq!(g[1].keys, [KeyId::KeyA, KeyId::KeyB]);
    }
}
