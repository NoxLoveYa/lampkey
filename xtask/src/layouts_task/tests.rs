//! A rule that stops finding anything fails nothing by itself: each one gets a board with that one thing wrong. CI fails on
//! errors only, so the oddities are held here too.

use led_core::{KeyDef, KeyId, Layout, LayoutVariant};

use super::*;

const E: Level = Level::Error;
const O: Level = Level::Oddity;
const LIGHT_1: KeyId = KeyId::SpaceLed(1);
const LIGHT_2: KeyId = KeyId::SpaceLed(2);

fn def(id: KeyId, label: &str, x: f32, y: f32, w: f32, matrix: (u8, u8)) -> KeyDef {
    KeyDef {
        id,
        label: label.into(),
        rect: [x, y, w, 1.0],
        matrix,
    }
}

/// A board the check has nothing to say about: a row above the block, three rows in it and a space bar of two lights.
fn good() -> Layout {
    use KeyId::*;
    Layout {
        id: "test/small-ansi".into(),
        name: "Small".into(),
        model: "Wooting 60HE".into(), // 6 by 14
        variant: LayoutVariant::Ansi,
        verified: false,
        size: [4.0, 4.25],
        keys: vec![
            def(Escape, "Esc", 0.0, 0.0, 1.0, (0, 0)),
            def(F1, "F1", 1.5, 0.0, 1.0, (0, 1)),
            def(F2, "F2", 2.5, 0.0, 1.0, (0, 2)),
            def(Digit1, "1", 0.0, 1.25, 1.0, (1, 0)),
            def(Digit2, "2", 1.0, 1.25, 1.0, (1, 1)),
            def(Backspace, "Bksp", 2.0, 1.25, 2.0, (1, 2)),
            def(KeyQ, "Q", 0.0, 2.25, 1.0, (2, 0)),
            def(KeyW, "W", 1.0, 2.25, 1.0, (2, 1)),
            def(BracketLeft, "[", 2.0, 2.25, 1.0, (2, 2)),
            def(BracketRight, "]", 3.0, 2.25, 1.0, (2, 3)),
            def(ShiftLeft, "Shift", 0.0, 3.25, 1.0, (3, 0)),
            def(LIGHT_1, "Space", 1.0, 3.25, 1.0, (3, 1)),
            def(LIGHT_2, "", 2.0, 3.25, 1.0, (3, 2)),
            def(ShiftRight, "Shift", 3.0, 3.25, 1.0, (3, 3)),
        ],
    }
}

fn key(l: &mut Layout, id: KeyId) -> &mut KeyDef {
    l.keys.iter_mut().find(|k| k.id == id).expect("no such key")
}

fn remove(l: &mut Layout, id: KeyId) {
    l.keys.retain(|k| k.id != id);
}

fn board(layout: Layout) -> Board {
    Board {
        matrix: brands::matrix_size(&layout.model),
        layout,
    }
}

fn said(findings: &[Finding]) -> Vec<(Level, Vec<String>, &str)> {
    findings
        .iter()
        .map(|f| (f.level, f.keys.clone(), f.text.as_str()))
        .collect()
}

fn names(keys: &[KeyId]) -> Vec<String> {
    keys.iter().map(KeyId::to_string).collect()
}

/// A short last key in the row of Q, and a key beside the block half a unit after it.
fn short_row_before(l: &mut Layout, beside: KeyId) {
    key(l, KeyId::BracketRight).rect[2] = 0.75;
    l.keys.push(def(beside, "Nav", 4.25, 2.25, 1.0, (2, 4)));
    l.size[0] = 5.25;
}

/// What is wrong, how to break the good board that way, and the finding expected: level, keys, a piece of its text.
type Case = (
    &'static str,
    fn(&mut Layout),
    Level,
    &'static [KeyId],
    &'static str,
);

#[test]
fn each_broken_thing_is_found() {
    use KeyId::*;
    let cases: &[Case] = &[
        (
            "a cell used twice",
            |l| key(l, KeyW).matrix = (2, 0),
            E,
            &[KeyQ, KeyW],
            "both use cell 2,0",
        ),
        (
            "a row outside the matrix",
            |l| key(l, KeyQ).matrix = (6, 0),
            E,
            &[KeyQ],
            "outside the matrix",
        ),
        (
            "a column outside the matrix",
            |l| key(l, KeyQ).matrix = (2, 14),
            E,
            &[KeyQ],
            "outside the matrix",
        ),
        (
            "overlapping keys",
            |l| key(l, KeyW).rect[0] = 0.5,
            E,
            &[KeyQ, KeyW],
            "overlap by 0.5 by 1",
        ),
        (
            "a key outside the board",
            |l| key(l, Escape).rect[0] = -0.5,
            E,
            &[Escape],
            "0.5 outside the board",
        ),
        (
            "a key with no area",
            |l| key(l, KeyW).rect[2] = 0.0,
            E,
            &[KeyW],
            "has no area",
        ),
        (
            "a board with no width",
            |l| l.size[0] = 0.0,
            E,
            &[],
            "The board measures 0 by 4.25",
        ),
        (
            "a gap at an edge",
            |l| l.size[0] = 4.5,
            O,
            &[],
            "between the right edge and the keys",
        ),
        (
            "a key id twice",
            |l| key(l, KeyW).id = KeyQ,
            E,
            &[KeyQ],
            "is there twice",
        ),
        ("no keys", |l| l.keys.clear(), E, &[], "has no keys"),
        (
            "a whole space bar and its lights",
            |l| key(l, KeyW).id = Space,
            E,
            &[Space],
            "as one key and as separate lights",
        ),
        (
            "a model nobody knows",
            |l| l.model = "Nobody".into(),
            O,
            &[],
            "No provider knows the model Nobody",
        ),
        (
            "a light with no key",
            |l| key(l, KeyW).id = Grid(0),
            O,
            &[Grid(0)],
            "belong to no key",
        ),
        (
            "space lights numbered out of order",
            |l| {
                key(l, LIGHT_1).rect[0] = 2.0;
                key(l, LIGHT_2).rect[0] = 1.0;
            },
            E,
            &[LIGHT_2, LIGHT_1],
            "stands left of",
        ),
        (
            "space light cells from right to left",
            |l| {
                key(l, LIGHT_1).matrix = (3, 2);
                key(l, LIGHT_2).matrix = (3, 1);
            },
            E,
            &[LIGHT_1, LIGHT_2],
            "do not run from left to right",
        ),
        (
            "space light cells in two rows",
            |l| key(l, LIGHT_2).matrix = (4, 2),
            E,
            &[LIGHT_1, LIGHT_2],
            "do not run from left to right",
        ),
        (
            "space lights apart",
            |l| {
                let k = key(l, LIGHT_2);
                (k.rect[0], k.rect[2]) = (2.25, 0.75);
            },
            E,
            &[LIGHT_1, LIGHT_2],
            "do not touch",
        ),
        (
            "a missing label",
            |l| key(l, KeyW).label.clear(),
            E,
            &[KeyW],
            "has no label",
        ),
        (
            "a space bar without a label on any light",
            |l| key(l, LIGHT_1).label.clear(),
            E,
            &[LIGHT_1],
            "has no label",
        ),
        (
            "a label with a space around it",
            |l| key(l, KeyW).label = "W ".into(),
            O,
            &[KeyW],
            "stray characters",
        ),
        (
            "a label too long for its key",
            |l| key(l, BracketLeft).label = "Bracket".into(),
            O,
            &[BracketLeft],
            "is long for",
        ),
        (
            "another letter on a letter key",
            |l| key(l, KeyW).label = "Z".into(),
            O,
            &[KeyW],
            "is labelled \"Z\"",
        ),
        (
            "one label on two keys",
            |l| key(l, BracketRight).label = "[".into(),
            O,
            &[BracketLeft, BracketRight],
            "share the label \"[\"",
        ),
        (
            "rows an odd distance apart",
            |l| {
                for k in l.keys.iter_mut().filter(|k| k.rect[1] > 3.0) {
                    k.rect[1] = 3.35;
                }
                l.size[1] = 4.35;
            },
            O,
            &[],
            "are 0.1 apart",
        ),
        (
            "a gap in a row",
            |l| key(l, KeyW).rect[2] = 0.75,
            O,
            &[KeyW, BracketLeft],
            "gap of 0.25",
        ),
        (
            "an odd gap above the block",
            |l| key(l, Escape).rect[2] = 0.9,
            O,
            &[Escape, F1],
            "gap of 0.6",
        ),
        (
            "a row that starts late",
            |l| {
                let k = key(l, Digit1);
                (k.rect[0], k.rect[2]) = (0.25, 0.75);
            },
            O,
            &[Digit1],
            "starts at 0.25",
        ),
        (
            "a short row",
            |l| key(l, BracketRight).rect[2] = 0.75,
            O,
            &[BracketRight],
            "ends at 3.75",
        ),
        (
            "a short row beside the navigation keys",
            |l| short_row_before(l, Insert),
            O,
            &[BracketRight],
            "ends at 3.75",
        ),
    ];

    assert_eq!(
        said(&board(good()).check()),
        [],
        "the good board is not clean"
    );
    let mut missed = Vec::new();
    for &(what, break_it, level, keys, text) in cases {
        let mut layout = good();
        break_it(&mut layout);
        let findings = board(layout).check();
        let keys = names(keys);
        if !said(&findings)
            .iter()
            .any(|f| f.0 == level && f.1 == keys && f.2.contains(text))
        {
            missed.push(format!("{what}: {:?}", said(&findings)));
        }
    }
    assert!(missed.is_empty(), "not found:\n{}", missed.join("\n"));
}

#[test]
fn a_row_may_stop_short_of_the_arrows() {
    let mut layout = good();
    short_row_before(&mut layout, KeyId::ArrowUp);
    assert_eq!(said(&board(layout).check()), []);
}

/// The good board as another variant or another model of the brand.
fn like(variant: LayoutVariant, model: &str) -> Layout {
    let mut l = good();
    l.id = format!("test/{model}-{}", variant.slug());
    l.model = model.into();
    l.variant = variant;
    l
}

/// What differs, the board compared with and the one looked at (variants and its model), how it differs, the keys and a
/// piece of the text.
type Difference = (
    &'static str,
    (LayoutVariant, LayoutVariant, &'static str),
    fn(&mut Layout),
    &'static [KeyId],
    &'static str,
);

#[test]
fn each_unexplained_difference_is_found() {
    use KeyId::*;
    use LayoutVariant::{Ansi, Iso, IsoSplit};
    const M: &str = "Wooting 60HE";
    const SIBLING: &str = "Wooting 60HE+";
    let cases: &[Difference] = &[
        (
            "another size",
            (Ansi, Iso, M),
            |l| l.size[0] = 5.0,
            &[],
            "The ANSI board measures 4 by 4.25",
        ),
        (
            "a key moved",
            (Ansi, Iso, M),
            |l| key(l, KeyW).rect[0] = 1.25,
            &[KeyW],
            "KeyW stands at 1.25,2.25",
        ),
        (
            "another cell",
            (Ansi, Iso, M),
            |l| key(l, KeyW).matrix = (2, 9),
            &[KeyW],
            "KeyW uses cell 2,9, on the ANSI 2,1",
        ),
        (
            "another label",
            (Ansi, Iso, M),
            |l| key(l, KeyW).label = "Z".into(),
            &[KeyW],
            "KeyW says \"Z\", on the ANSI \"W\"",
        ),
        (
            "a key missing",
            (Ansi, Iso, M),
            |l| remove(l, KeyW),
            &[],
            "The ANSI has KeyW, this one does not",
        ),
        (
            "a key more",
            (Ansi, Iso, M),
            |l| l.keys.push(def(KeyE, "E", 4.0, 2.25, 1.0, (2, 4))),
            &[KeyE],
            "The ANSI has no KeyE",
        ),
        (
            "another key on a cell",
            (Ansi, Iso, M),
            |l| key(l, KeyW).id = KeyE,
            &[KeyE],
            "where the ANSI has KeyW",
        ),
        (
            "a space light fewer on a variant",
            (Ansi, Iso, M),
            |l| remove(l, LIGHT_2),
            &[LIGHT_2],
            "The space bar has 1 lights. The ANSI has 2",
        ),
        (
            "a split board against its own plain one",
            (Iso, IsoSplit, M),
            |l| key(l, KeyW).rect[0] = 1.25,
            &[KeyW],
            "on the ISO at 1,2.25",
        ),
        (
            "a model unlike its sibling",
            (Ansi, Ansi, SIBLING),
            |l| key(l, KeyW).matrix = (2, 9),
            &[KeyW],
            "on the Wooting 60HE 2,1",
        ),
        (
            "a space light fewer than the sibling",
            (Ansi, Ansi, SIBLING),
            |l| remove(l, LIGHT_2),
            &[LIGHT_2],
            "The space bar has 1 lights. The Wooting 60HE has 2",
        ),
    ];

    let mut wrong = Vec::new();
    for &(what, (plain, variant, model), differ, keys, text) in cases {
        let mut other = like(variant, model);
        differ(&mut other);
        let findings = compare::compare(&[board(like(plain, M)), board(other)]);
        let keys = names(keys);
        // one difference is one finding, and no more
        if !matches!(said(&findings)[..], [(O, ref k, t)] if *k == keys && t.contains(text)) {
            wrong.push(format!("{what}: {:?}", said(&findings)));
        }
    }
    assert!(wrong.is_empty(), "not as expected:\n{}", wrong.join("\n"));
}

/// A variant of the good board with what it is known to change.
type Known = (LayoutVariant, fn(&mut Layout));

#[test]
fn what_a_variant_is_known_to_change_says_nothing() {
    use KeyId::*;
    use LayoutVariant::{Ansi, AnsiSplit, Iso, Jis};
    let cases: &[Known] = &[
        (Iso, |l| {
            key(l, ShiftLeft).rect[2] = 0.5;
            l.keys.push(def(IntlBackslash, "<", 0.5, 3.25, 0.5, (3, 4)));
        }),
        // another bottom row, its space bar with it, and other caps
        (Jis, |l| {
            remove(l, LIGHT_2);
            key(l, BracketLeft).label = "@".into();
        }),
        (AnsiSplit, |l| {
            key(l, LIGHT_1).id = SpaceLeft;
            key(l, LIGHT_2).id = SpaceRight;
        }),
    ];
    for &(variant, change) in cases {
        let mut other = like(variant, "Wooting 60HE");
        change(&mut other);
        let findings = compare::compare(&[board(like(Ansi, "Wooting 60HE")), board(other)]);
        assert_eq!(said(&findings), [], "{variant:?}");
    }
}
#[test]
fn the_real_layouts_have_no_error() {
    let folders = provider_folders(&crate::site_task::root()).unwrap();
    let checked = check_all(&folders).unwrap();
    let errors: Vec<String> = checked
        .findings
        .iter()
        .filter(|f| f.level == Level::Error)
        .map(|f| format!("{}: {}", f.layout, f.text))
        .collect();
    assert!(errors.is_empty(), "{}", errors.join("\n"));
}
