//! What the picker lists: the built-in switches and the user's own, searched and grouped by maker.

use led_core::{
    switch_index::{Index, IndexEntry},
    switches::{Gains, Status, SwitchFile},
};

use super::assign::{NONE_ID, NONE_NAME};

/// One switch the picker can give a board or a key.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub maker: String,
    pub housing: String,
    /// The name in Wootility's Switch Selector, searched too.
    pub wootility: Option<String>,
    /// `None` exactly when unmeasured: such a switch is stored with neutral gains until it is calibrated.
    pub gains: Option<Gains>,
    pub status: Status,
    /// A file of the user's own (`yours/<slug>`).
    pub yours: bool,
}

impl Entry {
    pub fn from_index(e: &IndexEntry) -> Self {
        Self {
            id: e.id.clone(),
            name: e.name.clone(),
            maker: e.maker.clone(),
            housing: e.housing.clone(),
            wootility: e.wootility.clone(),
            gains: e.gains,
            status: e.status,
            yours: false,
        }
    }

    /// The published values of a file of Yours: the median of its calibrations and the status rule.
    pub fn from_file(f: &SwitchFile) -> Self {
        let summary = f.summary();
        Self {
            id: f.id.clone(),
            name: f.name.clone(),
            maker: f.maker.clone(),
            housing: f.housing.clone(),
            wootility: f.wootility.clone(),
            gains: summary.gains,
            status: summary.status,
            yours: true,
        }
    }

    fn matches(&self, terms: &[String]) -> bool {
        let hay = format!(
            "{} {} {} {}",
            self.name,
            self.maker,
            self.housing,
            self.wootility.as_deref().unwrap_or("")
        )
        .to_lowercase();
        terms.iter().all(|t| hay.contains(t.as_str()))
    }
}

/// The built-in list plus Yours.
#[derive(Debug, Clone, Default)]
pub struct Lists {
    pub builtin: Vec<Entry>,
    pub yours: Vec<Entry>,
    /// Files of Yours that could not be read, by file name.
    pub broken: Vec<String>,
    /// UTC time of the list in use, `2026-12-20T10:12:00Z`.
    pub generated: String,
    /// The list in use came from the network (fetched or cached), not from the app.
    pub online: bool,
    /// The last fetch failed and no online list is in use.
    pub unavailable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// A group name: "Yours", the maker.
    Header,
    /// "No correction".
    None,
    Item,
    /// A line of help, not pickable.
    Note,
}

/// One row of the picker. `id` is empty for [`RowKind::None`].
#[derive(Debug, Clone, PartialEq)]
pub struct PickRow {
    pub kind: RowKind,
    pub id: String,
    pub title: String,
    pub detail: String,
    pub status: Option<Status>,
    pub current: bool,
}

impl PickRow {
    pub fn selectable(&self) -> bool {
        matches!(self.kind, RowKind::None | RowKind::Item)
    }

    fn header(title: &str) -> Self {
        Self::plain(RowKind::Header, title)
    }

    fn note(text: &str) -> Self {
        Self::plain(RowKind::Note, text)
    }

    fn plain(kind: RowKind, title: &str) -> Self {
        Self {
            kind,
            id: String::new(),
            title: title.into(),
            detail: String::new(),
            status: None,
            current: false,
        }
    }
}

impl Lists {
    pub fn new(index: &Index) -> Self {
        let mut lists = Self::default();
        lists.use_index(index, false);
        lists
    }

    /// Lists the switches of `index` (`online`: it came from the network).
    pub fn use_index(&mut self, index: &Index, online: bool) {
        self.builtin = index.switches.iter().map(Entry::from_index).collect();
        self.generated = index.generated.clone();
        self.online = online;
        if online {
            self.unavailable = false;
        }
    }

    pub fn find(&self, id: &str) -> Option<&Entry> {
        self.yours.iter().chain(&self.builtin).find(|e| e.id == id)
    }

    /// The footer of the picker: the age of the list in use, or that the online list could not be had.
    pub fn age_text(&self) -> String {
        if self.unavailable {
            return "Online list not loaded. This is the app's own.".into();
        }
        let kind = if self.online { "Online" } else { "Built-in" };
        match self.generated.get(..10) {
            Some(day) => format!("{kind} list of {day}"),
            None => format!("{kind} list"),
        }
    }

    /// The picker rows for `query` (words that must all appear in name, maker, housing or Wootility name).
    /// `current` is the id in use, empty for none. Groups: "No correction", Yours, one per maker (by name).
    pub fn rows(&self, query: &str, current: &str) -> Vec<PickRow> {
        let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        let item = |e: &Entry| PickRow {
            kind: RowKind::Item,
            id: e.id.clone(),
            title: e.name.clone(),
            detail: if e.yours {
                format!("Yours · {}", e.housing)
            } else {
                e.housing.clone()
            },
            status: Some(e.status),
            current: e.id == current,
        };
        let mut rows = Vec::new();

        let none = terms.iter().all(|t| "no correction".contains(t.as_str()));
        if none {
            rows.push(PickRow {
                kind: RowKind::None,
                id: String::new(),
                title: NONE_NAME.into(),
                detail: "Colours are sent as they are".into(),
                status: None,
                current: current.is_empty() || current == NONE_ID,
            });
        }

        let mut yours: Vec<&Entry> = self.yours.iter().filter(|e| e.matches(&terms)).collect();
        yours.sort_by_key(|e| (e.name.to_lowercase(), e.id.clone()));
        if terms.is_empty() || !yours.is_empty() {
            rows.push(PickRow::header("Yours"));
            if yours.is_empty() && self.broken.is_empty() {
                rows.push(PickRow::note("Switches you calibrate appear here."));
            }
            rows.extend(yours.into_iter().map(item));
            if terms.is_empty() && !self.broken.is_empty() {
                rows.push(PickRow::note(&broken_text(&self.broken)));
            }
        }

        let mut shown: Vec<&Entry> = self.builtin.iter().filter(|e| e.matches(&terms)).collect();
        shown.sort_by_key(|e| (e.maker.to_lowercase(), e.name.to_lowercase(), e.id.clone()));
        // Grouped as they are sorted: a maker written two ways has one heading.
        let mut maker: Option<String> = None;
        for e in &shown {
            let of = e.maker.to_lowercase();
            if maker.as_ref() != Some(&of) {
                maker = Some(of);
                rows.push(PickRow::header(&e.maker));
            }
            rows.push(item(e));
        }

        if !terms.is_empty() && rows.iter().all(|r| !r.selectable()) {
            rows.push(PickRow::note("No switch with that name."));
        }
        rows
    }
}

fn broken_text(broken: &[String]) -> String {
    match broken {
        [one] => format!("{one} could not be read and is left out."),
        many => format!("{} files could not be read and are left out.", many.len()),
    }
}

/// The next row the highlight moves to from `from` (`dir` -1 up, 1 down): selectable rows only, no wrap.
pub fn step_highlight(rows: &[PickRow], from: Option<usize>, dir: i32) -> Option<usize> {
    let selectable = |i: &usize| rows[*i].selectable();
    match (from, dir) {
        (None, _) => (0..rows.len()).find(selectable),
        (Some(i), d) if d < 0 => (0..i).rev().find(selectable).or(Some(i)),
        (Some(i), _) => (i + 1..rows.len()).find(selectable).or(Some(i)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(id: &str, name: &str, maker: &str, housing: &str, status: Status) -> Entry {
        Entry {
            id: id.into(),
            name: name.into(),
            maker: maker.into(),
            housing: housing.into(),
            wootility: None,
            gains: (status != Status::Unmeasured).then_some([1.0, 0.8, 0.8]),
            status,
            yours: id.starts_with("yours/"),
        }
    }

    fn lists() -> Lists {
        Lists {
            builtin: vec![
                e(
                    "wooting/lekker",
                    "Lekker",
                    "Wooting",
                    "clear",
                    Status::Verified,
                ),
                e(
                    "gateron/jade-pro",
                    "Jade Pro",
                    "Gateron",
                    "PA66",
                    Status::Unmeasured,
                ),
                e(
                    "gateron/jade",
                    "Jade",
                    "Gateron",
                    "nylon",
                    Status::Unverified,
                ),
            ],
            generated: "2026-12-20T10:12:00Z".into(),
            ..Lists::default()
        }
    }

    fn titles(rows: &[PickRow]) -> Vec<String> {
        rows.iter().map(|r| r.title.clone()).collect()
    }

    #[test]
    fn groups_are_none_yours_then_makers_sorted() {
        let rows = lists().rows("", "gateron/jade");
        assert_eq!(
            titles(&rows),
            [
                "No correction",
                "Yours",
                "Switches you calibrate appear here.",
                "Gateron",
                "Jade",
                "Jade Pro",
                "Wooting",
                "Lekker"
            ]
        );
        let kinds: Vec<_> = rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds[0], RowKind::None);
        assert_eq!(kinds[2], RowKind::Note);
        let jade = rows.iter().find(|r| r.id == "gateron/jade").unwrap();
        assert!(jade.current);
        assert_eq!(jade.status, Some(Status::Unverified));
        assert_eq!(rows.iter().filter(|r| r.current).count(), 1);
    }

    #[test]
    fn a_maker_written_two_ways_has_one_heading() {
        let mut lists = lists();
        let loud = e("gateron/x", "A", "GATERON", "nylon", Status::Verified);
        lists.builtin.push(loud);
        let rows = lists.rows("", "");
        let headers = rows.iter().filter(|r| r.title.to_lowercase() == "gateron");
        assert_eq!(headers.count(), 1);
    }

    #[test]
    fn no_current_id_marks_none() {
        assert!(lists().rows("", "")[0].current);
        assert!(lists().rows("", NONE_ID)[0].current);
    }

    #[test]
    fn search_matches_every_word_in_any_text_and_hides_empty_groups() {
        let l = lists();
        assert_eq!(titles(&l.rows("pro gat", "")), ["Gateron", "Jade Pro"]);
        assert_eq!(titles(&l.rows("NYLON", "")), ["Gateron", "Jade"]);
        // The "No correction" row answers its own words.
        assert_eq!(titles(&l.rows("no corr", ""))[0], "No correction");
        assert_eq!(titles(&l.rows("zzz", "")), ["No switch with that name."]);
        let mut with_wootility = lists();
        with_wootility.builtin[2].wootility = Some("Gateron Jade (Wootility)".into());
        assert_eq!(
            titles(&with_wootility.rows("wootility", "")),
            ["Gateron", "Jade"]
        );
    }

    #[test]
    fn yours_are_listed_first_marked_and_found_by_search() {
        let mut l = lists();
        l.yours = vec![e(
            "yours/my-reds",
            "My reds",
            "Cherry",
            "red",
            Status::Unverified,
        )];
        let rows = l.rows("", "");
        assert_eq!(titles(&rows)[1..3], ["Yours", "My reds"]);
        assert_eq!(rows[2].detail, "Yours · red");
        assert_eq!(titles(&l.rows("reds", "")), ["Yours", "My reds"]);
        assert_eq!(l.find("yours/my-reds").unwrap().name, "My reds");
        assert_eq!(l.find("gateron/jade").unwrap().name, "Jade");
        assert!(l.find("nope/nope").is_none());
    }

    #[test]
    fn unreadable_files_of_yours_are_said_once() {
        let mut l = lists();
        l.broken = vec!["a.json".into()];
        let rows = l.rows("", "");
        assert_eq!(rows[2].title, "a.json could not be read and is left out.");
        l.broken.push("b.json".into());
        assert_eq!(
            l.rows("", "")[2].title,
            "2 files could not be read and are left out."
        );
        // A search is about switches, not about files.
        assert!(l.rows("jade", "").iter().all(|r| !r.title.contains("read")));
    }

    #[test]
    fn highlight_skips_headers_and_stops_at_the_ends() {
        let rows = lists().rows("", "");
        let first = step_highlight(&rows, None, 1).unwrap();
        assert_eq!(rows[first].kind, RowKind::None);
        let next = step_highlight(&rows, Some(first), 1).unwrap();
        assert_eq!(rows[next].title, "Jade");
        assert_eq!(step_highlight(&rows, Some(first), -1), Some(first));
        let last = rows.len() - 1;
        assert_eq!(step_highlight(&rows, Some(last), 1), Some(last));
        assert_eq!(step_highlight(&[], None, 1), None);
    }

    #[test]
    fn the_age_text_names_the_day() {
        assert_eq!(lists().age_text(), "Built-in list of 2026-12-20");
        assert_eq!(Lists::default().age_text(), "Built-in list");
        let mut l = lists();
        l.online = true;
        assert_eq!(l.age_text(), "Online list of 2026-12-20");
        l.online = false;
        l.unavailable = true;
        assert_eq!(
            l.age_text(),
            "Online list not loaded. This is the app's own."
        );
    }
}
