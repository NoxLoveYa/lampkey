//! `switches/<maker>/<slug>.json` (`docs/SWITCHES.md` §4.1): one switch with the calibrations people
//! measured. CI derives the published gains and the status from them ([`SwitchFile::summary`]).

use serde::{Deserialize, Serialize};

use super::{
    SwitchError,
    gains::{Gains, check_gains, median},
};
use crate::{
    index_file::schema_of,
    text::{self, valid_text},
};

/// `schema` of a switch file. A newer file is refused ([`SwitchError::UnknownSchema`]).
pub const SWITCH_SCHEMA: u32 = 1;
/// Largest switch file, checked before parsing.
pub const SWITCH_FILE_LIMIT: usize = 8 * 1024;
pub const MAX_CALIBRATIONS: usize = 32;
/// Longest name, maker, housing, author and the other free texts.
pub const MAX_TEXT: usize = 64;
/// Two calibrations agree when no channel differs by more than this.
pub const AGREE: f32 = 0.08;
/// A meter reading counts as this many calibrations by eye in the published gains.
const METER_WEIGHT: usize = 3;
const MAX_ID_PART: usize = 48;
/// Makers no file under `switches/` may use: `yours/<slug>` is the id of a file on the user's computer.
pub const RESERVED_MAKERS: [&str; 1] = ["yours"];

/// How a calibration was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum How {
    /// The 3 x 3 grid of whites on the keyboard.
    #[serde(rename = "eye-3x3")]
    Eye3x3,
    /// The sliders only.
    #[serde(rename = "eye-manual")]
    EyeManual,
    /// A colorimeter or spectrometer; the file names it in `instrument`.
    #[serde(rename = "meter")]
    Meter,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calibration {
    /// Who measured. May be empty (anonymous); two empty authors count as one author.
    pub author: String,
    pub gains: Gains,
    pub how: How,
    /// Required for [`How::Meter`], absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument: Option<String>,
    /// Layout id of the board it was measured on, e.g. `wooting/60he-ansi`.
    pub board: String,
    /// `2026-12-21`.
    pub date: String,
}

/// One switch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SwitchFile {
    pub schema: u32,
    /// `<maker>/<slug>`, equal to the path under `switches/`; `yours/<slug>` for a user's own file.
    pub id: String,
    pub name: String,
    /// Display name of the maker.
    pub maker: String,
    pub housing: String,
    /// The name in Wootility's Switch Selector, so reading the selector later is a lookup.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wootility: Option<String>,
    pub calibrations: Vec<Calibration>,
}

/// How much a published value can be trusted (`docs/SWITCHES.md` §4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// No calibration: no gains.
    Unmeasured,
    /// One calibration, or several that disagree.
    Unverified,
    /// A meter calibration, or two authors whose gains agree within [`AGREE`].
    Verified,
}

/// What the index publishes for a file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    /// Median of the calibrations, a meter reading counted [`METER_WEIGHT`] times, renormalised. `None` when unmeasured.
    pub gains: Option<Gains>,
    pub status: Status,
    /// Number of calibrations.
    pub n: usize,
}

/// `maker/slug`, both `[a-z0-9-]{1,48}`.
pub fn valid_switch_id(id: &str) -> bool {
    id.split_once('/')
        .is_some_and(|(maker, slug)| valid_part(maker) && valid_part(slug))
}

/// True when the maker of `id` is one of [`RESERVED_MAKERS`].
pub fn is_reserved_maker(id: &str) -> bool {
    id.split_once('/')
        .is_some_and(|(maker, _)| RESERVED_MAKERS.contains(&maker))
}

fn valid_part(s: &str) -> bool {
    (1..=MAX_ID_PART).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A file name part for `name` ([`text::slug`], cut to 48). Never empty (`switch`). For the id of a user's own
/// file: `yours/<slug>`.
pub fn slugify(name: &str) -> String {
    let slug = text::slug(name, MAX_ID_PART);
    if slug.is_empty() {
        "switch".into()
    } else {
        slug
    }
}

impl Calibration {
    pub fn validate(&self) -> Result<(), SwitchError> {
        check_gains(self.gains)?;
        if !valid_text(&self.author, 0, MAX_TEXT) {
            return Err(SwitchError::Text {
                field: "`author`",
                min: 0,
            });
        }
        match (&self.how, &self.instrument) {
            (How::Meter, Some(i)) if valid_text(i, 1, MAX_TEXT) => {}
            (How::Meter, _) | (_, Some(_)) => return Err(SwitchError::Instrument),
            _ => {}
        }
        if !valid_board(&self.board) {
            return Err(SwitchError::Board);
        }
        if !valid_date(&self.date) {
            return Err(SwitchError::Date);
        }
        Ok(())
    }
}

/// Layout ids: `wooting/60he-ansi`, `generic-6x21`.
fn valid_board(board: &str) -> bool {
    (1..=MAX_TEXT).contains(&board.len())
        && board.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'/' | b'_')
        })
}

/// `YYYY-MM-DD` with a plausible month and day (not a calendar: CI is no place for leap years).
fn valid_date(date: &str) -> bool {
    let b = date.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let digits = |r: std::ops::Range<usize>| -> Option<u32> {
        let s = date.get(r)?;
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse().ok())?
    };
    matches!(
        (digits(0..4), digits(5..7), digits(8..10)),
        (Some(y), Some(m), Some(d)) if y >= 2000 && (1..=12).contains(&m) && (1..=31).contains(&d)
    )
}

impl SwitchFile {
    /// Reads a switch file: size limit, schema (a newer file is [`SwitchError::UnknownSchema`]), parse, [`SwitchFile::validate`].
    pub fn parse(json: &str) -> Result<Self, SwitchError> {
        if json.len() > SWITCH_FILE_LIMIT {
            return Err(SwitchError::TooLarge {
                size: json.len(),
                limit: SWITCH_FILE_LIMIT,
            });
        }
        let found = schema_of(json)?;
        if found != SWITCH_SCHEMA {
            return Err(SwitchError::UnknownSchema { found });
        }
        let file: SwitchFile = serde_json::from_str(json)?;
        file.validate()?;
        Ok(file)
    }

    /// Pretty JSON, after [`SwitchFile::validate`] and the size limit, so a written file always reads back.
    pub fn to_json(&self) -> Result<String, SwitchError> {
        self.validate()?;
        let json = serde_json::to_string_pretty(self)?;
        if json.len() > SWITCH_FILE_LIMIT {
            return Err(SwitchError::TooLarge {
                size: json.len(),
                limit: SWITCH_FILE_LIMIT,
            });
        }
        Ok(json)
    }

    /// Schema, id, texts and every calibration. The first problem is returned.
    pub fn validate(&self) -> Result<(), SwitchError> {
        if self.schema != SWITCH_SCHEMA {
            return Err(SwitchError::UnknownSchema { found: self.schema });
        }
        if !valid_switch_id(&self.id) {
            return Err(SwitchError::Id);
        }
        let wootility = self.wootility.as_deref().map(|w| ("`wootility`", w, 1));
        let texts = [
            ("`name`", &*self.name, 1),
            ("`maker`", &*self.maker, 1),
            ("`housing`", &*self.housing, 0),
        ];
        for (field, text, min) in texts.into_iter().chain(wootility) {
            if !valid_text(text, min, MAX_TEXT) {
                return Err(SwitchError::Text { field, min });
            }
        }
        if self.calibrations.len() > MAX_CALIBRATIONS {
            return Err(SwitchError::TooManyCalibrations);
        }
        self.calibrations.iter().try_for_each(Calibration::validate)
    }

    /// Published gains, status and calibration count.
    pub fn summary(&self) -> Summary {
        let list: Vec<Gains> = self
            .calibrations
            .iter()
            .flat_map(|c| {
                let weight = if c.how == How::Meter { METER_WEIGHT } else { 1 };
                std::iter::repeat_n(c.gains, weight)
            })
            .collect();
        Summary {
            gains: median(&list),
            status: status_of(&self.calibrations),
            n: self.calibrations.len(),
        }
    }
}

/// The status rule of `docs/SWITCHES.md` §4.1: none is unmeasured; a meter calibration, or two different
/// authors whose gains agree within [`AGREE`] on every channel, is verified; the rest is unverified.
/// Authors compare without case or outer spaces.
pub fn status_of(calibrations: &[Calibration]) -> Status {
    if calibrations.is_empty() {
        return Status::Unmeasured;
    }
    if calibrations.iter().any(|c| c.how == How::Meter) {
        return Status::Verified;
    }
    let author = |c: &Calibration| c.author.trim().to_lowercase();
    let agree = |a: &Calibration, b: &Calibration| {
        // A hair of slack: 0.08 is a decimal, the gains are f32.
        (0..3).all(|i| (a.gains[i] - b.gains[i]).abs() <= AGREE + 1e-5)
    };
    let verified = calibrations.iter().enumerate().any(|(i, a)| {
        calibrations[i + 1..]
            .iter()
            .any(|b| author(a) != author(b) && agree(a, b))
    });
    if verified {
        Status::Verified
    } else {
        Status::Unverified
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn file(calibrations: Vec<Calibration>) -> SwitchFile {
        SwitchFile {
            schema: SWITCH_SCHEMA,
            id: "gateron/magnetic-jade".into(),
            name: "Magnetic Jade".into(),
            maker: "Gateron".into(),
            housing: "PC top, nylon bottom (turquoise)".into(),
            wootility: Some("Gateron Jade".into()),
            calibrations,
        }
    }

    #[test]
    fn the_example_of_the_spec_parses() {
        let json = r#"{
          "schema": 1, "id": "gateron/magnetic-jade", "name": "Magnetic Jade", "maker": "Gateron",
          "housing": "PC top, nylon bottom (turquoise)", "wootility": "Gateron Jade",
          "calibrations": [
            { "author": "NoxLoveYa", "gains": [1.0, 0.78, 0.76], "how": "eye-3x3",
              "board": "wooting/60he-ansi", "date": "2026-12-21" }
          ]
        }"#;
        let f = SwitchFile::parse(json).unwrap();
        assert_eq!(f.calibrations[0].how, How::Eye3x3);
        assert_eq!(
            f.summary(),
            Summary {
                gains: Some([1.0, 0.78, 0.76]),
                status: Status::Unverified,
                n: 1
            }
        );
        assert_eq!(SwitchFile::parse(&f.to_json().unwrap()).unwrap(), f);
    }

    #[test]
    fn status_follows_the_rule() {
        assert_eq!(status_of(&[]), Status::Unmeasured);
        assert_eq!(
            file(vec![]).summary(),
            Summary {
                gains: None,
                status: Status::Unmeasured,
                n: 0
            }
        );

        let one = cal("a", [1.0, 0.7, 0.7]);
        assert_eq!(status_of(std::slice::from_ref(&one)), Status::Unverified);

        // Two authors, 0.08 apart on the worst channel: agree. 0.09: do not.
        let agree = cal("b", [1.0, 0.78, 0.7]);
        let apart = cal("b", [1.0, 0.79, 0.7]);
        assert_eq!(status_of(&[one.clone(), agree]), Status::Verified);
        assert_eq!(status_of(&[one.clone(), apart]), Status::Unverified);

        // The same author twice is still one author, whatever the case.
        assert_eq!(
            status_of(&[one.clone(), cal("A ", [1.0, 0.7, 0.7])]),
            Status::Unverified
        );
        // Anonymous calibrations are one author; a named one next to them is another.
        assert_eq!(
            status_of(&[cal("", [1.0, 0.7, 0.7]), cal("", [1.0, 0.7, 0.7])]),
            Status::Unverified
        );
        assert_eq!(
            status_of(&[cal("", [1.0, 0.7, 0.7]), one.clone()]),
            Status::Verified
        );

        // An outlier does not hide two that agree; a meter alone verifies.
        let outlier = cal("c", [1.0, 0.3, 0.9]);
        assert_eq!(
            status_of(&[one.clone(), outlier.clone(), cal("b", [1.0, 0.72, 0.7])]),
            Status::Verified
        );
        let meter = Calibration {
            how: How::Meter,
            instrument: Some("i1Display Pro".into()),
            ..outlier
        };
        assert_eq!(status_of(&[meter]), Status::Verified);
    }

    #[test]
    fn the_threshold_is_per_channel() {
        let a = cal("a", [1.0, 0.7, 0.7]);
        // Each channel within 0.08, but the sum of the differences is above: still agrees.
        assert_eq!(
            status_of(&[a.clone(), cal("b", [0.93, 0.77, 0.63])]),
            Status::Verified
        );
        assert_eq!(
            status_of(&[a, cal("b", [0.91, 0.77, 0.63])]),
            Status::Unverified
        );
    }

    #[test]
    fn a_meter_reading_counts_as_three_calibrations_by_eye() {
        let meter = Calibration {
            how: How::Meter,
            instrument: Some("i1Display Pro".into()),
            ..cal("Meter", [1.0, 0.7, 0.6])
        };
        let eye = [1.0, 0.9, 0.9];
        let published = |eyes: usize| {
            let mut list = vec![cal("Eye", eye); eyes];
            list.push(meter.clone());
            file(list).summary()
        };
        assert_eq!((published(2).gains, published(2).n), (Some(meter.gains), 3));
        assert_eq!((published(4).gains, published(4).n), (Some(eye), 5));
    }

    #[test]
    fn gains_are_the_median_of_all_calibrations() {
        let f = file(vec![
            cal("a", [1.0, 0.70, 0.60]),
            cal("b", [1.0, 0.72, 0.62]),
            cal("c", [1.0, 0.30, 0.90]),
        ]);
        let s = f.summary();
        assert_eq!(s.gains, Some([1.0, 0.70, 0.62]));
        assert_eq!(s.n, 3);
        assert_eq!(s.status, Status::Verified, "a and b agree");
    }

    #[test]
    fn ids_and_slugs() {
        for ok in ["gateron/magnetic-jade", "yours/my-switch-2", "a/b"] {
            assert!(valid_switch_id(ok), "{ok}");
        }
        let long = "x".repeat(49);
        for bad in [
            "",
            "gateron",
            "gateron/",
            "/x",
            "a/b/c",
            "Gateron/jade",
            "a/b c",
            "a/é",
            &format!("a/{long}"),
        ] {
            assert!(!valid_switch_id(bad), "{bad:?}");
        }
        assert_eq!(slugify("My Switch (calibrated)"), "my-switch-calibrated");
        assert_eq!(slugify("  --  "), "switch");
        assert_eq!(slugify("Ünï"), "n");
        assert_eq!(slugify("NUL"), "nul-file", "a Windows device name");
        assert_eq!(slugify("!!!"), "switch");
        assert!(is_reserved_maker("yours/my-switch") && !is_reserved_maker("gateron/yours"));
        assert!(!is_reserved_maker("yours"));
        assert!(valid_switch_id(&format!(
            "yours/{}",
            slugify(&"ab ".repeat(40))
        )));
        assert!(!slugify(&"ab ".repeat(40)).ends_with('-'));
    }

    #[test]
    fn validation_names_the_problem() {
        let ok = file(vec![cal("a", [1.0, 0.7, 0.7])]);
        ok.validate().unwrap();

        let mut f = ok.clone();
        f.id = "Gateron/Jade".into();
        assert_eq!(f.validate(), Err(SwitchError::Id));
        let mut f = ok.clone();
        f.name = String::new();
        assert!(matches!(
            f.validate(),
            Err(SwitchError::Text {
                field: "`name`",
                ..
            })
        ));
        let mut f = ok.clone();
        f.housing = "x".repeat(65);
        assert!(matches!(
            f.validate(),
            Err(SwitchError::Text {
                field: "`housing`",
                ..
            })
        ));
        let mut f = ok.clone();
        f.maker = "bad\nname".into();
        assert!(matches!(
            f.validate(),
            Err(SwitchError::Text {
                field: "`maker`",
                ..
            })
        ));
        let mut f = ok.clone();
        f.wootility = Some(String::new());
        assert!(matches!(
            f.validate(),
            Err(SwitchError::Text {
                field: "`wootility`",
                ..
            })
        ));
        let mut f = ok.clone();
        f.calibrations = vec![cal("a", [1.0, 0.7, 0.7]); MAX_CALIBRATIONS + 1];
        assert_eq!(f.validate(), Err(SwitchError::TooManyCalibrations));
        f.calibrations.truncate(MAX_CALIBRATIONS);
        f.validate().unwrap();

        let c = |f: fn(&mut Calibration)| {
            let mut c = cal("a", [1.0, 0.7, 0.7]);
            f(&mut c);
            c.validate()
        };
        assert_eq!(c(|c| c.gains = [0.9, 0.7, 0.7]), Err(SwitchError::Gains));
        assert_eq!(c(|c| c.date = "2026-13-01".into()), Err(SwitchError::Date));
        assert_eq!(c(|c| c.date = "21-12-2026".into()), Err(SwitchError::Date));
        assert_eq!(c(|c| c.date = "2026-12-2x".into()), Err(SwitchError::Date));
        assert_eq!(
            c(|c| c.board = "Wooting 60HE".into()),
            Err(SwitchError::Board)
        );
        assert_eq!(
            c(|c| c.how = How::Meter),
            Err(SwitchError::Instrument),
            "a meter needs its instrument"
        );
        assert_eq!(
            c(|c| c.instrument = Some("x".into())),
            Err(SwitchError::Instrument),
            "an eye calibration has none"
        );
        assert_eq!(
            c(|c| {
                c.how = How::Meter;
                c.instrument = Some("x".into())
            }),
            Ok(())
        );
        assert!(c(|c| c.author = "a\tb".into()).is_err());
        assert_eq!(c(|c| c.author = String::new()), Ok(()));
    }

    #[test]
    fn parse_checks_size_schema_and_shape() {
        let big = format!("{}{}", " ".repeat(SWITCH_FILE_LIMIT), "{}");
        assert!(matches!(
            SwitchFile::parse(&big),
            Err(SwitchError::TooLarge { .. })
        ));
        // A newer file, even one that changed shape, is a schema error.
        assert_eq!(
            SwitchFile::parse(r#"{"schema": 2, "id": 5}"#),
            Err(SwitchError::UnknownSchema { found: 2 })
        );
        assert!(matches!(SwitchFile::parse("{"), Err(SwitchError::Json(_))));
        assert!(matches!(SwitchFile::parse("{}"), Err(SwitchError::Json(_))));
        // A typo in a field name is refused, not ignored.
        let typo = file(vec![])
            .to_json()
            .unwrap()
            .replace("housing", "houssing");
        assert!(matches!(
            SwitchFile::parse(&typo),
            Err(SwitchError::Json(_))
        ));
        // Valid JSON, bad value.
        let bad = file(vec![])
            .to_json()
            .unwrap()
            .replace("gateron/magnetic-jade", "Gateron");
        assert_eq!(SwitchFile::parse(&bad), Err(SwitchError::Id));
        // 32 calibrations fit the limit; long texts could not, and to_json says so.
        let mut f = file(vec![
            cal(&"a".repeat(64), [1.0, 0.7, 0.7]);
            MAX_CALIBRATIONS
        ]);
        f.calibrations
            .iter_mut()
            .for_each(|c| c.board = "b".repeat(64));
        assert!(matches!(f.to_json(), Err(SwitchError::TooLarge { .. })));
    }
}
