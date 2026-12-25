//! The keyboard test as bookkeeping: which step is asked, what each answer does and what has been found. It touches
//! no board and no clock, so it is tested with made-up readings and times. The engine does what an [`Effect`] says and
//! shows what [`Flow::picture`] is.

use std::time::Duration;

use led_core::{
    KeyId, Rgb,
    board_test::{KeyAsk, TestAnswer, TestOutcome, TestStep},
    test_board::BoardReading,
};

pub const RED: Rgb = Rgb::new(255, 0, 0);
pub const GREEN: Rgb = Rgb::new(0, 255, 0);
pub const BLUE: Rgb = Rgb::new(0, 0, 255);
/// The colour that is held with nothing sent.
pub const HELD: Rgb = Rgb::new(255, 255, 255);
const SOLIDS: [(Rgb, &str); 3] = [(RED, "red"), (GREEN, "green"), (BLUE, "blue")];
/// The stages of the progress line.
pub const STEPS: u8 = 12;
/// Timings kept: a tester who leaves the wave running must not grow the daemon without end.
const MAX_TIMINGS: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Intro,
    Reading,
    /// Index into the three solid colours.
    Solid(usize),
    Key {
        index: usize,
        retried: bool,
    },
    Moving,
    Typing,
    Holding {
        until: Duration,
    },
    Steady,
    Replug {
        unplugged: bool,
    },
    Restored,
}

/// What the engine does after the flow moved on. The board's picture is [`Flow::picture`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Show the picture of the new step.
    Show,
    /// Give the board its own lighting back.
    Restore,
    /// Read the board again: it came back.
    ReadBack,
    End(TestOutcome),
}

/// What the board shows in a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Picture {
    /// What it showed: nothing is sent.
    Unchanged,
    All(Rgb),
    One(KeyId),
    /// The moving wave.
    Wave,
    /// One still frame, after which nothing is sent.
    Still(Rgb),
}

pub struct Flow {
    pub stage: Stage,
    /// Every key of the layout, in layout order.
    keys: Vec<KeyId>,
    /// The provider's ways of putting a frame on the board, and the one in use.
    ways: &'static [&'static str],
    pub way: usize,
    hold: Duration,
    /// What the board said before the first change.
    pub before: Option<BoardReading>,
    /// Every answer and check, in order, one line each.
    pub log: Vec<String>,
    pub wrong_keys: Vec<String>,
    /// What did not work, one sentence each.
    pub findings: Vec<String>,
    /// Time of each whole frame, and of each single write to the board.
    pub frames: Vec<Duration>,
    pub writes: Vec<Duration>,
    pub write_errors: Vec<String>,
}

fn solid_name(index: usize) -> &'static str {
    SOLIDS[index].1
}

/// Windows keeps these keys or never sees them, so the user only looks.
fn ask_of(key: KeyId) -> KeyAsk {
    match key {
        KeyId::MetaLeft | KeyId::MetaRight | KeyId::Fn => KeyAsk::Look,
        _ => KeyAsk::Press,
    }
}

/// A key as a person calls it: `KeyA` is "A", `ShiftLeft` "Shift Left".
fn key_name(key: KeyId) -> String {
    let id = key.to_string();
    if let Some(rest) = id.strip_prefix("Key").or_else(|| id.strip_prefix("Digit")) {
        return rest.to_owned();
    }
    let mut name = String::new();
    for c in id.chars() {
        if c.is_ascii_uppercase() && !name.is_empty() {
            name.push(' ');
        }
        name.push(c);
    }
    name
}

fn answer_name(answer: TestAnswer) -> String {
    match answer {
        TestAnswer::Yes => "yes".into(),
        TestAnswer::Some => "only partly".into(),
        TestAnswer::Other => "something else".into(),
        TestAnswer::Nothing => "nothing".into(),
        TestAnswer::Pressed(key) => format!("pressed {key}"),
        TestAnswer::Stop => "stop".into(),
    }
}

impl Flow {
    pub fn new(keys: Vec<KeyId>, ways: &'static [&'static str], hold: Duration) -> Self {
        Self {
            stage: Stage::Intro,
            keys,
            ways,
            way: 0,
            hold,
            before: None,
            log: Vec::new(),
            wrong_keys: Vec::new(),
            findings: Vec::new(),
            frames: Vec::new(),
            writes: Vec::new(),
            write_errors: Vec::new(),
        }
    }

    pub fn way_name(&self) -> &'static str {
        self.ways.get(self.way).copied().unwrap_or("?")
    }

    pub fn step(&self) -> TestStep {
        match self.stage {
            Stage::Intro => TestStep::Intro,
            Stage::Reading => TestStep::Reading,
            Stage::Solid(i) => TestStep::Solid { color: SOLIDS[i].0 },
            Stage::Key { index, .. } => TestStep::Key {
                key: self.keys[index],
                n: index as u16 + 1,
                of: self.keys.len() as u16,
                ask: ask_of(self.keys[index]),
            },
            Stage::Moving => TestStep::Moving,
            Stage::Typing => TestStep::Typing,
            Stage::Holding { .. } => TestStep::Holding {
                color: HELD,
                seconds: self.hold.as_secs() as u16,
            },
            Stage::Steady => TestStep::Steady { color: HELD },
            Stage::Replug { unplugged } => TestStep::Replug { unplugged },
            Stage::Restored => TestStep::Restored,
        }
    }

    pub fn step_no(&self) -> u8 {
        match self.stage {
            Stage::Intro => 1,
            Stage::Reading => 2,
            Stage::Solid(i) => 3 + i as u8,
            Stage::Key { .. } => 6,
            Stage::Moving => 7,
            Stage::Typing => 8,
            Stage::Holding { .. } => 9,
            Stage::Steady => 10,
            Stage::Replug { .. } => 11,
            Stage::Restored => 12,
        }
    }

    /// The step in words, for the report of a test that did not finish.
    pub fn step_name(&self) -> String {
        match self.stage {
            Stage::Intro => "the introduction".into(),
            Stage::Reading => "reading the keyboard".into(),
            Stage::Solid(i) => format!("all keys {}", solid_name(i)),
            Stage::Key { index, .. } => format!("key {}", self.keys[index]),
            Stage::Moving => "the moving colours".into(),
            Stage::Typing => "typing with moving colours".into(),
            Stage::Holding { .. } => "holding a still colour".into(),
            Stage::Steady => "the question about the still colour".into(),
            Stage::Replug { .. } => "unplugging and plugging back in".into(),
            Stage::Restored => "the last question".into(),
        }
    }

    pub fn picture(&self) -> Picture {
        match self.stage {
            Stage::Solid(i) => Picture::All(SOLIDS[i].0),
            Stage::Key { index, .. } => Picture::One(self.keys[index]),
            Stage::Moving | Stage::Typing => Picture::Wave,
            Stage::Holding { .. } => Picture::Still(HELD),
            _ => Picture::Unchanged,
        }
    }

    pub fn moving(&self) -> bool {
        matches!(self.stage, Stage::Moving | Stage::Typing)
    }

    fn note(&mut self, line: impl Into<String>) {
        self.log.push(line.into());
    }

    fn finding(&mut self, sentence: impl Into<String>) {
        let sentence = sentence.into();
        if !self.findings.contains(&sentence) {
            self.findings.push(sentence);
        }
    }

    pub fn frame_written(&mut self, took: Duration) {
        if self.frames.len() < MAX_TIMINGS {
            self.frames.push(took);
        }
    }

    pub fn reports_written(&mut self, took: Vec<Duration>) {
        let room = MAX_TIMINGS.saturating_sub(self.writes.len());
        self.writes.extend(took.into_iter().take(room));
    }

    pub fn write_failed(&mut self, error: String) {
        if self.write_errors.len() < 100 {
            self.write_errors.push(error);
        }
        self.finding("Writing colours to the keyboard failed.");
    }

    /// `Err`: the step does not take this answer. `now` is the engine clock.
    pub fn answer(&mut self, answer: TestAnswer, now: Duration) -> Result<Effect, String> {
        let asked = self.stage;
        let refused = || Err(format!("{answer:?} does not answer {asked:?}"));
        if answer == TestAnswer::Stop {
            let step = self.step_name();
            self.note(format!("Stopped by the user during {step}."));
            return Ok(Effect::End(TestOutcome::Stopped));
        }
        use TestAnswer::{Nothing, Other, Pressed, Some as Partly, Yes};
        match (self.stage, answer) {
            (Stage::Intro, Yes) => {
                self.stage = Stage::Reading;
                self.note("Start: yes");
                Ok(Effect::Show)
            }
            (Stage::Solid(i), Yes | Partly | Other | Nothing) => Ok(self.solid(i, answer)),
            (Stage::Key { index, retried }, _) => {
                let key = self.keys[index];
                let n = format!("Key {} of {}, {key} lit", index + 1, self.keys.len());
                match (ask_of(key), answer) {
                    (KeyAsk::Press, Pressed(pressed)) if pressed == key => {
                        self.note(format!("{n}: pressed it"));
                    }
                    (KeyAsk::Press, Pressed(pressed)) if !retried => {
                        self.note(format!("{n}: pressed {pressed}, asked again"));
                        self.stage = Stage::Key {
                            index,
                            retried: true,
                        };
                        return Ok(Effect::Show);
                    }
                    (KeyAsk::Press, Pressed(pressed)) => {
                        self.note(format!("{n}: pressed {pressed}"));
                        self.wrong_keys
                            .push(format!("lit {key}, pressed {pressed}"));
                        self.finding(format!(
                            "{} was lit, but {} was pressed.",
                            key_name(key),
                            key_name(pressed)
                        ));
                    }
                    (_, Nothing) => {
                        self.note(format!("{n}: nothing lit"));
                        self.wrong_keys.push(format!("lit {key}, nothing lit"));
                        self.finding(format!("{} did not light.", key_name(key)));
                    }
                    (KeyAsk::Look, Yes) => self.note(format!("{n}: seen")),
                    (KeyAsk::Look, Other) => {
                        self.note(format!("{n}: another key is lit"));
                        self.wrong_keys
                            .push(format!("lit {key}, another key is lit"));
                        self.finding(format!("Another key lit instead of {}.", key_name(key)));
                    }
                    _ => return refused(),
                }
                self.stage = if index + 1 < self.keys.len() {
                    Stage::Key {
                        index: index + 1,
                        retried: false,
                    }
                } else {
                    Stage::Moving
                };
                Ok(Effect::Show)
            }
            (Stage::Moving, Yes | Partly | Nothing) => {
                self.note(format!("Moving colours: {}", answer_name(answer)));
                match answer {
                    Partly => self.finding("The moving colours jerk or flicker."),
                    Nothing => self.finding("The moving colours did not show."),
                    _ => {}
                }
                self.stage = Stage::Typing;
                Ok(Effect::Show)
            }
            (Stage::Typing, Yes | Other) => {
                self.note(format!(
                    "Typing while the colours move, every letter once: {}",
                    answer_name(answer)
                ));
                if answer == Other {
                    self.finding("Letters got lost or doubled while the colours moved.");
                }
                self.stage = Stage::Holding {
                    until: now + self.hold,
                };
                Ok(Effect::Show)
            }
            (Stage::Steady, Yes | Other) => {
                self.note(format!(
                    "Still colour stayed for {} s: {}",
                    self.hold.as_secs(),
                    answer_name(answer)
                ));
                if answer == Other {
                    self.finding("A still colour did not stay while nothing was sent.");
                }
                self.stage = Stage::Replug { unplugged: false };
                Ok(Effect::Restore)
            }
            (Stage::Restored, Yes | Other | Nothing) => {
                self.note(format!(
                    "Lit as before the test after plugging back in: {}",
                    answer_name(answer)
                ));
                if answer != Yes {
                    self.finding(
                        "After plugging back in, the keyboard does not light as it did before.",
                    );
                }
                Ok(Effect::End(if self.findings.is_empty() {
                    TestOutcome::Works
                } else {
                    TestOutcome::Partly
                }))
            }
            _ => refused(),
        }
    }

    fn solid(&mut self, index: usize, answer: TestAnswer) -> Effect {
        let name = solid_name(index);
        let way = self.way_name();
        self.note(format!("All keys {name} ({way}): {}", answer_name(answer)));
        match answer {
            TestAnswer::Nothing if index == 0 => {
                if self.way + 1 < self.ways.len() {
                    self.way += 1;
                    return Effect::Show;
                }
                self.finding("Nothing lit, with any way of sending colours.");
                return Effect::End(TestOutcome::NoLight);
            }
            TestAnswer::Nothing => self.finding(format!("Asked for {name}, nothing lit.")),
            TestAnswer::Some => {
                self.finding(format!("Only a part of the keyboard lit for {name}."));
            }
            TestAnswer::Other => self.finding(format!("Asked for {name}, another colour showed.")),
            _ => {}
        }
        self.stage = if index + 1 < SOLIDS.len() {
            Stage::Solid(index + 1)
        } else if self.keys.is_empty() {
            Stage::Moving
        } else {
            Stage::Key {
                index: 0,
                retried: false,
            }
        };
        Effect::Show
    }

    /// The first reading, before anything on the board changed. `Show`: go on with the one write that is checked.
    pub fn read_before(&mut self, reading: BoardReading) -> Effect {
        for note in &reading.notes {
            self.note(format!("Before: {note}"));
        }
        let effect = if reading.model_text.is_none() {
            self.finding(
                "The keyboard did not say which model it is, so nothing was sent to its lights.",
            );
            Effect::End(TestOutcome::OtherModel)
        } else if !reading.known_model {
            self.finding(
                "This is another model than the one supported, so nothing was sent to its lights.",
            );
            Effect::End(TestOutcome::OtherModel)
        } else {
            Effect::Show
        };
        self.before = Some(reading);
        effect
    }

    /// The reading after the first write. A saved colour set that changed ends the test.
    pub fn read_after(&mut self, reading: BoardReading) -> Effect {
        for note in &reading.notes {
            self.note(format!("After the first colours: {note}"));
        }
        if self.compare_sets(&reading, "the first colours") {
            return Effect::End(TestOutcome::NotSafe);
        }
        self.stage = Stage::Solid(0);
        Effect::Show
    }

    /// Compares the saved colour sets with those of before. True when one changed.
    fn compare_sets(&mut self, now: &BoardReading, after: &str) -> bool {
        let before = self.before.as_ref().map(|b| b.stored.clone());
        let before = before.unwrap_or_default();
        let mut changed = false;
        for set in 0..before.len().max(now.stored.len()) {
            let pair = (
                before.get(set).and_then(Option::as_ref),
                now.stored.get(set).and_then(Option::as_ref),
            );
            match pair {
                (Some(a), Some(b)) if a == b => {
                    self.note(format!("Saved colour set {set} after {after}: unchanged"));
                }
                (Some(a), Some(b)) => {
                    changed = true;
                    let differ =
                        a.iter().zip(b).filter(|(x, y)| x != y).count() + a.len().abs_diff(b.len());
                    self.note(format!(
                        "Saved colour set {set} after {after}: {differ} bytes CHANGED"
                    ));
                    self.finding("Colours sent to the keyboard ended up in its own memory.");
                }
                _ => {
                    self.note(format!("Saved colour set {set} after {after}: not checked"));
                    self.finding("Whether colours get saved in the keyboard could not be checked.");
                }
            }
        }
        changed
    }

    /// The board left or came back. `None` when that changes nothing.
    pub fn connected(&mut self, connected: bool) -> Option<Effect> {
        match (self.stage, connected) {
            (Stage::Replug { unplugged: false }, false) => {
                self.note("Unplugged.");
                self.stage = Stage::Replug { unplugged: true };
                Some(Effect::Show)
            }
            (Stage::Replug { unplugged: true }, true) => {
                self.note("Plugged back in.");
                Some(Effect::ReadBack)
            }
            (Stage::Replug { .. }, _) => None,
            (_, true) => None,
            (_, false) => {
                let step = self.step_name();
                self.note(format!("The keyboard disconnected during {step}."));
                self.finding(format!("The keyboard disconnected during {step}."));
                Some(Effect::End(TestOutcome::Stopped))
            }
        }
    }

    /// The reading after the replug.
    pub fn read_back(&mut self, reading: BoardReading) -> Effect {
        for note in &reading.notes {
            self.note(format!("After plugging back in: {note}"));
        }
        // Only shown by the custom mode, and command 7 may have saved another one: worth knowing, not a problem.
        let set = self.before.as_ref().and_then(|b| b.selected_set);
        if let (Some(before), Some(now)) = (set, reading.selected_set)
            && before != now
        {
            self.note(format!(
                "Custom colour set selected: {now}, before the test {before}. The user can pick theirs on the keyboard."
            ));
        }
        let before = self.before.as_ref().and_then(|b| b.lighting.clone());
        match (before, &reading.lighting) {
            (Some(before), Some(now)) if &before == now => {
                self.note("Lighting setting after plugging back in: unchanged");
            }
            (Some(before), Some(now)) => {
                self.note(format!("Lighting setting after plugging back in: {now}"));
                self.note(format!("Lighting setting before the test: {before}"));
                self.finding(
                    "The keyboard's lighting setting reads differently than before the test.",
                );
            }
            _ => self.note("Lighting setting after plugging back in: not compared"),
        }
        if self.compare_sets(&reading, "plugging back in") {
            return Effect::End(TestOutcome::NotSafe);
        }
        self.stage = Stage::Restored;
        Effect::Show
    }

    /// The test ends without an answer, for `why`.
    pub fn cut_off(&mut self, why: &str) {
        let step = self.step_name();
        self.note(format!("{why} during {step}."));
    }

    /// Ends the hold when its time has come. True when it did.
    pub fn tick(&mut self, now: Duration) -> bool {
        match self.stage {
            Stage::Holding { until } if now >= until => {
                self.stage = Stage::Steady;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAYS: &[&str] = &["first", "second"];
    const HOLD: Duration = Duration::from_secs(10);

    fn reading(colour: u8) -> BoardReading {
        BoardReading {
            model_text: Some("model".into()),
            known_model: true,
            lighting: Some("mode 5".into()),
            stored: vec![Some(vec![colour; 6]), Some(vec![2; 6])],
            ..BoardReading::default()
        }
    }

    fn at_red(keys: &[KeyId]) -> Flow {
        let mut flow = Flow::new(keys.to_vec(), WAYS, HOLD);
        flow.answer(TestAnswer::Yes, Duration::ZERO).unwrap();
        assert_eq!(flow.read_before(reading(1)), Effect::Show);
        assert_eq!(flow.read_after(reading(1)), Effect::Show);
        flow
    }

    fn answer(flow: &mut Flow, a: TestAnswer) -> Effect {
        flow.answer(a, Duration::ZERO).unwrap()
    }

    #[test]
    fn a_saved_set_that_changed_stops_the_test_and_one_that_cannot_be_read_does_not() {
        let mut flow = Flow::new(vec![KeyId::Escape], WAYS, HOLD);
        answer(&mut flow, TestAnswer::Yes);
        flow.read_before(reading(1));
        assert_eq!(
            flow.read_after(reading(9)),
            Effect::End(TestOutcome::NotSafe)
        );

        let mut flow = Flow::new(vec![KeyId::Escape], WAYS, HOLD);
        answer(&mut flow, TestAnswer::Yes);
        flow.read_before(BoardReading {
            stored: vec![None, None],
            ..reading(1)
        });
        assert_eq!(flow.read_after(reading(9)), Effect::Show);
        assert!(!flow.findings.is_empty(), "it says it could not check");
    }

    #[test]
    fn nothing_on_red_tries_the_next_way_then_gives_up() {
        let mut flow = at_red(&[KeyId::Escape]);
        assert_eq!(answer(&mut flow, TestAnswer::Nothing), Effect::Show);
        assert_eq!((flow.stage, flow.way), (Stage::Solid(0), 1));
        assert_eq!(
            answer(&mut flow, TestAnswer::Nothing),
            Effect::End(TestOutcome::NoLight)
        );

        let mut flow = at_red(&[KeyId::Escape]);
        answer(&mut flow, TestAnswer::Nothing);
        answer(&mut flow, TestAnswer::Yes);
        assert_eq!((flow.stage, flow.way), (Stage::Solid(1), 1), "and keeps it");
    }

    #[test]
    fn a_wrong_key_is_asked_once_more_then_recorded() {
        let mut flow = at_red(&[KeyId::KeyA, KeyId::Fn]);
        for _ in 0..3 {
            answer(&mut flow, TestAnswer::Yes);
        }
        let key_a = Stage::Key {
            index: 0,
            retried: true,
        };
        answer(&mut flow, TestAnswer::Pressed(KeyId::KeyS));
        assert_eq!(flow.stage, key_a);
        answer(&mut flow, TestAnswer::Pressed(KeyId::KeyS));
        assert_eq!(flow.wrong_keys, ["lit KeyA, pressed KeyS"]);
        // Fn is only looked at: a press does not answer it.
        assert!(
            flow.answer(TestAnswer::Pressed(KeyId::Fn), Duration::ZERO)
                .is_err()
        );
        answer(&mut flow, TestAnswer::Yes);
        assert_eq!(flow.stage, Stage::Moving);
    }

    #[test]
    fn hold_replug_and_restored_move_by_time_and_events() {
        let mut flow = at_red(&[]);
        for _ in 0..3 {
            answer(&mut flow, TestAnswer::Yes);
        }
        answer(&mut flow, TestAnswer::Yes);
        flow.answer(TestAnswer::Yes, Duration::from_secs(5))
            .unwrap();
        assert!(!flow.tick(Duration::from_secs(14)));
        assert!(flow.answer(TestAnswer::Yes, Duration::ZERO).is_err());
        assert!(flow.tick(Duration::from_secs(15)));
        assert_eq!(answer(&mut flow, TestAnswer::Yes), Effect::Restore);
        assert_eq!(flow.connected(true), None, "still plugged in");
        assert_eq!(flow.connected(false), Some(Effect::Show));
        assert_eq!(flow.connected(true), Some(Effect::ReadBack));
        assert_eq!(flow.read_back(reading(1)), Effect::Show);
        assert_eq!(
            answer(&mut flow, TestAnswer::Yes),
            Effect::End(TestOutcome::Works)
        );

        // Anywhere else, a board that leaves ends the test.
        let mut flow = at_red(&[]);
        assert_eq!(
            flow.connected(false),
            Some(Effect::End(TestOutcome::Stopped))
        );
    }
}
