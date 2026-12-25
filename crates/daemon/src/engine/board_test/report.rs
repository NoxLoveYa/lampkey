//! The words of the keyboard test's report. It is sent to somebody who does not have the keyboard, so it says
//! everything the test learned, the outcome first. It holds no serial number, path or user name: nothing that goes in
//! here has one.

use std::{fmt::Write, time::Duration};

use led_core::{
    APP_VERSION,
    board_test::{TestOutcome, TestReport},
};

use super::flow::Flow;

/// The most a report may hold, so it can be pasted into a message.
const MAX_BYTES: usize = 20_000;
/// Findings and wrong keys listed before the rest is only counted in the finding list of the GUI.
const MAX_FINDINGS: usize = 30;

/// What the report says about the machine and the keyboard, known before the test sends anything.
pub struct Header {
    /// The device's name in the app.
    pub name: String,
    /// Local date and time of the start.
    pub date: String,
    pub os: String,
    /// The provider's lines about the USB device.
    pub usb: Vec<String>,
}

fn app_line() -> String {
    match option_env!("LED_SETTER_COMMIT") {
        Some(commit) => format!("led-setter {APP_VERSION} (commit {commit})"),
        None => format!("led-setter {APP_VERSION}"),
    }
}

/// `QK61 HE Phantom` as `keyboard-test-qk61-he-phantom.txt`.
pub fn file_name(name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    format!("keyboard-test-{}.txt", words.join("-"))
}

fn outcome_words(outcome: TestOutcome) -> &'static str {
    match outcome {
        TestOutcome::Works => "works",
        TestOutcome::Partly => "lights work, with problems",
        TestOutcome::NoLight => "the lights do not work",
        TestOutcome::OtherModel => "another model, its lights were left alone",
        TestOutcome::NotSafe => "stopped: colours were saved in the keyboard",
        TestOutcome::Stopped => "test not finished",
    }
}

fn summary(header: &Header, flow: &Flow, outcome: Option<TestOutcome>) -> String {
    let firmware = flow
        .before
        .as_ref()
        .and_then(|b| b.firmware.as_ref())
        .map_or_else(String::new, |f| format!(", firmware {f}"));
    let result = match outcome {
        Some(TestOutcome::Partly) if !flow.wrong_keys.is_empty() => {
            let n = flow.wrong_keys.len();
            let keys = if n == 1 { "key differs" } else { "keys differ" };
            format!("works, {n} {keys}")
        }
        Some(outcome) => outcome_words(outcome).to_owned(),
        None => "test running".to_owned(),
    };
    format!("{}{firmware}: {result}", header.name)
}

/// Smallest, median and largest of `times`, in milliseconds.
fn spread(times: &[Duration]) -> String {
    let mut sorted = times.to_vec();
    sorted.sort_unstable();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    match (sorted.first(), sorted.get(sorted.len() / 2), sorted.last()) {
        (Some(&min), Some(&median), Some(&max)) => format!(
            "{} measured, min {:.1} ms, median {:.1} ms, max {:.1} ms",
            sorted.len(),
            ms(min),
            ms(median),
            ms(max)
        ),
        _ => "none measured".to_owned(),
    }
}

fn section(text: &mut String, title: &str, lines: impl IntoIterator<Item = impl AsRef<str>>) {
    let _ = writeln!(text, "\n== {title} ==");
    for line in lines {
        let _ = writeln!(text, "{}", line.as_ref());
    }
}

/// The whole report. `outcome` is `None` while the test runs, for the copy kept on disk.
fn text(header: &Header, flow: &Flow, outcome: Option<TestOutcome>, traffic: &[String]) -> String {
    let mut text = String::from("led-setter keyboard test report. Please send all of it.\n\n");
    let result = match outcome {
        Some(outcome) => summary(header, flow, Some(outcome)),
        None => format!("{}: not finished, at {}", header.name, flow.step_name()),
    };
    let _ = writeln!(text, "Result: {result}");
    if flow.findings.is_empty() {
        let _ = writeln!(text, "Problems: none seen");
    } else {
        let _ = writeln!(text, "Problems:");
        for finding in flow.findings.iter().take(MAX_FINDINGS) {
            let _ = writeln!(text, "- {finding}");
        }
        if let Some(more) = flow.findings.len().checked_sub(MAX_FINDINGS + 1) {
            let _ = writeln!(text, "- and {} more, see below", more + 1);
        }
    }

    let before = flow.before.as_ref();
    let unknown = || "not read".to_owned();
    let mut facts = vec![
        format!("App: {}", app_line()),
        format!("Date: {} (local time of the tester)", header.date),
        format!("System: {}", header.os),
        format!("Keyboard: {}", header.name),
        format!(
            "Model text: {}",
            before
                .and_then(|b| b.model_text.clone())
                .unwrap_or_else(unknown)
        ),
        format!(
            "Firmware: {}",
            before
                .and_then(|b| b.firmware.clone())
                .unwrap_or_else(unknown)
        ),
        format!(
            "Lighting before the test: {}",
            before
                .and_then(|b| b.lighting.clone())
                .unwrap_or_else(unknown)
        ),
        format!(
            "Custom colour set selected before the test: {}",
            before
                .and_then(|b| b.selected_set)
                .map_or_else(unknown, |set| set.to_string())
        ),
        format!("Colours sent by: {}", flow.way_name()),
    ];
    facts.extend(header.usb.iter().cloned());
    section(&mut text, "Keyboard and computer", facts);
    section(&mut text, "Answers and checks, in order", &flow.log);
    if !flow.wrong_keys.is_empty() {
        section(&mut text, "Wrong keys", &flow.wrong_keys);
    }
    let mut timings = vec![
        format!("Whole frames while moving: {}", spread(&flow.frames)),
        format!("Single writes to the keyboard: {}", spread(&flow.writes)),
        format!("Write errors: {}", flow.write_errors.len()),
    ];
    timings.extend(flow.write_errors.iter().take(5).cloned());
    section(&mut text, "Timings", timings);
    section(
        &mut text,
        "Bytes sent and received (first of each kind)",
        traffic,
    );
    truncate(text)
}

fn truncate(mut text: String) -> String {
    const CUT: &str = "\n[cut to fit]\n";
    if text.len() > MAX_BYTES {
        let mut end = MAX_BYTES - CUT.len();
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str(CUT);
    }
    text
}

/// The report of a test that ended, without its file.
pub fn finished(
    header: &Header,
    flow: &Flow,
    outcome: TestOutcome,
    traffic: &[String],
) -> TestReport {
    TestReport {
        outcome,
        summary: summary(header, flow, Some(outcome)),
        findings: flow.findings.clone(),
        text: text(header, flow, Some(outcome), traffic),
        file: None,
    }
}

/// What the file holds while the test runs.
pub fn running(header: &Header, flow: &Flow, traffic: &[String]) -> String {
    text(header, flow, None, traffic)
}
