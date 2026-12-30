//! The keys down, as a Wooting reports them on its own HID interface (usage page `FF53`): by itself, while keys move,
//! the set of those moving, 4 bytes each (matrix position, key code, flags, travel). Format learnt from the Wooting
//! Analog SDK; no code of it is used. Older firmware (page `FF54`) has no "actuated" flag and is left to Raw Input.

use led_core::{KeyInterface, Usages};

pub const KEY_INTERFACE: KeyInterface = KeyInterface {
    usage_page: 0xFF53,
    keys_down,
};

/// The entries of a report.
const SLOTS: usize = 16;

/// The namespace of `Fn` and the like, and the code in it of `Fn 1`, the one whose layer is shown.
const FN_SPACE: u8 = 4;
const FN_CODE: u8 = 0x09;
/// The code in it of `Key Lock`: it turns the key at its own place on the main layer off, and on again.
const LOCK_CODE: u8 = 0x0A;
/// The codes in it of the four profiles, and of the key that goes through them.
const PROFILE_CODES: [u8; 5] = [0x03, 0x04, 0x05, 0x06, 0x0E];

/// A key is down when its entry has the actuated bit. Only the plain namespace (0) holds HID usages; advanced keys,
/// gamepad bindings are other ones and stay with Raw Input. A held `Fn` is reported as [`Usages::FN`], a held key lock
/// or profile key by its place.
fn keys_down(report: &[u8], before: Usages) -> Option<Usages> {
    // `ReadFile` puts the report id first; this interface numbers none, so it is 0.
    let [0, entries @ ..] = report else {
        return None;
    };
    let entries = entries.as_chunks::<4>().0;
    let plain = entries.iter().filter(|e| (e[2] >> 2) & 0x0F == 0);
    // With every slot used there may be more keys moving than the report holds: a missing one is then not up.
    let full = entries.get(SLOTS - 1).is_some_and(|e| *e != [0; 4]);
    let mut keys = if full { before } else { Usages::default() };
    plain.clone().for_each(|e| keys.remove(e[1]));
    plain
        .filter(|e| e[2] & 0x01 != 0)
        .for_each(|e| keys.insert(e[1]));
    let mut fns = entries
        .iter()
        .filter(|e| (e[2] >> 2) & 0x0F == FN_SPACE && e[1] == FN_CODE)
        .peekable();
    if fns.peek().is_some() {
        keys.remove(Usages::FN);
        if fns.any(|e| e[2] & 0x01 != 0) {
            keys.insert(Usages::FN);
        }
    }
    let cell = |codes: &[u8], before| {
        let is = |e: &&[u8; 4]| (e[2] >> 2) & 0x0F == FN_SPACE && codes.contains(&e[1]);
        match entries.iter().find(is) {
            // The first byte is the matrix position: 3 bits row, 5 bits column.
            Some(e) => (e[2] & 0x01 != 0).then_some((e[0] >> 5, e[0] & 0x1F)),
            None => before,
        }
    };
    keys.lock = cell(&[LOCK_CODE], keys.lock);
    keys.profile = cell(&PROFILE_CODES, keys.profile);
    Some(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u8 = 0x1A;
    const SPACE: u8 = 0x2C;
    const ACTUATED: u8 = 0x01;

    /// A report as `ReadFile` gives it: id 0, then `(usage, flags, travel)` entries, zero filled.
    fn report(entries: &[(u8, u8, u8)]) -> [u8; 65] {
        let mut out = [0; 65];
        let slots = out[1..].as_chunks_mut::<4>().0;
        for (slot, &(usage, flags, travel)) in slots.iter_mut().zip(entries) {
            *slot = [0x42, usage, flags, travel];
        }
        out
    }

    fn after(report: &[u8], before: Usages) -> Usages {
        keys_down(report, before).unwrap()
    }

    fn list(keys: Usages) -> Vec<u8> {
        (0..=u8::MAX).filter(|&u| keys.contains(u)).collect()
    }

    fn down(report: &[u8]) -> Vec<u8> {
        list(after(report, Usages::default()))
    }

    #[test]
    fn actuated_keys_are_down_and_a_missing_one_is_up() {
        assert_eq!(down(&report(&[(W, ACTUATED, 200)])), [W]);
        let both = report(&[(SPACE, ACTUATED, 90), (W, ACTUATED, 200)]);
        assert_eq!(down(&both), [W, SPACE]);
        assert!(down(&report(&[])).is_empty());
    }

    #[test]
    fn a_moving_key_that_is_not_actuated_or_not_a_plain_key_is_not_down() {
        // Travel without the bit, the two travel bits set.
        assert!(down(&report(&[(W, 0b1100_0000, 40)])).is_empty());
        // Namespaces 4 (here a profile switch) and 6 (advanced keys).
        assert!(down(&report(&[(2, ACTUATED | 4 << 2, 200)])).is_empty());
        assert!(down(&report(&[(W, ACTUATED | 6 << 2, 200)])).is_empty());
    }

    #[test]
    fn a_held_fn_is_told_apart_from_the_plain_keys() {
        let held = report(&[(9, ACTUATED | 4 << 2, 200), (W, ACTUATED, 200)]);
        assert_eq!(down(&held), [W, Usages::FN]);
        assert!(down(&report(&[(9, 4 << 2, 40)])).is_empty(), "not actuated");
        // The key lock and the `Fn` lock hold no layer; `Fn 2` and `Fn 3` hold one that is not shown.
        for code in 10..=13 {
            let other = report(&[(code, ACTUATED | 4 << 2, 200)]);
            assert!(down(&other).is_empty(), "{code}");
        }
        let before = after(&held, Usages::default());
        assert!(list(after(&report(&[]), before)).is_empty(), "let go");
    }

    #[test]
    fn a_key_lock_tells_its_place() {
        // As a 60HE V2 reported Fn + left Win: row 5, column 1.
        let entry = |flags: u8| {
            let mut out = [0; 65];
            out[1..5].copy_from_slice(&[0xA1, 0x0A, flags | 4 << 2, 200]);
            out
        };
        let held = after(&entry(ACTUATED), Usages::default());
        assert_eq!(held.lock, Some((5, 1)));
        assert!(list(held).is_empty(), "it is no key");
        assert_eq!(after(&entry(0), held).lock, None, "on its way up");
        assert_eq!(after(&report(&[]), held).lock, None);
        // With no room in the report it stays held.
        let full: Vec<(u8, u8, u8)> = (4..20).map(|u| (u, ACTUATED, 200)).collect();
        assert_eq!(after(&report(&full), held).lock, Some((5, 1)));
    }

    #[test]
    fn a_profile_key_tells_its_place() {
        // As a 60HE V2 reported Fn + the key of the second profile: row 2, column 10.
        let entry = |flags: u8| {
            let mut out = [0; 65];
            out[1..5].copy_from_slice(&[0x4A, 0x03, flags | 4 << 2, 200]);
            out
        };
        let held = after(&entry(ACTUATED), Usages::default());
        assert_eq!((held.profile, held.lock), (Some((2, 10)), None));
        assert_eq!(after(&entry(0), held).profile, None);
    }

    #[test]
    fn travel_alone_changes_nothing() {
        let half = after(&report(&[(W, ACTUATED, 100)]), Usages::default());
        let full = after(&report(&[(W, ACTUATED | 0b1100_0000, 255)]), half);
        assert_eq!(half.changes(full).count(), 0);
        let none = Usages::default();
        assert_eq!(none.changes(half).collect::<Vec<_>>(), [(W, true)]);
        assert_eq!(half.changes(none).collect::<Vec<_>>(), [(W, false)]);
    }

    #[test]
    fn a_full_report_keeps_the_keys_it_has_no_room_for() {
        let held = after(&report(&[(SPACE, ACTUATED, 200)]), Usages::default());
        // Sixteen other keys move, the space bar is not among them.
        let mut entries: Vec<(u8, u8, u8)> = (4..20).map(|u| (u, ACTUATED, 200)).collect();
        assert_eq!(entries.len(), SLOTS);
        let full = after(&report(&entries), held);
        assert!(full.contains(SPACE) && full.contains(4) && full.contains(19));
        // A key it does list as up is up.
        entries[0] = (4, 0, 10);
        let next = after(&report(&entries), full);
        assert!(!next.contains(4) && next.contains(SPACE));
        // The first report with room again says who is down: the one held over is released.
        assert_eq!(list(after(&report(&entries[..15]), next)), list_of(5..19));
    }

    fn list_of(usages: std::ops::Range<u8>) -> Vec<u8> {
        usages.collect()
    }

    #[test]
    fn garbage_and_short_reports() {
        let none = Usages::default();
        assert_eq!(keys_down(&[], none), None);
        assert_eq!(
            keys_down(&[1, 0, W, ACTUATED, 200], none),
            None,
            "a report id"
        );
        assert!(down(&[0]).is_empty());
        // An entry cut off is not read.
        assert!(down(&[0, 0, W, ACTUATED]).is_empty());
        assert_eq!(down(&[0, 0, W, ACTUATED, 9, 0, SPACE]), [W]);
    }
}
