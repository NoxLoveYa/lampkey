//! The layout check: which of a board's candidate layouts is the physical one?
//!
//! Layouts differ in which keys exist (the ISO key left of Z, the JIS keys, the two halves of a split space bar).
//! The check lights one such key, the user presses it or says none is lit, and the answer drops the candidates that
//! disagree. Each step picks the key that splits the remaining candidates most evenly. This module is pure: the
//! engine lights the keys and talks to the GUI.
//!
//! shortcut: only key presence is used. Layouts that differ only in a key's shape (ISO vs ANSI Enter) are not told
//! apart by a key press; the check ends `Inconclusive` and the GUI offers the manual list.

use led_core::{KeyId, Layout, provider::LayoutChoice};

/// Keys the user can find fastest, tried first when two keys split the candidates equally.
const PREFERRED: [KeyId; 8] = [
    KeyId::IntlBackslash,
    KeyId::SpaceLeft,
    KeyId::IntlYen,
    KeyId::IntlRo,
    KeyId::Convert,
    KeyId::NonConvert,
    KeyId::KanaMode,
    KeyId::Space,
];

pub struct Candidate {
    pub choice: LayoutChoice,
    pub layout: Layout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Light `key`; it is step `step` of at most `of`.
    Step {
        key: KeyId,
        step: u8,
        of: u8,
    },
    /// Index into [`Check::candidates`].
    Done(usize),
    Inconclusive,
}

pub struct Check {
    candidates: Vec<Candidate>,
    remaining: Vec<usize>,
    /// Steps already answered.
    asked: u8,
    shown: Option<KeyId>,
}

impl Check {
    /// Begins a check over `candidates` and says what comes first.
    pub fn start(candidates: Vec<Candidate>) -> (Self, Outcome) {
        let remaining = (0..candidates.len()).collect();
        let mut check = Self {
            candidates,
            remaining,
            asked: 0,
            shown: None,
        };
        let outcome = check.decide();
        (check, outcome)
    }

    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }

    /// The layout to light `key` with: a remaining candidate that has it, else any candidate.
    pub fn layout_with(&self, key: KeyId) -> Option<&Layout> {
        let has = |l: &&Layout| l.index_of(key).is_some();
        self.remaining
            .iter()
            .map(|&i| &self.candidates[i].layout)
            .find(has)
            .or_else(|| self.candidates.iter().map(|c| &c.layout).find(has))
    }

    /// Takes the user's answer to the key last shown. `Some(key)` is a press: it counts when it is the lit key
    /// (either half of a split space bar answers as `Space`), and any other key asks the same question again.
    /// `None` says no key was lit: the board lacks that key.
    pub fn answer(&mut self, pressed: Option<KeyId>) -> Outcome {
        let Some(shown) = self.shown else {
            return self.decide();
        };
        let has_it = match pressed {
            Some(key) if same_key(shown, key) => true,
            Some(_) => return self.decide(),
            None => false,
        };
        self.remaining
            .retain(|&i| self.candidates[i].layout.index_of(shown).is_some() == has_it);
        self.asked += 1;
        self.decide()
    }

    fn decide(&mut self) -> Outcome {
        match self.remaining[..] {
            [] => Outcome::Inconclusive,
            [only] => Outcome::Done(only),
            _ => match pick(&self.candidates, &self.remaining) {
                Some(key) => {
                    self.shown = Some(key);
                    Outcome::Step {
                        key,
                        step: self.asked + 1,
                        of: self.asked + depth(&self.candidates, &self.remaining),
                    }
                }
                None => Outcome::Inconclusive,
            },
        }
    }
}

/// A press of `Space` answers either half of a split space bar: the OS reports one key for both.
fn same_key(shown: KeyId, pressed: KeyId) -> bool {
    shown == pressed
        || (matches!(shown, KeyId::SpaceLeft | KeyId::SpaceRight) && pressed == KeyId::Space)
}

fn count_with(candidates: &[Candidate], remaining: &[usize], key: KeyId) -> usize {
    remaining
        .iter()
        .filter(|&&i| candidates[i].layout.index_of(key).is_some())
        .count()
}

/// The key present in some remaining candidates but not all, splitting them most evenly.
fn pick(candidates: &[Candidate], remaining: &[usize]) -> Option<KeyId> {
    let mut keys: Vec<KeyId> = remaining
        .iter()
        .flat_map(|&i| candidates[i].layout.keys.iter().map(|k| k.id))
        .collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter_map(|key| {
            let with = count_with(candidates, remaining, key);
            (with > 0 && with < remaining.len()).then(|| {
                let rank = PREFERRED
                    .iter()
                    .position(|&p| p == key)
                    .unwrap_or(usize::MAX);
                (
                    with.min(remaining.len() - with),
                    std::cmp::Reverse(rank),
                    std::cmp::Reverse(key),
                    key,
                )
            })
        })
        .max()
        .map(|(_, _, _, key)| key)
}

/// Most steps still needed from `remaining`, whatever the answers are.
fn depth(candidates: &[Candidate], remaining: &[usize]) -> u8 {
    if remaining.len() < 2 {
        return 0;
    }
    let Some(key) = pick(candidates, remaining) else {
        return 0;
    };
    let (with, without): (Vec<usize>, Vec<usize>) = remaining
        .iter()
        .partition(|&&i| candidates[i].layout.index_of(key).is_some());
    1 + depth(candidates, &with).max(depth(candidates, &without))
}

#[cfg(test)]
mod tests {
    use led_core::{KeyDef, LayoutVariant};

    use super::*;

    /// A layout with just these keys, one row, no real geometry.
    fn candidate(id: &str, variant: LayoutVariant, keys: &[KeyId]) -> Candidate {
        let defs = keys
            .iter()
            .enumerate()
            .map(|(i, &id)| KeyDef {
                id,
                label: id.to_string(),
                rect: [i as f32, 0.0, 1.0, 1.0],
                matrix: (0, i as u8),
            })
            .collect();
        Candidate {
            choice: LayoutChoice {
                id: id.into(),
                name: id.to_uppercase(),
                variant,
                verified: true,
            },
            layout: Layout {
                id: id.into(),
                name: id.into(),
                model: "test".into(),
                variant,
                verified: true,
                keys: defs,
                size: [keys.len() as f32, 1.0],
            },
        }
    }

    const BASE: [KeyId; 3] = [KeyId::KeyA, KeyId::KeyZ, KeyId::Enter];

    fn with(extra: &[KeyId]) -> Vec<KeyId> {
        BASE.iter().chain(extra).copied().collect()
    }

    fn all_five() -> Vec<Candidate> {
        vec![
            candidate("ansi", LayoutVariant::Ansi, &with(&[KeyId::Space])),
            candidate(
                "iso",
                LayoutVariant::Iso,
                &with(&[KeyId::IntlBackslash, KeyId::Space]),
            ),
            candidate(
                "jis",
                LayoutVariant::Jis,
                &with(&[KeyId::IntlYen, KeyId::IntlRo, KeyId::Convert, KeyId::Space]),
            ),
            candidate(
                "ansi-split",
                LayoutVariant::AnsiSplit,
                &with(&[KeyId::SpaceLeft, KeyId::SpaceRight]),
            ),
            candidate(
                "iso-split",
                LayoutVariant::IsoSplit,
                &with(&[KeyId::IntlBackslash, KeyId::SpaceLeft, KeyId::SpaceRight]),
            ),
        ]
    }

    fn key_of(outcome: &Outcome) -> KeyId {
        match outcome {
            Outcome::Step { key, .. } => *key,
            other => panic!("expected a step, got {other:?}"),
        }
    }

    fn done_id(check: &Check, outcome: &Outcome) -> String {
        match outcome {
            Outcome::Done(i) => check.candidates()[*i].choice.id.clone(),
            other => panic!("expected Done, got {other:?}"),
        }
    }

    #[test]
    fn iso_board_with_a_normal_space_bar() {
        let (mut check, first) = Check::start(all_five());
        assert_eq!(
            key_of(&first),
            KeyId::IntlBackslash,
            "the splitter users find fastest"
        );
        // Pressing it leaves ISO and ISO split; the next key tells them apart.
        let second = check.answer(Some(KeyId::IntlBackslash));
        assert_eq!(key_of(&second), KeyId::SpaceLeft);
        let end = check.answer(None);
        assert_eq!(done_id(&check, &end), "iso");
    }

    #[test]
    fn iso_split_board() {
        let (mut check, _) = Check::start(all_five());
        check.answer(Some(KeyId::IntlBackslash));
        // The OS reports Space for either half.
        let end = check.answer(Some(KeyId::Space));
        assert_eq!(done_id(&check, &end), "iso-split");
    }

    #[test]
    fn ansi_board_is_found_by_the_absence_of_the_other_keys() {
        let (mut check, first) = Check::start(all_five());
        assert_eq!(key_of(&first), KeyId::IntlBackslash);
        // No key lit: ANSI, ANSI split, JIS remain.
        let next = check.answer(None);
        assert_eq!(key_of(&next), KeyId::SpaceLeft);
        // Still no key lit: ANSI, JIS remain; JIS has the Yen key.
        let next = check.answer(None);
        assert_eq!(key_of(&next), KeyId::IntlYen);
        let end = check.answer(None);
        assert_eq!(done_id(&check, &end), "ansi");
    }

    #[test]
    fn jis_board() {
        let (mut check, _) = Check::start(all_five());
        check.answer(None); // no ISO key
        check.answer(None); // no split space
        let end = check.answer(Some(KeyId::IntlYen));
        assert_eq!(done_id(&check, &end), "jis");
    }

    #[test]
    fn ansi_split_board() {
        let (mut check, _) = Check::start(all_five());
        check.answer(None);
        let end = check.answer(Some(KeyId::Space));
        assert_eq!(done_id(&check, &end), "ansi-split");
    }

    #[test]
    fn step_counter_never_runs_past_the_total() {
        let (mut check, mut outcome) = Check::start(all_five());
        let mut last = 0;
        while let Outcome::Step { step, of, .. } = outcome {
            assert_eq!(step, last + 1);
            assert!(step <= of, "step {step} of {of}");
            last = step;
            outcome = check.answer(None);
        }
        assert!(matches!(outcome, Outcome::Done(_)));
    }

    #[test]
    fn wrong_key_asks_again_without_progress() {
        let (mut check, first) = Check::start(all_five());
        let again = check.answer(Some(KeyId::KeyA));
        assert_eq!(again, first, "same key, same step number");
    }

    #[test]
    fn layouts_with_the_same_keys_are_inconclusive() {
        // Only key presence is known, so these two cannot be told apart (say, ISO Enter shape).
        let twins = vec![
            candidate("a", LayoutVariant::Iso, &with(&[KeyId::IntlBackslash])),
            candidate("b", LayoutVariant::IsoSplit, &with(&[KeyId::IntlBackslash])),
        ];
        let (_, first) = Check::start(twins);
        assert_eq!(first, Outcome::Inconclusive);
    }

    #[test]
    fn twins_left_after_the_answers_are_inconclusive() {
        let (mut check, first) = Check::start(vec![
            candidate("a", LayoutVariant::Ansi, &BASE),
            candidate("b", LayoutVariant::Iso, &with(&[KeyId::IntlBackslash])),
            candidate("c", LayoutVariant::IsoSplit, &with(&[KeyId::IntlBackslash])),
        ]);
        assert_eq!(key_of(&first), KeyId::IntlBackslash);
        assert_eq!(
            check.answer(Some(KeyId::IntlBackslash)),
            Outcome::Inconclusive
        );
    }

    #[test]
    fn one_candidate_is_done_at_once_and_none_is_inconclusive() {
        let (check, outcome) = Check::start(vec![candidate("only", LayoutVariant::Ansi, &BASE)]);
        assert_eq!(done_id(&check, &outcome), "only");
        let (_, outcome) = Check::start(vec![]);
        assert_eq!(outcome, Outcome::Inconclusive);
    }

    #[test]
    fn layout_with_prefers_a_remaining_candidate() {
        let (check, _) = Check::start(all_five());
        assert_eq!(check.layout_with(KeyId::IntlYen).unwrap().id, "jis");
        assert!(check.layout_with(KeyId::Escape).is_none());
    }
}
