//! What each page of the keyboard test says, the buttons of its question with the answer each one gives, and the link
//! that begins a report on GitHub.

use led_core::{
    KeyId, Rgb,
    board_test::{KeyAsk, TestAnswer, TestOutcome, TestReport, TestStep},
};

use crate::{KeyboardTest, REPO_URL};

/// What the user types while the colours move. Every letter is in it, and it is known by heart.
const SENTENCE: &str = "The quick brown fox jumps over the lazy dog";

pub(super) struct Page {
    pub phase: KeyboardTest,
    /// The question, or what to do. At most about 40 letters: it is one line of the largest text.
    pub title: String,
    pub sub: String,
    /// Over the buttons.
    pub line: String,
}

/// A colour in words.
pub(super) fn color(c: Rgb) -> &'static str {
    match (c.r > 127, c.g > 127, c.b > 127) {
        (true, false, false) => "red",
        (false, true, false) => "green",
        (false, false, true) => "blue",
        (true, true, false) => "yellow",
        (true, false, true) => "pink",
        (false, true, true) => "light blue",
        (true, true, true) => "white",
        (false, false, false) => "dark",
    }
}

/// The keys that are only looked at, by what is printed on them.
fn key(key: KeyId) -> &'static str {
    match key {
        KeyId::MetaLeft => "the left Windows key",
        KeyId::MetaRight => "the right Windows key",
        KeyId::Fn => "the Fn key",
        KeyId::ContextMenu => "the menu key",
        _ => "this key",
    }
}

pub(super) fn page(step: &TestStep, name: &str, again: bool) -> Page {
    let page = |phase, title: &str, sub: &str, line: &str| Page {
        phase,
        title: title.into(),
        sub: sub.into(),
        line: line.into(),
    };
    match step {
        TestStep::Intro => page(
            KeyboardTest::Intro,
            "Let's test your keyboard",
            &if again {
                format!("{name}: the same steps as last time, from the start.")
            } else {
                format!("{name} is new to led-setter. Do its lights work?")
            },
            "",
        ),
        TestStep::Reading => page(
            KeyboardTest::Wait,
            "Looking at your keyboard",
            "led-setter checks the model and that your own lighting stays safe.",
            "Nothing to do yet. Just leave it plugged in.",
        ),
        TestStep::Solid { color: c } => {
            let c = color(*c);
            page(
                KeyboardTest::Ask,
                &format!("Are all keys {c}?"),
                &format!("Look at your keyboard. Every key should be {c}, like in the picture."),
                "Look at the keys along the edges too.",
            )
        }
        TestStep::Key {
            n,
            of,
            ask: KeyAsk::Press,
            ..
        } => {
            let left = of.saturating_sub(*n) + 1;
            page(
                KeyboardTest::Press,
                "Press the lit key",
                "Only one key on your keyboard is lit. Press that one, even if the picture shows another.",
                if left <= 5 {
                    "Only a few keys left."
                } else if left <= of / 2 {
                    "More than half is done."
                } else {
                    "Every key gets a turn, also Esc and Tab. Here they are only an answer."
                },
            )
        }
        TestStep::Key {
            key: k,
            ask: KeyAsk::Look,
            ..
        } => page(
            KeyboardTest::Look,
            &format!("Is {} lit?", key(*k)),
            "Only look this time, don't press it. led-setter can't see this key being pressed.",
            "It is the one with the ring in the picture.",
        ),
        TestStep::Moving => page(
            KeyboardTest::Type,
            "Do the colours move smoothly?",
            "Type the sentence below while you watch the keys.",
            SENTENCE,
        ),
        TestStep::Typing => page(
            KeyboardTest::Type,
            "Did every letter arrive?",
            "Compare what you typed with the sentence. Each letter should be there once.",
            SENTENCE,
        ),
        TestStep::Holding { color: c, .. } => {
            let c = color(*c);
            page(
                KeyboardTest::Hold,
                &format!("Watch the {c} light"),
                &format!("It should stay {c} the whole time. Nothing to do, just look."),
                "",
            )
        }
        TestStep::Steady { color: c } => page(
            KeyboardTest::Ask,
            &format!("Did it stay {} all the time?", color(*c)),
            "It should not have changed, blinked or gone out.",
            "One short moment counts too.",
        ),
        TestStep::Replug { unplugged: false } => page(
            KeyboardTest::Wait,
            "Unplug the keyboard",
            "Pull its cable out. The test notices and goes on by itself.",
            "Your keyboard has its own lighting back now.",
        ),
        TestStep::Replug { unplugged: true } => page(
            KeyboardTest::Wait,
            "Now plug it back in",
            "Use the same cable. The test goes on when the keyboard is back.",
            "It is unplugged. Well done.",
        ),
        TestStep::Restored => page(
            KeyboardTest::Ask,
            "Is your own lighting back?",
            "The keyboard should light up as it did before the test.",
            "The picture can't show your own lighting, so look at the keyboard.",
        ),
    }
}

/// The buttons of a question. They weigh the same: the page must not suggest an answer.
pub(super) fn answers(step: &TestStep) -> Vec<(&'static str, TestAnswer)> {
    use TestAnswer::{Nothing, Other, Some, Yes};
    match step {
        TestStep::Solid { color: c } => vec![
            (
                match color(*c) {
                    "red" => "All keys are red",
                    "green" => "All keys are green",
                    "blue" => "All keys are blue",
                    _ => "All keys have it",
                },
                Yes,
            ),
            ("Only some keys", Some),
            ("Another colour", Other),
            ("No light", Nothing),
        ],
        TestStep::Key {
            ask: KeyAsk::Press, ..
        } => vec![("No key is lit", Nothing)],
        TestStep::Key {
            ask: KeyAsk::Look, ..
        } => vec![
            ("This key is lit", Yes),
            ("Another key is lit", Other),
            ("No key is lit", Nothing),
        ],
        TestStep::Moving => vec![
            ("They move smoothly", Yes),
            ("They jerk or flicker", Some),
            ("No light", Nothing),
        ],
        TestStep::Typing => vec![
            ("Every letter, once", Yes),
            ("Some are missing or double", Other),
        ],
        TestStep::Steady { .. } => vec![
            ("It stayed the same", Yes),
            ("It changed or went out", Other),
        ],
        TestStep::Restored => vec![
            ("It looks as before", Yes),
            ("It looks different", Other),
            ("No light", Nothing),
        ],
        TestStep::Intro
        | TestStep::Reading
        | TestStep::Holding { .. }
        | TestStep::Replug { .. } => Vec::new(),
    }
}

/// led-setter lights the board from now on.
pub(super) fn works(outcome: TestOutcome) -> bool {
    matches!(outcome, TestOutcome::Works | TestOutcome::Partly)
}

pub(super) struct Result {
    pub title: &'static str,
    pub sub: &'static str,
    /// The way on to the app.
    pub next: &'static str,
}

pub(super) fn result(report: &TestReport) -> Result {
    let (title, sub) = match report.outcome {
        TestOutcome::Works => (
            "Your keyboard works",
            "led-setter can light it from now on.",
        ),
        TestOutcome::Partly => (
            "Your keyboard mostly works",
            "led-setter can light it from now on. A few things were not as they should be.",
        ),
        TestOutcome::NoLight => (
            "Its lights don't work yet",
            "led-setter leaves its light alone. Your report helps to find out why.",
        ),
        TestOutcome::OtherModel => (
            "This is another model",
            "Nothing was sent to its lights, and led-setter leaves them alone.",
        ),
        TestOutcome::NotSafe => (
            "Stopped, to be safe",
            "The keyboard kept colours it should forget. led-setter leaves its light alone.",
        ),
        TestOutcome::Stopped => (
            "The test stopped early",
            "The report has what is known so far. You can test again at any time.",
        ),
    };
    Result {
        title,
        sub,
        next: if works(report.outcome) {
            "Choose a look"
        } else {
            "Done"
        },
    }
}

/// A new issue with the summary and what was found, and room for the report. The report itself is not in the link: it
/// is too long, and the user should see what becomes public.
pub(super) fn issue_url(report: &TestReport) -> String {
    /// Browsers and GitHub take links up to about 8,000 characters.
    const MOST: usize = 6_000;

    let short: String = report.summary.chars().take(200).collect();
    let mut url = format!(
        "{REPO_URL}/issues/new?title={}&body={}",
        encoded(&format!("Keyboard test: {short}")),
        encoded(&format!("{short}\n"))
    );
    for finding in &report.findings {
        let line = encoded(&format!("\n- {finding}"));
        if url.len() + line.len() > MOST {
            break;
        }
        url.push_str(&line);
    }
    url.push_str(&encoded(
        "\n\nPlease paste the whole report here (\"Copy the report\" in led-setter):\n\n",
    ));
    url
}

/// Percent-encoded for a value of a link.
fn encoded(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len() * 2);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}
