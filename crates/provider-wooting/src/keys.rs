//! The keys down, as a Wooting reports them on its own HID interface (usage page `FF53`): by itself, while keys move,
//! the set of those moving, 4 bytes each (matrix position, key code, flags, travel). Format learnt from the Wooting
//! Analog SDK; no code of it is used. Older firmware (page `FF54`) has no "actuated" flag and is left to Raw Input.

use led_core::{KeyInterface, Usages};

pub const KEY_INTERFACE: KeyInterface = KeyInterface {
    usage_page: 0xFF53,
    keys_down,
};

/// A key is down when its entry has the actuated bit. Only the plain namespace (0) holds HID usages; advanced keys,
/// gamepad bindings and `Fn` are other ones and stay with Raw Input.
fn keys_down(report: &[u8]) -> Option<Usages> {
    // `ReadFile` puts the report id first; this interface numbers none, so it is 0.
    let [0, entries @ ..] = report else {
        return None;
    };
    let mut keys = Usages::default();
    for entry in entries.chunks_exact(4) {
        let (usage, flags) = (entry[1], entry[2]);
        let actuated = flags & 0x01 != 0;
        let namespace = (flags >> 2) & 0x0F;
        if actuated && namespace == 0 {
            keys.insert(usage);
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

    /// A report as `ReadFile` gives it: id 0, then `(usage, flags, travel)` entries, zero filled.
    fn report(entries: &[(u8, u8, u8)]) -> [u8; 65] {
        let mut out = [0; 65];
        for (slot, &(usage, flags, travel)) in out[1..].chunks_exact_mut(4).zip(entries) {
            slot.copy_from_slice(&[0x42, usage, flags, travel]);
        }
        out
    }

    fn down(report: &[u8]) -> Vec<u8> {
        let keys = keys_down(report).unwrap();
        (0..=u8::MAX).filter(|&u| keys.contains(u)).collect()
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
        // Namespaces 4 (Fn and the like) and 6 (advanced keys).
        assert!(down(&report(&[(9, ACTUATED | 4 << 2, 200)])).is_empty());
        assert!(down(&report(&[(W, ACTUATED | 6 << 2, 200)])).is_empty());
    }

    #[test]
    fn travel_alone_changes_nothing() {
        let half = keys_down(&report(&[(W, ACTUATED, 100)])).unwrap();
        let full = keys_down(&report(&[(W, ACTUATED | 0b1100_0000, 255)])).unwrap();
        assert_eq!(half.changes(full).count(), 0);
        let none = Usages::default();
        assert_eq!(none.changes(half).collect::<Vec<_>>(), [(W, true)]);
        assert_eq!(half.changes(none).collect::<Vec<_>>(), [(W, false)]);
    }

    #[test]
    fn garbage_and_short_reports() {
        assert_eq!(keys_down(&[]), None);
        assert_eq!(keys_down(&[1, 0, W, ACTUATED, 200]), None, "a report id");
        assert!(down(&[0]).is_empty());
        // An entry cut off is not read.
        assert!(down(&[0, 0, W, ACTUATED]).is_empty());
        assert_eq!(down(&[0, 0, W, ACTUATED, 9, 0, SPACE]), [W]);
    }
}
