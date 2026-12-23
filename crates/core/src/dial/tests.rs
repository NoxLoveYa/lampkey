use std::collections::HashSet;

use super::*;
use crate::EffectSpec;

fn kinds() -> impl Iterator<Item = EffectKind> {
    let scenes = Scene::ALL.iter().map(|&s| EffectKind::Scene(s));
    EffectKind::ALL.into_iter().chain(scenes)
}

/// The name of an effect in files.
fn name(kind: EffectKind) -> String {
    let spec = serde_json::to_value(EffectSpec::default_for(kind)).unwrap();
    let name = spec.get("scene").unwrap_or(&spec["type"]);
    name.as_str().unwrap().to_owned()
}

#[test]
fn declarations_hold_their_rules() {
    for kind in kinds() {
        let all = kind.dials();
        assert!(all.len() <= 6, "{kind:?}: six fill the panel");
        let mut ids = HashSet::new();
        for dial in all {
            let what = format!("{kind:?} {}", dial.id);
            assert!(ids.insert(dial.id), "{what}: used twice");
            let snake = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
            assert!(!dial.id.is_empty() && dial.id.chars().all(snake), "{what}");
            assert!((1..=16).contains(&dial.label.chars().count()), "{what}");
            assert!(dial.min < dial.max && dial.step > 0.0, "{what}");
            assert!((dial.min..=dial.max).contains(&dial.default), "{what}");
            assert_eq!(dial.snap(dial.default), dial.default, "{what}: off a step");
            if let Unit::Choice(names) = dial.unit {
                assert!(names.len() >= 2, "{what}");
            }
            let Some((id, gap)) = dial.above else {
                continue;
            };
            let low = all.iter().find(|d| d.id == id).expect(&what);
            assert!(low.above.is_none(), "{what}: a pair, not a chain");
            // Wherever one of the two goes, the other has room.
            assert!(low.max + gap <= dial.max, "{what}");
            assert!(dial.min - gap >= low.min, "{what}");
            assert!(low.default + gap <= dial.default, "{what}");
        }
    }
}

#[test]
fn released_dials_stay() {
    for line in include_str!("released.txt").lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        let [effect, id, min, default, max] = parts[..] else {
            panic!("{line}: effect id min default max")
        };
        let number = |s: &str| s.parse::<f32>().expect(line);
        let kind = kinds().find(|&k| name(k) == effect).expect(line);
        let dial = kind.dials().iter().find(|d| d.id == id).expect(line);
        assert_eq!(dial.default, number(default), "{line}");
        assert!(dial.min <= number(min) && dial.max >= number(max), "{line}");
    }
}

const PAIR: &[Dial] = &[
    percent("low", "Lowest", 0.0, 12.0, 60.0),
    percent("high", "Highest", 40.0, 88.0, 100.0).above("low", 20.0),
    keys("wide", "Width", 1.0, 2.8, 6.0),
    count("arms", "Arms", 1.0, 2.0, 4.0),
    choice("turn", "Turns", &["Right", "Left"]),
];

fn set(dials: &mut Dials, id: &str, value: f32) {
    dials.set(PAIR, id, value);
}

fn json(dials: &Dials) -> String {
    serde_json::to_string(dials).unwrap()
}

#[test]
fn set_clamps_snaps_and_drops_a_default() {
    let mut dials = Dials::default();
    set(&mut dials, "wide", 3.13);
    set(&mut dials, "arms", 9.0);
    set(&mut dials, "turn", 0.6);
    set(&mut dials, "nothing", 1.0);
    set(&mut dials, "low", f32::NAN);
    assert_eq!(json(&dials), r#"{"arms":4.0,"turn":1.0,"wide":3.1}"#);
    // Stepped back to the default, the entry is gone.
    set(&mut dials, "wide", 2.79);
    set(&mut dials, "arms", 2.0);
    set(&mut dials, "turn", -3.0);
    assert!(dials.is_empty());
    assert_eq!(dials.get(&PAIR[2]), 2.8);
    assert_eq!(dials.part(&PAIR[0]), 0.12);
}

#[test]
fn others_are_the_ends_but_the_default_and_every_other_choice() {
    assert_eq!(PAIR[0].others(), [0.0, 60.0]);
    assert_eq!(count("n", "N", 1.0, 1.0, 3.0).others(), [3.0]);
    let three = choice("c", "C", &["At times", "Never", "Always"]);
    assert_eq!(three.others(), [1.0, 2.0]);
}

#[test]
fn a_pair_pushes_each_other_and_never_crosses() {
    let mut dials = Dials::default();
    set(&mut dials, "low", 60.0);
    // The high one is far enough already.
    assert_eq!(json(&dials), r#"{"low":60.0}"#);
    set(&mut dials, "high", 0.0);
    assert_eq!((dials.get(&PAIR[0]), dials.get(&PAIR[1])), (20.0, 40.0));
    set(&mut dials, "low", 55.0);
    assert_eq!((dials.get(&PAIR[0]), dials.get(&PAIR[1])), (55.0, 75.0));
    assert!(dials.check(PAIR).is_ok());
}

#[test]
fn a_file_is_checked_not_clamped() {
    let check = |json: &str| serde_json::from_str::<Dials>(json).unwrap().check(PAIR);
    assert_eq!(check(r#"{"wide":2.85,"low":5,"arms":3}"#), Ok(()));
    assert_eq!(
        check(r#"{"size":1}"#),
        Err(DialError::Unknown("size".into()))
    );
    assert_eq!(
        check(r#"{"low":61}"#).unwrap_err().to_string(),
        "Lowest 61 must be between 0 and 60"
    );
    assert_eq!(
        check(r#"{"arms":1.5}"#).unwrap_err().to_string(),
        "Arms 1.5 must be a whole number"
    );
    assert_eq!(
        check(r#"{"low":50,"high":60}"#).unwrap_err().to_string(),
        "Highest must be at least 20 above Lowest"
    );
    // The default of the other one counts.
    assert!(check(r#"{"high":40,"low":30}"#).is_err());
    assert!(check(r#"{"high":40}"#).is_ok());
}
