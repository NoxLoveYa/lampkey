//! What the JSON files of this app share: reading `schema` first, the `generated` time stamp and the `commit`
//! hash of an index.

use serde::Deserialize;

/// The `schema` of a JSON file, read before anything else: a newer file whose other fields changed shape is then
/// an unknown schema, not a parse error.
pub fn schema_of(json: &str) -> Result<u32, serde_json::Error> {
    #[derive(Deserialize)]
    struct Head {
        schema: u32,
    }
    Ok(serde_json::from_str::<Head>(json)?.schema)
}

/// `len` lower-case hex digits: a commit or a SHA-256.
pub fn is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// `2026-12-20T10:12:00Z`: the shape and plausible numbers (not a calendar).
pub fn valid_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 20
        || [
            (4, b'-'),
            (7, b'-'),
            (10, b'T'),
            (13, b':'),
            (16, b':'),
            (19, b'Z'),
        ]
        .iter()
        .any(|&(i, c)| b[i] != c)
    {
        return false;
    }
    fields(s).is_some()
}

/// `2026-12-20`: the day of a [`valid_timestamp`].
pub fn valid_date(s: &str) -> bool {
    valid_timestamp(&format!("{s}T00:00:00Z"))
}

/// `(year, month, day, hour, minute, second)` of a well-shaped time stamp, when the numbers are plausible.
fn fields(s: &str) -> Option<[i64; 6]> {
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let t = s.get(r)?;
        t.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| t.parse().ok())?
    };
    let [y, mo, d, h, mi, se] = [
        num(0..4)?,
        num(5..7)?,
        num(8..10)?,
        num(11..13)?,
        num(14..16)?,
        num(17..19)?,
    ];
    (y >= 2000 && (1..=12).contains(&mo) && (1..=31).contains(&d) && h < 24 && mi < 60 && se < 61)
        .then_some([y, mo, d, h, mi, se])
}

/// Unix seconds of a [`valid_timestamp`], `None` for any other text.
pub fn unix_secs(s: &str) -> Option<u64> {
    if !valid_timestamp(s) {
        return None;
    }
    let [y, mo, d, h, mi, se] = fields(s)?;
    // Civil date to days since 1970-01-01 (H. Hinnant's algorithm).
    let y = y - i64::from(mo <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if mo > 2 { mo - 3 } else { mo + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + h * 3_600 + mi * 60 + se).ok()
}

/// `2026-12-20T10:12:00Z` from Unix seconds.
pub fn utc_timestamp(secs: u64) -> String {
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schema_is_read_before_the_rest() {
        assert_eq!(
            schema_of(r#"{"schema": 7, "devices": "changed"}"#).unwrap(),
            7
        );
        assert!(schema_of("{").is_err());
        assert!(schema_of("{}").is_err());
    }

    #[test]
    fn timestamps() {
        for ok in ["2026-12-20T10:12:00Z", "2000-01-01T00:00:00Z"] {
            assert!(valid_timestamp(ok), "{ok}");
        }
        for bad in [
            "",
            "2026-12-20",
            "2026-12-20 10:12:00Z",
            "2026-12-20T10:12:00",
            "2026-13-20T10:12:00Z",
            "2026-12-20T24:00:00Z",
            "2026-12-20T10:12:0éZ",
            "2026-12-20T10:12:00+",
            "1999-12-20T10:12:00Z",
        ] {
            assert!(!valid_timestamp(bad), "{bad:?}");
            assert_eq!(unix_secs(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn seconds_and_text_agree() {
        assert_eq!(utc_timestamp(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(utc_timestamp(1_000_000_000), "2001-09-09T01:46:40Z");
        assert_eq!(utc_timestamp(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(unix_secs("2000-02-29T00:00:00Z"), Some(951_782_400));
        assert_eq!(unix_secs("2001-09-09T01:46:40Z"), Some(1_000_000_000));
        for secs in (946_684_800..4_100_000_000).step_by(86_399 * 7 + 13) {
            assert_eq!(unix_secs(&utc_timestamp(secs)), Some(secs), "{secs}");
        }
        assert_eq!(utc_timestamp(0), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn hex() {
        assert!(is_lower_hex(&"ab09".repeat(10), 40));
        assert!(!is_lower_hex(&"AB09".repeat(10), 40));
        assert!(!is_lower_hex("abc", 40));
        assert!(!is_lower_hex(&"é".repeat(20), 40));
    }
}
