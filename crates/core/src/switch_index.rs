//! The switch list (`switches/index.json`, `docs/SWITCHES.md` §4.1 and §4.2): CI writes it with
//! [`IndexEntry::from_file`]; the GUI reads the embedded copy with [`Index::parse`] and a downloaded one with
//! [`Index::check_download`]. One file holds every entry, so there is no per-entry download.
//!
//! Everything in a downloaded index is untrusted text from the network: the size is limited before parsing and
//! each entry is checked on its own, so one bad entry is dropped and the rest are kept.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{
    index_file::{is_lower_hex, schema_of, unix_secs, valid_timestamp},
    switches::{
        MAX_CALIBRATIONS, MAX_TEXT, SwitchError, SwitchFile,
        file::{Status, is_reserved_maker, valid_switch_id},
        gains::{Gains, check_gains},
    },
    text::valid_text,
};

/// `schema` of `index.json`. A newer index is refused whole (the GUI keeps the cached one).
pub const INDEX_SCHEMA: u32 = 1;
/// Largest `index.json` the app reads, checked before parsing.
pub const INDEX_LIMIT: usize = 256 * 1024;
pub const MAX_INDEX_ENTRIES: usize = 1024;
/// A downloaded index may be this far ahead of the clock (seconds): clocks differ, a date years ahead is a
/// way to block every later update.
pub const MAX_CLOCK_AHEAD: u64 = 86_400;

/// `index.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Index {
    pub schema: u32,
    /// UTC time of the run that wrote it, `2026-12-20T10:12:00Z`. The online list is used only when this is
    /// later than the embedded one's.
    pub generated: String,
    /// The commit whose `switches/` folder the entries describe: 40 lower-case hex digits.
    pub commit: String,
    /// Sorted by id.
    pub switches: Vec<IndexEntry>,
}

/// One switch of the list: what the picker shows and what a pick stores.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IndexEntry {
    pub id: String,
    pub name: String,
    pub maker: String,
    pub housing: String,
    /// The name in Wootility's Switch Selector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wootility: Option<String>,
    /// The median of the calibrations, renormalised. `null` exactly when `status` is unmeasured.
    #[serde(default)]
    pub gains: Option<Gains>,
    pub status: Status,
    /// Number of calibrations, 0 exactly when unmeasured.
    pub n: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    #[error("the index is {size} bytes, over the {limit} byte limit")]
    TooLarge { size: usize, limit: usize },
    #[error("the index is not valid JSON for this build: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the index has schema {found}, this build reads {INDEX_SCHEMA}")]
    UnknownSchema { found: u32 },
    #[error("`generated` must look like 2026-12-20T10:12:00Z")]
    Generated,
    #[error("`commit` must be 40 lower-case hex digits")]
    Commit,
    #[error("the index lists {0} switches, over the limit of {MAX_INDEX_ENTRIES}")]
    TooManyEntries(usize),
    #[error("the switch {0} is listed twice")]
    DuplicateId(String),
    #[error("switch {id}: {problem}")]
    Entry {
        id: String,
        #[source]
        problem: EntryError,
    },
}

/// Why an index entry is refused: the first problem found, in plain words.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EntryError {
    #[error("not a switch entry: {0}")]
    Shape(String),
    #[error(
        "`id` must look like maker/slug, each part 1 to 48 characters of a-z, 0-9, '-'; the maker `yours` is reserved for files on your computer"
    )]
    Id,
    #[error("{field} must have {min} to 64 characters and no control characters")]
    Text { field: &'static str, min: usize },
    #[error(
        "`gains` must be three numbers from 0.25 to 1.0 with the largest at 1.0, and `null` when unmeasured"
    )]
    Gains,
    #[error("`n` must be 0 when unmeasured, else 1 to {MAX_CALIBRATIONS}")]
    Count,
}

/// Why a downloaded index is not used. The GUI keeps the embedded or cached list and says "Online list unavailable".
#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("{0}")]
    Index(#[from] IndexError),
    #[error("the online list ({online}) is not newer than the one in use ({current})")]
    NotNewer { online: String, current: String },
    #[error("the online list ({online}) is dated more than a day ahead of this computer's clock")]
    FromTheFuture { online: String },
    #[error("none of the {0} entries of the online list is usable")]
    NothingUsable(usize),
}

/// A downloaded index that passed [`Index::check_download`].
#[derive(Debug, Clone, PartialEq)]
pub struct Download {
    /// Only the entries that passed [`IndexEntry::check`], without repeated ids.
    pub index: Index,
    /// Entries left out, as `(id, reason)`: the id is `?` when it could not be read. For the log.
    pub dropped: Vec<(String, EntryError)>,
}

impl Index {
    /// An index with the entries sorted by id (so the same files always give the same index).
    pub fn new(generated: String, commit: String, mut switches: Vec<IndexEntry>) -> Self {
        switches.sort_by(|a, b| a.id.cmp(&b.id));
        Self {
            schema: INDEX_SCHEMA,
            generated,
            commit,
            switches,
        }
    }

    /// Size limit (before parsing), schema, parse, [`Index::validate`]. Any failure refuses the whole index:
    /// for the embedded copy and for CI, where a bad entry is a bug. A download uses [`Index::check_download`].
    pub fn parse(json: &str) -> Result<Self, IndexError> {
        check_size(json)?;
        check_schema(json)?;
        let index: Index = serde_json::from_str(json)?;
        index.validate()?;
        Ok(index)
    }

    /// Pretty JSON, at most [`INDEX_LIMIT`] bytes: the app refuses a larger file.
    pub fn to_json(&self) -> Result<String, IndexError> {
        let json = serde_json::to_string_pretty(self)?;
        check_size(&json)?;
        Ok(json)
    }

    /// Header formats, the entry count, unique ids and [`IndexEntry::check`] of every entry.
    pub fn validate(&self) -> Result<(), IndexError> {
        if self.schema != INDEX_SCHEMA {
            return Err(IndexError::UnknownSchema { found: self.schema });
        }
        check_header(&self.generated, &self.commit)?;
        if self.switches.len() > MAX_INDEX_ENTRIES {
            return Err(IndexError::TooManyEntries(self.switches.len()));
        }
        let mut seen = BTreeSet::new();
        for entry in &self.switches {
            if !seen.insert(&entry.id) {
                return Err(IndexError::DuplicateId(entry.id.clone()));
            }
            entry.check().map_err(|problem| IndexError::Entry {
                id: entry.id.clone(),
                problem,
            })?;
        }
        Ok(())
    }

    pub fn find(&self, id: &str) -> Option<&IndexEntry> {
        self.switches.iter().find(|e| e.id == id)
    }

    /// True when both list the same switches: `generated` and `commit` are not compared, so CI can skip a bot
    /// commit when only they would change.
    pub fn same_switches(&self, other: &Index) -> bool {
        self.schema == other.schema && self.switches == other.switches
    }

    /// [`Index::check_download_at`] with the clock of this computer.
    pub fn check_download(json: &str, current: &Index) -> Result<Download, DownloadError> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Self::check_download_at(json, current, now)
    }

    /// Checks a downloaded `index.json` against the one in use (`current`, the embedded or cached list) at `now`
    /// (Unix seconds): the size limit, the schema, the header, that it is newer, and that it is not dated more
    /// than [`MAX_CLOCK_AHEAD`] ahead of `now` (a far future date would keep every real update out). Entries are
    /// checked one by one: a bad or repeated entry is left out and reported in [`Download::dropped`], the rest
    /// stay. A list left with no entry while `current` has some is refused.
    pub fn check_download_at(
        json: &str,
        current: &Index,
        now: u64,
    ) -> Result<Download, DownloadError> {
        check_size(json)?;
        check_schema(json)?;
        #[derive(Deserialize)]
        struct Raw {
            generated: String,
            commit: String,
            switches: Vec<serde_json::Value>,
        }
        let raw: Raw = serde_json::from_str(json).map_err(IndexError::from)?;
        check_header(&raw.generated, &raw.commit)?;
        // The format is fixed-width UTC, so text order is time order.
        if raw.generated <= current.generated {
            return Err(DownloadError::NotNewer {
                online: raw.generated,
                current: current.generated.clone(),
            });
        }
        if unix_secs(&raw.generated).is_none_or(|t| t > now.saturating_add(MAX_CLOCK_AHEAD)) {
            return Err(DownloadError::FromTheFuture {
                online: raw.generated,
            });
        }
        if raw.switches.len() > MAX_INDEX_ENTRIES {
            return Err(IndexError::TooManyEntries(raw.switches.len()).into());
        }
        let (mut kept, mut dropped, mut seen) = (Vec::new(), Vec::new(), BTreeSet::new());
        for value in raw.switches {
            let id = value
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("?")
                .chars()
                .take(64)
                .collect::<String>();
            let entry = serde_json::from_value::<IndexEntry>(value)
                .map_err(|e| EntryError::Shape(e.to_string()))
                .and_then(|e| e.check().map(|()| e));
            match entry {
                Ok(e) if seen.insert(e.id.clone()) => kept.push(e),
                Ok(_) => dropped.push((id, EntryError::Shape("listed twice".into()))),
                Err(problem) => dropped.push((id, problem)),
            }
        }
        if kept.is_empty() && !current.switches.is_empty() {
            return Err(DownloadError::NothingUsable(dropped.len()));
        }
        let index = Index::new(raw.generated, raw.commit, kept);
        Ok(Download { index, dropped })
    }
}

fn check_size(json: &str) -> Result<(), IndexError> {
    if json.len() > INDEX_LIMIT {
        return Err(IndexError::TooLarge {
            size: json.len(),
            limit: INDEX_LIMIT,
        });
    }
    Ok(())
}

/// Reads only the schema first: a newer index whose other fields changed shape is `UnknownSchema`, not a parse error.
fn check_schema(json: &str) -> Result<(), IndexError> {
    let found = schema_of(json)?;
    if found != INDEX_SCHEMA {
        return Err(IndexError::UnknownSchema { found });
    }
    Ok(())
}

fn check_header(generated: &str, commit: &str) -> Result<(), IndexError> {
    if !valid_timestamp(generated) {
        return Err(IndexError::Generated);
    }
    if !is_lower_hex(commit, 40) {
        return Err(IndexError::Commit);
    }
    Ok(())
}

impl IndexEntry {
    /// The entry for a switch file, as CI writes it. The file is validated first, so the result passes
    /// [`IndexEntry::check`].
    pub fn from_file(file: &SwitchFile) -> Result<Self, SwitchError> {
        file.validate()?;
        let s = file.summary();
        Ok(Self {
            id: file.id.clone(),
            name: file.name.clone(),
            maker: file.maker.clone(),
            housing: file.housing.clone(),
            wootility: file.wootility.clone(),
            gains: s.gains,
            status: s.status,
            n: s.n,
        })
    }

    /// Format and limit checks of every field; the first problem is returned.
    pub fn check(&self) -> Result<(), EntryError> {
        if !valid_switch_id(&self.id) || is_reserved_maker(&self.id) {
            return Err(EntryError::Id);
        }
        let wootility = self.wootility.as_deref().map(|w| ("`wootility`", w, 1));
        let texts = [
            ("`name`", &*self.name, 1),
            ("`maker`", &*self.maker, 1),
            ("`housing`", &*self.housing, 0),
        ];
        for (field, text, min) in texts.into_iter().chain(wootility) {
            if !valid_text(text, min, MAX_TEXT) {
                return Err(EntryError::Text { field, min });
            }
        }
        let measured = self.status != Status::Unmeasured;
        match self.gains {
            Some(g) if measured && check_gains(g).is_ok() => {}
            None if !measured => {}
            _ => return Err(EntryError::Gains),
        }
        if measured != (1..=MAX_CALIBRATIONS).contains(&self.n) || (!measured && self.n != 0) {
            return Err(EntryError::Count);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::switches::{Calibration, How, SWITCH_SCHEMA};

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
    /// 2026-12-22T00:00:00Z: the clock of the download tests.
    const NOW: u64 = 1_797_897_600;

    fn file(id: &str, calibrations: Vec<Calibration>) -> SwitchFile {
        SwitchFile {
            schema: SWITCH_SCHEMA,
            id: id.into(),
            name: "Magnetic Jade".into(),
            maker: "Gateron".into(),
            housing: "PC top, nylon bottom (turquoise)".into(),
            wootility: Some("Gateron Jade".into()),
            calibrations,
        }
    }

    fn cal(author: &str, gains: Gains) -> Calibration {
        Calibration {
            author: author.into(),
            gains,
            how: How::Eye3x3,
            instrument: None,
            board: "wooting/60he-ansi".into(),
            date: "2026-12-21".into(),
        }
    }

    fn entry(id: &str) -> IndexEntry {
        IndexEntry::from_file(&file(id, vec![cal("a", [1.0, 0.78, 0.76])])).unwrap()
    }

    fn index(generated: &str, entries: Vec<IndexEntry>) -> Index {
        Index::new(generated.into(), COMMIT.into(), entries)
    }

    fn download(json: &str, current: &Index) -> Result<Download, DownloadError> {
        Index::check_download_at(json, current, NOW)
    }

    #[test]
    fn an_entry_carries_the_median_status_and_count() {
        let unmeasured = IndexEntry::from_file(&file("gateron/magnetic-jade", vec![])).unwrap();
        assert_eq!(
            (unmeasured.gains, unmeasured.status, unmeasured.n),
            (None, Status::Unmeasured, 0)
        );
        unmeasured.check().unwrap();

        let two = IndexEntry::from_file(&file(
            "gateron/magnetic-jade",
            vec![cal("a", [1.0, 0.78, 0.76]), cal("b", [1.0, 0.74, 0.74])],
        ))
        .unwrap();
        assert_eq!((two.status, two.n), (Status::Verified, 2));
        let g = two.gains.unwrap();
        assert!(
            (g[1] - 0.76).abs() < 1e-6 && (g[2] - 0.75).abs() < 1e-6,
            "{g:?}"
        );
        two.check().unwrap();

        let mut bad = file("gateron/magnetic-jade", vec![]);
        bad.id = "nope".into();
        assert_eq!(IndexEntry::from_file(&bad), Err(SwitchError::Id));
    }

    #[test]
    fn json_shape_has_null_gains_for_an_unmeasured_switch() {
        let idx = index(
            "2026-12-20T10:12:00Z",
            vec![IndexEntry::from_file(&file("gateron/magnetic-jade", vec![])).unwrap()],
        );
        let json = idx.to_json().unwrap();
        assert!(
            json.contains("\"gains\": null") && json.contains("\"status\": \"unmeasured\""),
            "{json}"
        );
        assert_eq!(Index::parse(&json).unwrap(), idx);
    }

    #[test]
    fn entries_are_sorted_and_same_switches_ignores_the_header() {
        let a = index(
            "2026-12-20T10:12:00Z",
            vec![entry("lekker/v2"), entry("gateron/jade")],
        );
        assert_eq!(a.switches[0].id, "gateron/jade");
        let b = index(
            "2026-12-21T00:00:00Z",
            vec![entry("gateron/jade"), entry("lekker/v2")],
        );
        assert!(a.same_switches(&b));
        let c = index("2026-12-21T00:00:00Z", vec![entry("gateron/jade")]);
        assert!(!a.same_switches(&c));
        assert_eq!(a.find("lekker/v2").unwrap().id, "lekker/v2");
        assert!(a.find("nope/nope").is_none());
    }

    #[test]
    fn entry_check_names_the_problem() {
        let ok = entry("gateron/magnetic-jade");
        let with = |f: fn(&mut IndexEntry)| {
            let mut e = ok.clone();
            f(&mut e);
            e.check()
        };
        assert_eq!(with(|e| e.id = "Gateron".into()), Err(EntryError::Id));
        assert!(matches!(
            with(|e| e.name = String::new()),
            Err(EntryError::Text {
                field: "`name`",
                ..
            })
        ));
        assert!(matches!(
            with(|e| e.housing = "x".repeat(65)),
            Err(EntryError::Text {
                field: "`housing`",
                ..
            })
        ));
        assert!(matches!(
            with(|e| e.wootility = Some("a\nb".into())),
            Err(EntryError::Text { .. })
        ));
        assert_eq!(
            with(|e| e.gains = None),
            Err(EntryError::Gains),
            "measured needs gains"
        );
        assert_eq!(
            with(|e| e.gains = Some([0.9, 0.8, 0.7])),
            Err(EntryError::Gains)
        );
        assert_eq!(
            with(|e| e.gains = Some([1.0, f32::NAN, 0.7])),
            Err(EntryError::Gains)
        );
        assert_eq!(with(|e| e.n = 0), Err(EntryError::Count));
        assert_eq!(with(|e| e.n = MAX_CALIBRATIONS + 1), Err(EntryError::Count));
        assert_eq!(
            with(|e| e.status = Status::Unmeasured),
            Err(EntryError::Gains),
            "unmeasured has no gains"
        );
        assert_eq!(
            with(|e| {
                e.status = Status::Unmeasured;
                e.gains = None;
            }),
            Err(EntryError::Count),
            "unmeasured has no calibrations"
        );
    }

    #[test]
    fn parse_refuses_a_bad_index_whole() {
        let good = index("2026-12-20T10:12:00Z", vec![entry("gateron/jade")]);
        let json = good.to_json().unwrap();
        assert_eq!(Index::parse(&json).unwrap(), good);

        let big = format!("{}{}", " ".repeat(INDEX_LIMIT), json);
        assert!(matches!(
            Index::parse(&big),
            Err(IndexError::TooLarge { .. })
        ));
        assert!(matches!(
            Index::parse(&json.replace("\"schema\": 1", "\"schema\": 2")),
            Err(IndexError::UnknownSchema { found: 2 })
        ));
        assert!(matches!(
            Index::parse(r#"{"schema": 2, "switches": "changed"}"#),
            Err(IndexError::UnknownSchema { found: 2 })
        ));
        assert!(matches!(Index::parse("{"), Err(IndexError::Json(_))));
        assert!(matches!(
            Index::parse(&json.replace("2026-12-20T10:12:00Z", "yesterday")),
            Err(IndexError::Generated)
        ));
        assert!(matches!(
            Index::parse(&json.replace(COMMIT, "main")),
            Err(IndexError::Commit)
        ));
        assert!(matches!(
            Index::parse(&json.replace("\"n\": 1", "\"n\": 0")),
            Err(IndexError::Entry { .. })
        ));
        let twice = index("2026-12-20T10:12:00Z", vec![entry("a/b"), entry("a/b")]);
        assert!(matches!(twice.validate(), Err(IndexError::DuplicateId(id)) if id == "a/b"));
    }

    #[test]
    fn the_maker_yours_is_reserved_for_files_on_the_users_computer() {
        let mut yours = entry("gateron/magnetic-jade");
        yours.id = "yours/magnetic-jade".into();
        assert_eq!(yours.check(), Err(EntryError::Id));
        let list = index("2026-12-20T10:12:00Z", vec![yours]);
        assert!(matches!(
            list.validate(),
            Err(IndexError::Entry {
                problem: EntryError::Id,
                ..
            })
        ));
        // Only the maker is reserved.
        entry("gateron/yours").check().unwrap();
        // A download drops it and keeps the rest.
        let embedded = index("2026-12-20T10:12:00Z", vec![entry("gateron/jade")]);
        let mut sneaky = entry("lekker/v2");
        sneaky.id = "yours/v2".into();
        let json = serde_json::json!({
            "schema": 1, "generated": "2026-12-22T08:00:00Z", "commit": COMMIT,
            "switches": [sneaky, entry("lekker/v2")],
        })
        .to_string();
        let d = Index::check_download_at(&json, &embedded, NOW).unwrap();
        assert_eq!(d.index.switches.len(), 1);
        assert_eq!(d.dropped, [("yours/v2".into(), EntryError::Id)]);
    }

    #[test]
    fn a_list_too_big_for_the_app_is_not_written() {
        let mut big = entry("gateron/jade");
        big.housing = "x".repeat(64);
        let many = (0..MAX_INDEX_ENTRIES)
            .map(|i| {
                let mut e = big.clone();
                e.id = format!("gateron/jade-{i}");
                e
            })
            .collect();
        let idx = index("2026-12-20T10:12:00Z", many);
        idx.validate().unwrap();
        // Over the limit when written, so a file the app would refuse never reaches `main`.
        assert!(matches!(idx.to_json(), Err(IndexError::TooLarge { .. })));
        let small = index("2026-12-20T10:12:00Z", vec![entry("gateron/jade")]);
        assert!(small.to_json().unwrap().len() < INDEX_LIMIT);
    }

    #[test]
    fn a_download_drops_bad_entries_and_keeps_the_rest() {
        let embedded = index("2026-12-20T10:12:00Z", vec![entry("gateron/jade")]);
        let good = entry("lekker/v2");
        let mut bad_gains = entry("tikken/x");
        bad_gains.gains = Some([0.5, 0.5, 0.5]);
        let json = serde_json::json!({
            "schema": 1,
            "generated": "2026-12-22T08:00:00Z",
            "commit": COMMIT,
            "switches": [
                good,
                bad_gains,
                { "id": "ttc/kom", "name": 5 },
                { "no": "id" },
                good,
                entry("a/b"),
            ],
        })
        .to_string();
        let d = download(&json, &embedded).unwrap();
        let ids: Vec<_> = d.index.switches.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["a/b", "lekker/v2"]);
        assert_eq!(d.index.generated, "2026-12-22T08:00:00Z");
        assert_eq!(d.dropped.len(), 4);
        assert_eq!(d.dropped[0], ("tikken/x".into(), EntryError::Gains));
        assert!(matches!(&d.dropped[1], (id, EntryError::Shape(_)) if id == "ttc/kom"));
        assert!(matches!(&d.dropped[2], (id, EntryError::Shape(_)) if id == "?"));
        assert!(
            matches!(&d.dropped[3], (id, EntryError::Shape(m)) if id == "lekker/v2" && m == "listed twice")
        );
        d.index.validate().unwrap();
    }

    #[test]
    fn a_download_is_used_only_when_valid_and_newer() {
        let embedded = index("2026-12-20T10:12:00Z", vec![entry("gateron/jade")]);
        let make = |generated: &str| {
            index(generated, vec![entry("gateron/jade")])
                .to_json()
                .unwrap()
        };

        for same_or_older in ["2026-12-20T10:12:00Z", "2026-12-19T10:12:00Z"] {
            assert!(matches!(
                download(&make(same_or_older), &embedded),
                Err(DownloadError::NotNewer { .. })
            ));
        }
        download(&make("2026-12-20T10:12:01Z"), &embedded).unwrap();

        let newer = make("2026-12-21T00:00:00Z");
        let big = format!("{newer}{}", " ".repeat(INDEX_LIMIT));
        assert!(matches!(
            download(&big, &embedded),
            Err(DownloadError::Index(IndexError::TooLarge { .. }))
        ));
        assert!(matches!(
            download(&newer.replace("\"schema\": 1", "\"schema\": 2"), &embedded),
            Err(DownloadError::Index(IndexError::UnknownSchema { found: 2 }))
        ));
        assert!(matches!(
            download("{", &embedded),
            Err(DownloadError::Index(IndexError::Json(_)))
        ));
        assert!(matches!(
            download(
                r#"{"schema":1,"generated":"2026-12-21T00:00:00Z","commit":"x","switches":[]}"#,
                &embedded
            ),
            Err(DownloadError::Index(IndexError::Commit))
        ));
        assert!(matches!(
            download(
                r#"{"schema":1,"generated":"2026-12-21T00:00:00Z","commit":"0123456789abcdef0123456789abcdef01234567","switches":"x"}"#,
                &embedded
            ),
            Err(DownloadError::Index(IndexError::Json(_)))
        ));
    }

    #[test]
    fn a_download_dated_far_ahead_is_refused_so_it_cannot_block_later_ones() {
        assert_eq!(unix_secs("2026-12-22T00:00:00Z"), Some(NOW));
        let embedded = index("2026-12-20T10:12:00Z", vec![entry("gateron/jade")]);
        let make = |generated: &str| {
            index(generated, vec![entry("gateron/jade")])
                .to_json()
                .unwrap()
        };
        // Up to a day ahead is clock skew.
        download(&make("2026-12-23T00:00:00Z"), &embedded).unwrap();
        for ahead in ["2026-12-23T00:00:01Z", "9999-12-31T23:59:59Z"] {
            assert!(
                matches!(
                    download(&make(ahead), &embedded),
                    Err(DownloadError::FromTheFuture { .. })
                ),
                "{ahead}"
            );
        }
        // The same download passes once the clock has caught up.
        Index::check_download_at(&make("2026-12-23T00:00:01Z"), &embedded, NOW + 2).unwrap();
    }

    #[test]
    fn a_download_with_no_usable_entry_does_not_replace_a_list_that_has_some() {
        let embedded = index("2026-12-20T10:12:00Z", vec![entry("gateron/jade")]);
        let mut bad = entry("lekker/v2");
        bad.gains = Some([0.5, 0.5, 0.5]);
        let json = |entries: &[IndexEntry]| {
            serde_json::json!({
                "schema": 1, "generated": "2026-12-21T00:00:00Z", "commit": COMMIT,
                "switches": entries,
            })
            .to_string()
        };
        assert!(matches!(
            download(&json(&[bad.clone()]), &embedded),
            Err(DownloadError::NothingUsable(1))
        ));
        assert!(matches!(
            download(&json(&[]), &embedded),
            Err(DownloadError::NothingUsable(0))
        ));
        // Nothing to lose when the list in use is empty too.
        let empty = index("2026-12-20T10:12:00Z", vec![]);
        assert!(
            download(&json(&[]), &empty)
                .unwrap()
                .index
                .switches
                .is_empty()
        );
        // One good entry among bad ones is enough.
        let d = download(&json(&[bad, entry("lekker/v2")]), &embedded).unwrap();
        assert_eq!(d.index.switches.len(), 1);
    }
}
