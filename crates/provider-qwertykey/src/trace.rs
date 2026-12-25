//! What passed between the keyboard and this crate, for the test report: the bytes of the first exchange of each kind,
//! how often each kind happened, and how long the writes took.

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Info,
    ReadLighting,
    ReadCurrentSet,
    ReadSet,
    Page,
    SetLighting,
}

impl Kind {
    const ALL: [Kind; 6] = [
        Kind::Info,
        Kind::ReadLighting,
        Kind::ReadCurrentSet,
        Kind::ReadSet,
        Kind::Page,
        Kind::SetLighting,
    ];

    fn name(self) -> &'static str {
        match self {
            Kind::Info => "model text",
            Kind::ReadLighting => "read lighting",
            Kind::ReadCurrentSet => "read current colour set",
            Kind::ReadSet => "read saved colour set",
            Kind::Page => "colour page",
            Kind::SetLighting => "set lighting",
        }
    }
}

/// Replies kept of the first exchange of a kind.
const REPLIES: usize = 3;
/// Write times kept between two calls of `take_times`.
const TIMES: usize = 20_000;

#[derive(Default)]
struct Count {
    sent: u64,
    unanswered: u64,
    lines: Vec<String>,
}

#[derive(Default)]
pub struct Trace {
    counts: [Count; Kind::ALL.len()],
    times: Vec<Duration>,
    /// The kind whose first exchange is being recorded.
    recording: Option<Kind>,
}

impl Trace {
    pub fn sent(&mut self, kind: Kind, bytes: &[u8]) {
        let count = &mut self.counts[kind as usize];
        count.sent += 1;
        self.recording = (count.sent == 1).then_some(kind);
        if self.recording.is_some() {
            count.lines.push(format!("sent     {}", hex(bytes)));
        }
    }

    pub fn received(&mut self, kind: Kind, bytes: &[u8]) {
        let count = &mut self.counts[kind as usize];
        if self.recording == Some(kind) && count.lines.len() <= REPLIES {
            count.lines.push(format!("received {}", hex(bytes)));
        }
    }

    pub fn unanswered(&mut self, kind: Kind) {
        self.counts[kind as usize].unanswered += 1;
    }

    pub fn wrote_in(&mut self, time: Duration) {
        if self.times.len() < TIMES {
            self.times.push(time);
        }
    }

    pub fn take_times(&mut self) -> Vec<Duration> {
        std::mem::take(&mut self.times)
    }

    pub fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for kind in Kind::ALL {
            let count = &self.counts[kind as usize];
            if count.sent == 0 {
                continue;
            }
            lines.push(format!(
                "{}: {} sent, {} without reply. First one:",
                kind.name(),
                count.sent,
                count.unanswered
            ));
            lines.extend(count.lines.iter().map(|l| format!("  {l}")));
        }
        lines
    }
}

/// Hex, without the zeros at the end.
fn hex(bytes: &[u8]) -> String {
    let used = bytes.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let text: Vec<String> = bytes[..used].iter().map(|b| format!("{b:02x}")).collect();
    match bytes.len() - used {
        0 => text.join(" "),
        zeros => format!("{} (+{zeros} x 00)", text.join(" ")),
    }
}
