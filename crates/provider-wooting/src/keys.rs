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
/// The codes in it of the four profiles, of `Mode` (with `Fn` it switches the profile on a Two HE) and of the key that
/// goes through them.
const PROFILE_CODES: [u8; 6] = [0x03, 0x04, 0x05, 0x06, 0x08, 0x0E];

/// A key is down when its entry has the actuated bit. Only the plain namespace (0) holds HID usages; advanced keys,
/// gamepad bindings are other ones and stay with Raw Input. A held `Fn` is reported as [`Usages::FN`], a held key lock
/// or profile key by its place.
fn keys_down(report: &[u8], before: Usages) -> Option<Usages> {
    // `ReadFile` puts the report id first; this interface numbers none, so it is 0.
    let [0, entries @ ..] = report else {
        return None;
    };
    // All its slots or nothing: what a report cut short lacks would read as released. Nothing after them is read.
    let entries = entries.as_chunks::<4>().0.get(..SLOTS)?;
    // With every slot used there may be more keys moving than the report holds: a missing one is then not up.
    let full = entries[SLOTS - 1] != [0; 4];
    let mut keys = if full { before } else { Usages::default() };
    let listed = entries.iter().filter(|&&e| e != [0; 4]);
    // The first byte is the matrix position: 3 bits row, 5 bits column.
    let at = |e: &[u8; 4]| (e[0] >> 5, e[0] & 0x1F);
    let space = |e: &[u8; 4]| (e[2] >> 2) & 0x0F;
    for e in listed.clone() {
        if space(e) == FN_SPACE && e[1] == FN_CODE {
            keys.fn_held = false;
        }
        keys.release(at(e));
        keys.locks.remove(at(e));
        keys.profiles.remove(at(e));
    }
    for e in listed.filter(|e| e[2] & 0x01 != 0) {
        match space(e) {
            0 => keys.press(at(e), e[1]),
            FN_SPACE if e[1] == FN_CODE => keys.fn_held = true,
            FN_SPACE if e[1] == LOCK_CODE => keys.locks.insert(at(e)),
            FN_SPACE if PROFILE_CODES.contains(&e[1]) => keys.profiles.insert(at(e)),
            _ => {}
        }
    }
    Some(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u8 = 0x1A;
    const SPACE: u8 = 0x2C;
    const ACTUATED: u8 = 0x01;

    /// A report as `ReadFile` gives it: id 0, then `(usage, flags, travel)` entries, zero filled. Each key sits at
    /// the place that has the number of its usage.
    fn report(entries: &[(u8, u8, u8)]) -> [u8; 65] {
        let mut out = [0; 65];
        let slots = out[1..].as_chunks_mut::<4>().0;
        for (slot, &(usage, flags, travel)) in slots.iter_mut().zip(entries) {
            *slot = [usage, usage, flags, travel];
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
    fn a_key_lock_tells_its_place_and_two_held_are_both_told() {
        // As a 60HE V2 reported Fn + left Win: row 5, column 1. A second one, row 2, column 3.
        let entries = |locks: &[(u8, u8)]| {
            let mut out = [0; 65];
            for (slot, &(at, flags)) in locks.iter().enumerate() {
                out[1 + slot * 4..5 + slot * 4].copy_from_slice(&[at, 0x0A, flags | 4 << 2, 200]);
            }
            out
        };
        let held = |keys: Usages| keys.locks.iter().collect::<Vec<_>>();
        let one = after(&entries(&[(0xA1, ACTUATED)]), Usages::default());
        assert_eq!(held(one), [(5, 1)]);
        assert!(
            list(one).is_empty() && one.cells().is_empty(),
            "it is no key"
        );
        // In either order in the report.
        let two = after(&entries(&[(0x43, ACTUATED), (0xA1, ACTUATED)]), one);
        assert_eq!(held(two), [(2, 3), (5, 1)]);
        assert_eq!(
            held(after(&entries(&[(0xA1, 0), (0x43, ACTUATED)]), two)),
            [(2, 3)]
        );
        assert!(held(after(&report(&[]), two)).is_empty());
        // With no room in the report it stays held.
        let full: Vec<(u8, u8, u8)> = (4..20).map(|u| (u, ACTUATED, 200)).collect();
        assert_eq!(held(after(&report(&full), one)), [(5, 1)]);
    }

    #[test]
    fn every_held_profile_key_tells_its_place() {
        // As a 60HE V2 reported Fn + the key of the second profile: row 2, column 10. A second one, the cycle key.
        let entries = |keys: &[(u8, u8, u8)]| {
            let mut out = [0; 65];
            for (slot, &(at, code, flags)) in keys.iter().enumerate() {
                out[1 + slot * 4..5 + slot * 4].copy_from_slice(&[at, code, flags | 4 << 2, 200]);
            }
            out
        };
        let held = |keys: Usages| keys.profiles.iter().collect::<Vec<_>>();
        let one = after(&entries(&[(0x4A, 0x03, ACTUATED)]), Usages::default());
        assert_eq!(held(one), [(2, 10)]);
        assert!(list(one).is_empty() && one.locks.is_empty(), "it is no key");
        let both = entries(&[(0x4A, 0x03, ACTUATED), (0x4B, 0x0E, ACTUATED)]);
        let two = after(&both, one);
        assert_eq!(held(two), [(2, 10), (2, 11)]);
        let next = after(&entries(&[(0x4A, 0x03, 0), (0x4B, 0x0E, ACTUATED)]), two);
        assert_eq!(held(next), [(2, 11)]);
        assert!(held(after(&report(&[]), two)).is_empty());
        // The `Mode` key, which with `Fn` switches the profile on a Two HE, held and then let go.
        let mode = after(&entries(&[(0x0E, 0x08, ACTUATED)]), Usages::default());
        assert_eq!(held(mode), [(0, 14)]);
        assert!(list(mode).is_empty(), "it is no key");
        assert!(held(after(&entries(&[(0x0E, 0x08, 0)]), mode)).is_empty());
    }

    #[test]
    fn a_plain_key_tells_its_place() {
        // Row 5 in the upper 3 bits, column 1 in the lower 5.
        let mut held = report(&[(W, ACTUATED, 200)]);
        held[1] = 0xA1;
        let keys = after(&held, Usages::default());
        assert_eq!(keys.cells().iter().collect::<Vec<_>>(), [(5, 1)]);
        // The same place types something else now, as with another profile: up, then down.
        held[2] = SPACE;
        let other = after(&held, keys);
        let changes: Vec<_> = keys.changes(other).collect();
        assert_eq!(changes, [((5, 1), W, false), ((5, 1), SPACE, true)]);
    }

    #[test]
    fn travel_alone_changes_nothing() {
        let half = after(&report(&[(W, ACTUATED, 100)]), Usages::default());
        let full = after(&report(&[(W, ACTUATED | 0b1100_0000, 255)]), half);
        assert_eq!(half.changes(full).count(), 0);
        let none = Usages::default();
        let changed = |a: Usages, b| a.changes(b).map(|c| (c.1, c.2)).collect::<Vec<_>>();
        assert_eq!(changed(none, half), [(W, true)]);
        assert_eq!(changed(half, none), [(W, false)]);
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
    fn a_short_report_says_nothing_and_no_entry_past_the_slots_is_read() {
        let none = Usages::default();
        assert_eq!(keys_down(&[], none), None);
        let mut numbered = report(&[(W, ACTUATED, 200)]);
        numbered[0] = 1;
        assert_eq!(keys_down(&numbered, none), None, "a report id");
        // Cut short it would read as every key it lacks being released.
        let whole = report(&[(W, ACTUATED, 200)]);
        for len in [1, 5, 64] {
            assert_eq!(keys_down(&whole[..len], none), None, "{len} bytes");
        }
        let mut long = [0; 73];
        long[..65].copy_from_slice(&whole);
        long[65..69].copy_from_slice(&[SPACE, SPACE, ACTUATED, 200]);
        assert_eq!(down(&long), [W]);
    }
}
