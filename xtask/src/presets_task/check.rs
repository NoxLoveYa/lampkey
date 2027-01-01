//! `presets check`: every file under `presets/` is a valid, shareable preset in the right place.
//! The rules are in `docs/PRESETS.md` Â§2 and Â§3 ("CI"); the value limits come from `led_core::preset`.

use std::collections::BTreeMap;

use led_core::{
    Layer,
    effect::Role,
    key::KeyId,
    preset::{BUILTIN_LIMIT, ONLINE_PRESET_LIMIT, Preset, PresetId},
    profile_file::schema_for,
};

use crate::{folder::SourceFile, share_task::rules};

/// A file that fails a rule, and the first rule it fails, in plain words.
#[derive(Debug)]
pub struct Problem {
    /// Relative to `presets/`; empty for a problem of the folder as a whole.
    pub path: String,
    pub reason: String,
}

/// A file that passed [`check_file`].
#[derive(Debug)]
pub struct Checked {
    pub id: PresetId,
    pub preset: Preset,
    pub bytes: Vec<u8>,
}

/// Checks every file, then the rules across files (unique names, built-ins). Returns the files
/// that passed and every problem found. A path names one id, so ids cannot repeat.
pub fn check(files: &[SourceFile], builtin: &[(PresetId, &str)]) -> (Vec<Checked>, Vec<Problem>) {
    let mut good = Vec::new();
    let mut problems = Vec::new();
    for file in files {
        match check_file(file).and_then(|c| check_origin(c, builtin)) {
            Ok(checked) => good.push(checked),
            Err(reason) => problems.push(Problem {
                path: file.path.clone(),
                reason,
            }),
        }
    }

    let mut names: BTreeMap<String, &PresetId> = BTreeMap::new();
    for c in &good {
        if let Some(first) = names.insert(c.preset.name.trim().to_lowercase(), &c.id) {
            problems.push(Problem {
                path: format!("{}.json", c.id),
                reason: format!(
                    "the name {:?} is already used by {first}: names are unique, ignoring case",
                    c.preset.name
                ),
            });
        }
    }

    // A shared preset is no copy of one that was there, and reads like none.
    let own = |c: &Checked| builtin.iter().any(|(id, _)| *id == c.id);
    for (at, c) in good.iter().enumerate().filter(|(_, c)| !own(c)) {
        let path = format!("{}.json", c.id);
        if problems.iter().any(|p| p.path == path) {
            continue;
        }
        let before = good.iter().enumerate();
        let others = before.filter(|(i, o)| *i != at && (*i < at || own(o)));
        if let Some(reason) = rules::taken(&c.preset, others.map(|(_, o)| (&o.id, &o.preset))) {
            problems.push(Problem { path, reason });
        }
    }

    problems.extend(check_builtin(files, builtin));
    (good, problems)
}

/// Lampkey's own presets (the built-ins) stand on a base layer. Every other file was shared: it need not, and it is
/// held to what the bot publishes.
fn check_origin(checked: Checked, builtin: &[(PresetId, &str)]) -> Result<Checked, String> {
    if builtin.iter().any(|(id, _)| *id == checked.id) {
        stands_on_a_base(&checked.preset.layers)?;
    } else {
        rules::publishable(&checked.preset)?;
    }
    Ok(checked)
}

/// Built-ins are files of the folder, unchanged since the app was built, within the size budget.
fn check_builtin(files: &[SourceFile], builtin: &[(PresetId, &str)]) -> Vec<Problem> {
    let mut problems = Vec::new();
    let total: usize = builtin.iter().map(|(_, json)| json.len()).sum();
    if total > BUILTIN_LIMIT {
        problems.push(Problem {
            path: String::new(),
            reason: format!(
                "the built-in presets are {total} bytes, over the {BUILTIN_LIMIT} byte limit"
            ),
        });
    }
    for (id, embedded) in builtin {
        let path = format!("{id}.json");
        match files.iter().find(|f| f.path == path) {
            None => problems.push(Problem {
                path,
                reason: "this built-in preset has no file".into(),
            }),
            Some(f) if lf(&String::from_utf8_lossy(&f.bytes)) != lf(embedded) => {
                problems.push(Problem {
                    path,
                    reason: "the file differs from the copy built into the app: rebuild xtask"
                        .into(),
                });
            }
            Some(_) => {}
        }
    }
    problems
}

fn lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// One file: where it is, what it holds, and whether its layout has its keys.
pub fn check_file(file: &SourceFile) -> Result<Checked, String> {
    let kind_folders = "a preset goes in `profile/<slug>.json` or `effect/<slug>.json`";
    let (folder, name) = file
        .path
        .split_once('/')
        .filter(|(_, name)| !name.contains('/'))
        .ok_or(kind_folders)?;
    let kind = led_core::preset::Kind::ALL
        .into_iter()
        .find(|k| k.as_str() == folder)
        .ok_or(kind_folders)?;
    let slug = name
        .strip_suffix(".json")
        .ok_or("the file name must end in `.json`")?;
    let id = PresetId::new(kind, slug).map_err(|_| {
        format!(
            "the slug {slug:?} must be 1 to 48 characters of a-z, 0-9 and '-' (it is the file name)"
        )
    })?;

    let text = std::str::from_utf8(&file.bytes).map_err(|_| "the file is not UTF-8 text")?;
    let preset = Preset::parse(text, ONLINE_PRESET_LIMIT).map_err(|e| e.to_string())?;

    // `parse` accepts what an import accepts: older schemas, a missing `kind`. A shared file may not.
    let json: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    // The lowest that holds the layers, so older builds keep reading every file they can.
    let schema = schema_for(&preset.layers);
    if json.get("schema").and_then(serde_json::Value::as_u64) != Some(u64::from(schema)) {
        return Err(format!(
            "`schema` must be {schema} (6 with a setting added after 1.2.0, else 5 with `settings`, else 4 with a scene or a `blend` other than the default, 3 when a painted or masked key is a `Space.n`, else 2)"
        ));
    }
    if json.get("kind").is_none() {
        return Err(format!("`kind` is missing: it must be {:?}", kind.as_str()));
    }
    if preset.kind != kind {
        return Err(format!(
            "`kind` is {:?} but the file is in `{folder}/`",
            preset.kind.as_str()
        ));
    }
    preset.validate_for_sharing().map_err(|e| e.to_string())?;

    if let Some(layout_ref) = &preset.layout {
        let layout = brands::layout(&layout_ref.id).ok_or_else(|| {
            format!(
                "`layout.id` {:?} is not a known layout (the id of a brand's layout file, such as `wooting/60he-ansi`, or `generic-<rows>x<cols>`)",
                layout_ref.id
            )
        })?;
        let missing: Vec<KeyId> = preset
            .used_keys()
            .into_iter()
            .filter(|k| !layout.covers(*k))
            .collect();
        if layout.keys.is_empty() {
            return Err(format!("the layout {} has no keys", layout_ref.id));
        }
        if !missing.is_empty() {
            let shown: Vec<String> = missing.iter().take(6).map(KeyId::to_string).collect();
            let more = missing.len().saturating_sub(shown.len());
            return Err(format!(
                "keys not in the layout {}: {}{}",
                layout_ref.id,
                shown.join(", "),
                if more > 0 {
                    format!(" and {more} more")
                } else {
                    String::new()
                }
            ));
        }
    }

    Ok(Checked {
        id,
        preset,
        bytes: file.bytes.clone(),
    })
}

/// The lowest layer (the last of the file) lights the whole board. A rule for Lampkey's own presets, not for
/// shared or saved ones, so it is not in `Preset::validate`.
fn stands_on_a_base(layers: &[Layer]) -> Result<(), String> {
    let base = layers.last().ok_or("a preset needs a base layer")?;
    let label = base.effect.kind().label();
    let why = match base.effect.kind().role() {
        Role::Reactive => "only lights when a key is pressed",
        Role::Animated => "leaves most keys dark",
        Role::Painted => "only lights the painted keys",
        Role::Base if !base.is_active() || base.brightness <= 0.0 => "is hidden",
        Role::Base if base.mask.is_some() => "only covers some keys",
        Role::Base => return Ok(()),
    };
    Err(format!(
        "the lowest layer ({label}) {why}: a preset stands on a base layer that lights the whole board. Add one \
         as the last layer (Still, Wave, Breathing, Colour cycle or a scene like Nebula), in a `profile` preset"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r##"{ "schema": 2, "kind": "effect", "name": "Calm", "brightness": 1.0,
        "meta": { "author": "me", "tags": ["calm"] },
        "layers": [ { "effect": { "type": "static", "colors": ["#102030", "#405060"] } } ] }"##;

    const PAINT: &str = r##"{ "schema": 2, "kind": "profile", "name": "Paint", "brightness": 1.0,
        "layout": { "id": "wooting/60he-ansi" },
        "layers": [ { "effect": { "type": "paint", "keys": { "KeyW": "#ffffff" } } },
                    { "effect": { "type": "static", "colors": ["#102030"] } } ] }"##;

    fn file(path: &str, json: &str) -> SourceFile {
        SourceFile {
            path: path.into(),
            bytes: json.as_bytes().to_vec(),
        }
    }

    /// The reason the only file fails with; panics when it passes.
    fn reason(path: &str, json: &str) -> String {
        let (good, mut problems) = check(&[file(path, json)], &[]);
        assert!(good.is_empty(), "{path} should fail");
        assert_eq!(problems.len(), 1);
        let problem = problems.remove(0);
        assert_eq!(problem.path, path);
        problem.reason
    }

    /// [`reason`] for a file that is one of Lampkey's own.
    fn own_reason(path: &str, json: &str) -> String {
        let id: PresetId = path.strip_suffix(".json").unwrap().parse().unwrap();
        let (good, mut problems) = check(&[file(path, json)], &[(id, json)]);
        assert!(good.is_empty(), "{path} should fail");
        problems.remove(0).reason
    }

    #[test]
    fn valid_files_pass() {
        let files = [
            file("effect/calm.json", GOOD),
            file("profile/paint.json", PAINT),
        ];
        let (good, problems) = check(&files, &[]);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(good.len(), 2);
        assert_eq!(good[0].id.to_string(), "effect/calm");
    }

    #[test]
    fn file_over_the_online_limit_fails() {
        let padded = GOOD.replace(
            "\"me\"",
            &format!("\"{}\"", "x".repeat(ONLINE_PRESET_LIMIT)),
        );
        let why = reason("effect/calm.json", &padded);
        assert!(why.contains("over the 65536 byte limit"), "{why}");
    }

    #[test]
    fn wrong_folder_name_or_slug_fails() {
        assert!(reason("calm.json", GOOD).contains("`profile/<slug>.json`"));
        assert!(reason("themes/calm.json", GOOD).contains("`profile/<slug>.json`"));
        assert!(reason("effect/sub/calm.json", GOOD).contains("`profile/<slug>.json`"));
        assert!(reason("effect/calm.txt", GOOD).contains("end in `.json`"));
        assert!(reason("effect/Calm.json", GOOD).contains("slug"));
        assert!(reason("effect/calm_down.json", GOOD).contains("slug"));
        let long = format!("effect/{}.json", "a".repeat(49));
        assert!(reason(&long, GOOD).contains("slug"));
    }

    #[test]
    fn kind_must_match_the_folder_and_be_present() {
        let why = reason("profile/calm.json", GOOD);
        assert!(
            why.contains("`kind` is \"effect\" but the file is in `profile/`"),
            "{why}"
        );
        let no_kind = GOOD.replace("\"kind\": \"effect\",", "");
        assert!(reason("effect/calm.json", &no_kind).contains("`kind` is missing"));
    }

    #[test]
    fn old_and_newer_schemas_fail() {
        let old = GOOD.replace("\"schema\": 2", "\"schema\": 1");
        assert!(!reason("effect/calm.json", &old).is_empty());
        let newer = GOOD.replace("\"schema\": 2", "\"schema\": 7");
        assert!(reason("effect/calm.json", &newer).contains("newer"));
        // A file with no `Space.n` is schema 2, one with a `Space.n` is schema 3.
        let three = GOOD.replace("\"schema\": 2", "\"schema\": 3");
        assert!(reason("effect/calm.json", &three).contains("`schema` must be 2"));
        let slot = PAINT.replace("KeyW", "Space.2");
        assert!(reason("profile/paint.json", &slot).contains("`schema` must be 3"));
        let slot = slot.replace("\"schema\": 2", "\"schema\": 3");
        let (good, problems) = check(&[file("profile/paint.json", &slot)], &[]);
        assert!(problems.is_empty() && good.len() == 1, "{problems:?}");
    }

    #[test]
    fn invalid_colors_fail() {
        let bad = GOOD.replace("#102030", "#12345");
        let why = reason("effect/calm.json", &bad);
        assert!(why.contains("not a valid preset file"), "{why}");
        let none = GOOD.replace("\"#102030\", \"#405060\"", "");
        let why = reason("effect/calm.json", &none);
        assert!(why.contains("colour"), "{why}");
    }

    #[test]
    fn paint_without_a_layout_fails() {
        let no_layout = PAINT.replace("\"layout\": { \"id\": \"wooting/60he-ansi\" },", "");
        let why = reason("profile/paint.json", &no_layout);
        assert!(why.contains("must name the layout"), "{why}");
    }

    #[test]
    fn layout_must_be_known_and_have_the_keys() {
        let unknown = PAINT.replace("wooting/60he-ansi", "wooting/nope");
        assert!(reason("profile/paint.json", &unknown).contains("not a known layout"));
        let numpad = PAINT.replace("KeyW", "Numpad7");
        let why = reason("profile/paint.json", &numpad);
        assert!(
            why.contains("keys not in the layout wooting/60he-ansi: Numpad7"),
            "{why}"
        );
        let grid = PAINT
            .replace("wooting/60he-ansi", "generic-6x21")
            .replace("KeyW", "Grid5");
        let (good, problems) = check(&[file("profile/paint.json", &grid)], &[]);
        assert!(problems.is_empty() && good.len() == 1, "{problems:?}");
    }

    #[test]
    fn a_space_bar_key_is_in_a_layout_that_shows_it_either_way() {
        // `Space` on a 60 % board is 5 slots, `Space.2` on a Wooting Two is its one `Space` key.
        for (key, layout) in [
            ("Space", "wooting/60he-ansi"),
            ("Space.2", "wooting/60he-ansi"),
            ("Space.2", "wooting/two-he-iso"),
            ("Space", "wooting/two-he-iso"),
        ] {
            // A file that names a `Space.n` is schema 3.
            let schema = if key.contains('.') { 3 } else { 2 };
            let text = PAINT
                .replace("KeyW", key)
                .replace("wooting/60he-ansi", layout)
                .replace("\"schema\": 2", &format!("\"schema\": {schema}"));
            let (good, problems) = check(&[file("profile/paint.json", &text)], &[]);
            assert!(
                problems.is_empty() && good.len() == 1,
                "{key} on {layout}: {problems:?}"
            );
        }
        // A split bar has neither `Space` nor a slot.
        let split = PAINT
            .replace("KeyW", "Space")
            .replace("wooting/60he-ansi", "wooting/60he-v2-ansi-split");
        assert!(reason("profile/paint.json", &split).contains("keys not in the layout"));
    }

    #[test]
    fn unused_layout_fails() {
        let with_layout = GOOD.replace(
            "\"layers\"",
            "\"layout\": { \"id\": \"wooting/60he-ansi\" }, \"layers\"",
        );
        let why = reason("effect/calm.json", &with_layout);
        assert!(why.contains("must not name a layout"), "{why}");
    }

    #[test]
    fn a_preset_stands_on_a_base_layer() {
        let base = r##"{ "effect": { "type": "wave", "colors": ["#102030", "#405060"] } }"##;
        let ripple = r##"{ "effect": { "type": "ripple", "colors": ["#ffffff"] } }"##;
        let comet =
            r##"{ "effect": { "type": "scene", "scene": "comet", "colors": ["#ffffff"] } }"##;
        let nebula =
            r##"{ "effect": { "type": "scene", "scene": "nebula", "colors": ["#ffffff"] } }"##;
        let hidden = base.replacen('{', "{ \"enabled\": false,", 1);
        let clear = base.replacen('{', "{ \"opacity\": 0.0,", 1);
        let unlit = base.replacen('{', "{ \"brightness\": 0.0,", 1);
        let masked = base.replacen('{', "{ \"mask\": [\"KeyW\"],", 1);
        let preset = |layers: &[&str]| {
            let layers = layers.join(",");
            let schema = if layers.contains("scene") { 4 } else { 2 };
            let layout = if layers.contains("mask") {
                r#""layout": { "id": "wooting/60he-ansi" },"#
            } else {
                ""
            };
            format!(
                r#"{{ "schema": {schema}, "kind": "profile", "name": "Stack", "brightness": 1.0, {layout}
                "layers": [{layers}] }}"#
            )
        };
        for (layers, why) in [
            (vec![ripple], "(Ripple) only lights when a key is pressed"),
            (
                vec![base, ripple],
                "(Ripple) only lights when a key is pressed",
            ),
            (vec![comet], "(Comet) leaves most keys dark"),
            (vec![comet, &hidden], "(Wave) is hidden"),
            (vec![comet, &clear], "(Wave) is hidden"),
            (vec![comet, &unlit], "(Wave) is hidden"),
            (vec![comet, &masked], "(Wave) only covers some keys"),
        ] {
            let text = preset(&layers);
            let said = own_reason("profile/stack.json", &text);
            assert!(said.contains(why), "{layers:?}: {said}");
        }
        // A base may lie higher too, and a base alone is a preset.
        for layers in [
            vec![base],
            vec![nebula],
            vec![ripple, comet, base],
            vec![nebula, base],
        ] {
            let text = preset(&layers);
            let id: PresetId = "profile/stack".parse().unwrap();
            let (_, problems) = check(&[file("profile/stack.json", &text)], &[(id, text.as_str())]);
            assert!(problems.is_empty(), "{layers:?}: {problems:?}");
        }
        // One painted layer passes everything else, and still needs its base.
        let paint = PAINT.replace(
            r##",
                    { "effect": { "type": "static", "colors": ["#102030"] } }"##,
            "",
        );
        assert!(own_reason("profile/paint.json", &paint).contains("only lights the painted keys"));
    }

    #[test]
    fn a_shared_preset_needs_no_base_and_may_not_pass_for_lampkeys() {
        let bare = GOOD.replace("\"static\"", "\"ripple\"");
        let (good, problems) = check(&[file("effect/calm.json", &bare)], &[]);
        assert!(problems.is_empty() && good.len() == 1, "{problems:?}");
        let claimed = GOOD.replace("\"me\"", "\"lamp key\"");
        assert!(reason("effect/calm.json", &claimed).contains("kept for the presets"));
    }

    /// A pull request does not go round what the bot refuses in the form.
    #[test]
    fn a_shared_file_is_held_to_what_the_bot_publishes() {
        let unlit = GOOD.replace("{ \"effect\"", "{ \"brightness\": 0.0, \"effect\"");
        assert!(reason("effect/calm.json", &unlit).contains("Layer 1 gives no light"));
        let dark = GOOD.replace("\"brightness\": 1.0", "\"brightness\": 0.0");
        assert!(reason("effect/calm.json", &dark).contains("brightness of the preset is 0"));
        // The same light under another name, and another light under a name that reads the same: a Cyrillic a.
        let copy = GOOD.replace("Calm", "Quiet");
        let alike = GOOD
            .replace("Calm", "C\u{0430}lm")
            .replace("#102030", "#203040");
        for (second, why) in [(copy, "same lighting"), (alike, "reads like it")] {
            let files = [file("effect/a.json", GOOD), file("effect/b.json", &second)];
            let (_, problems) = check(&files, &[]);
            assert_eq!(problems.len(), 1, "{problems:?}");
            assert_eq!(problems[0].path, "effect/b.json");
            assert!(problems[0].reason.contains(why), "{problems:?}");
        }
        // Beside one of Lampkey's own, the shared file is the one that goes, whichever sorts first.
        let id: PresetId = "effect/z".parse().unwrap();
        let files = [
            file("effect/a.json", &copy_of(GOOD)),
            file("effect/z.json", GOOD),
        ];
        let (_, problems) = check(&files, &[(id, GOOD)]);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].path, "effect/a.json");
    }

    fn copy_of(json: &str) -> String {
        json.replace("Calm", "Quiet")
    }

    #[test]
    fn names_are_unique_ignoring_case() {
        let other = GOOD.replace("Calm", " CALM ");
        let (good, problems) = check(
            &[file("effect/a.json", GOOD), file("effect/b.json", &other)],
            &[],
        );
        assert_eq!(good.len(), 2);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].path, "effect/b.json");
        assert!(problems[0].reason.contains("already used by effect/a"));
    }

    #[test]
    fn built_ins_need_their_file_unchanged_and_few_bytes() {
        let id: PresetId = "effect/calm".parse().unwrap();
        let ok = check(&[file("effect/calm.json", GOOD)], &[(id.clone(), GOOD)]);
        assert!(ok.1.is_empty(), "{:?}", ok.1);

        let crlf = GOOD.replace('\n', "\r\n");
        let ok = check(&[file("effect/calm.json", &crlf)], &[(id.clone(), GOOD)]);
        assert!(ok.1.is_empty(), "line endings do not count: {:?}", ok.1);

        let changed = GOOD.replace("Calm", "Calmer");
        let (_, problems) = check(&[file("effect/calm.json", &changed)], &[(id.clone(), GOOD)]);
        assert!(
            problems[0]
                .reason
                .contains("differs from the copy built into the app")
        );

        let (_, problems) = check(&[], &[(id.clone(), GOOD)]);
        assert!(problems[0].reason.contains("no file"));

        let big = "x".repeat(BUILTIN_LIMIT + 1);
        let (_, problems) = check(&[file("effect/calm.json", GOOD)], &[(id, big.as_str())]);
        assert!(
            problems
                .iter()
                .any(|p| p.reason.contains("over the 131072 byte limit"))
        );
    }
}
