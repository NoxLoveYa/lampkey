//! The bug report. It goes to the relay (`reports/` in the repository), which posts it as an issue on GitHub: the user
//! needs no account, and the app holds no key. Without a relay, or when it takes no report, the browser opens a new issue
//! on GitHub that is filled in, and the user posts it.

use serde::Serialize;

/// Where the relay is, once the owner runs one (`reports/README.md`). A test build is compiled with `LAMPKEY_REPORTS`.
pub const RELAY: Option<&str> = match option_env!("LAMPKEY_REPORTS") {
    Some(address) => Some(address),
    None => OWNERS_RELAY,
};
const OWNERS_RELAY: Option<&str> = None;

/// The most of the user's words that the relay takes, in UTF-16 units as it counts them.
const MOST_WORDS: usize = 4_000;

/// What became of a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sent {
    Posted,
    /// No connection, GitHub down or too many reports today.
    Later,
    /// The relay is gone, or takes no such report.
    Refused,
}

pub fn send(relay: &str, json: &str) -> Sent {
    let sent = match catalog::post_json(relay, json) {
        Ok(201) => Sent::Posted,
        Ok(429 | 500..) | Err(_) => Sent::Later,
        Ok(_) => Sent::Refused,
    };
    if sent != Sent::Posted {
        log::warn!("the report was not sent: {sent:?}");
    }
    sent
}

/// The form gives the issue its label. An address with `labels` is a 404 for everyone who may not label issues.
const NEW_ISSUE: &str = "https://github.com/NoxLoveYa/lampkey/issues/new?template=bug.yml";
/// Windows opens no longer address than 2,083 characters.
const LONGEST: usize = 2_000;

/// What can be wrong, in the order of the choices in the dialog.
pub const KINDS: [&str; 5] = ["Light", "Keys", "Crash", "Slow", "Other"];

#[derive(Serialize)]
pub struct Report<'a> {
    pub kind: &'a str,
    pub words: &'a str,
    pub keyboard: &'a str,
    pub version: &'a str,
    /// The version the user goes back to.
    pub back_to: Option<&'a str>,
    pub system: &'a str,
}

impl Report<'_> {
    /// As the relay reads it.
    pub fn json(&self) -> String {
        let mut units = 0;
        let words = self.words.trim();
        let fits = words.char_indices().find(|(_, c)| {
            units += c.len_utf16();
            units > MOST_WORDS
        });
        let words = &words[..fits.map_or(words.len(), |(at, _)| at)];
        serde_json::to_string(&Report { words, ..*self }).expect("only text")
    }

    pub fn url(&self) -> String {
        let words: Vec<char> = self.words.trim().chars().collect();
        let mut len = words.len();
        loop {
            let mut text: String = words[..len].iter().collect();
            if len < words.len() {
                text.push('…');
            }
            let url = self.url_with(&text);
            if url.len() <= LONGEST || len == 0 {
                return url;
            }
            // A character takes 1 to 12 in the address: never past the longest text that fits.
            len -= ((url.len() - LONGEST) / 12).clamp(1, len);
        }
    }

    fn url_with(&self, words: &str) -> String {
        let first = words.lines().next().unwrap_or_default();
        let mut title: String = first.chars().take(60).collect();
        if title.len() < first.len() {
            title.push('…');
        }
        let back = match self.back_to {
            Some(version) => format!(", went back to {version}"),
            None => String::new(),
        };
        // The ids of the fields in .github/ISSUE_TEMPLATE/bug.yml.
        [
            ("title", format!("{}: {title}", self.kind)),
            ("happened", words.to_owned()),
            ("keyboard", self.keyboard.to_owned()),
            ("version", format!("{}{back}", self.version)),
            ("windows", self.system.to_owned()),
        ]
        .iter()
        .fold(NEW_ISSUE.to_owned(), |url, (field, text)| {
            format!("{url}&{field}={}", encode(text))
        })
    }
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte.into());
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}
