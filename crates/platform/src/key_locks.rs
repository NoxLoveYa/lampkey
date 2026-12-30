//! Which keys each keyboard's own key lock has turned off, as far as it was heard: no keyboard can be asked. Each
//! press of the lock turns the key at one place, and a key that types was not locked. Kept per key interface, by its
//! path, so that typing on one board says nothing of another's. A board stays listed, with nothing locked at first,
//! until it is unplugged.

use led_core::Cells;

#[derive(Debug, Default)]
pub struct KeyLocks(Vec<(String, Cells)>);

impl KeyLocks {
    /// The board at `path` is there: what is locked on it, nothing unless it was known already.
    pub fn add(&mut self, path: &str) -> &mut Cells {
        let known = self
            .0
            .iter()
            .position(|(p, _)| p.eq_ignore_ascii_case(path));
        let slot = known.unwrap_or_else(|| {
            self.0.push((path.to_owned(), Cells::default()));
            self.0.len() - 1
        });
        &mut self.0[slot].1
    }

    /// The lock was pressed for the key at `at`: whether that key is off now.
    pub fn turn(&mut self, path: &str, at: (u8, u8)) -> bool {
        let locked = self.add(path);
        let off = !locked.contains(at);
        if off {
            locked.insert(at);
        } else {
            locked.remove(at);
        }
        off
    }

    /// The key at `at` typed, so it is not locked. Whether it was thought to be.
    pub fn typed(&mut self, path: &str, at: (u8, u8)) -> bool {
        let locked = self.add(path);
        let was = locked.contains(at);
        locked.remove(at);
        was
    }

    /// Every board and what is locked on it.
    pub fn iter(&self) -> impl Iterator<Item = (&str, Cells)> {
        self.0.iter().map(|(path, cells)| (path.as_str(), *cells))
    }

    /// Forgets the boards that are not to be kept: one that was unplugged has all its keys on.
    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.0.retain(|(path, _)| keep(path));
    }

    /// Nothing is known to be locked any more. The boards are still there.
    pub fn clear(&mut self) {
        for (_, locked) in &mut self.0 {
            *locked = Cells::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_board_s_typing_says_nothing_of_another_s_lock() {
        let mut locks = KeyLocks::default();
        assert!(locks.turn("A", (1, 2)));
        assert!(!locks.typed("B", (1, 2)), "the same place on another board");
        assert!(!locks.typed("A", (1, 3)));
        assert!(locks.turn("B", (1, 2)), "a board of its own");
        assert!(locks.typed("a", (1, 2)), "Windows does not mind the case");
        assert!(!locks.typed("A", (1, 2)), "mended once");
        locks.retain(|path| path != "B");
        assert!(locks.turn("B", (1, 2)), "forgotten");
    }
}
