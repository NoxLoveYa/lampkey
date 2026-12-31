//! Sharing a look: what the page says, and that what goes to the browser is what it showed.

use std::rc::Rc;

use gui::{PresetUi, PresetsUi, Screen, ShareUi};
use led_core::{
    EffectSpec, KeyId, Layer, Rgb,
    ipc::Request,
    preset::{ONLINE_PRESET_LIMIT, Preset, SHARE_FORM_URL},
};
use slint::{ComponentHandle as _, Model as _, platform::Key};

use crate::{
    presets::samples::{STUDIO, YOURS, board, go_to, on_board, open, picture_at},
    support::{
        HEIGHT, StubHost, WIDTH, choose,
        daemon::{Ctx, devices, pid},
        error, nav, press_key, press_text, resize, right_click, settle, shell, shot, shot_both,
    },
};

fn ui(c: &Ctx) -> ShareUi<'_> {
    c.window.global::<ShareUi>()
}

fn share_menu(c: &Ctx) {
    let rows = c.app.look_menu_rows();
    let at = rows.iter().position(|row| row.text == "Share").unwrap();
    c.app.look_menu_picked(at as i32);
    c.pump();
    settle();
}

fn both_sizes(c: &Ctx, name: &str) {
    shot_both(name, &c.window);
    resize(900, 600);
    shot_both(&format!("{name}-900x600"), &c.window);
    resize(WIDTH, HEIGHT);
}

/// What the link puts into the field "Preset" of the form.
fn in_form(url: &str) -> Option<Preset> {
    let text = url.split("&preset=").nth(1)?;
    let mut bytes = Vec::new();
    let mut rest = text.as_bytes();
    while let [first, tail @ ..] = rest {
        rest = tail;
        if *first == b'%' {
            let hex = std::str::from_utf8(&tail[..2]).unwrap();
            bytes.push(u8::from_str_radix(hex, 16).unwrap());
            rest = &tail[2..];
        } else {
            bytes.push(*first);
        }
    }
    let text = String::from_utf8(bytes).unwrap();
    Some(Preset::parse(&text, ONLINE_PRESET_LIMIT).unwrap())
}

#[test]
fn a_look_goes_to_the_form_as_it_was_shown() {
    let c = Ctx::on(Screen::Lighting);
    c.app.use_look(&pid("work"));
    c.pump();
    let layers = c.draft().layers;
    share_menu(&c);
    let ui = ui(&c);
    assert_eq!(nav(&c.window).get_screen(), Screen::Share);
    assert_eq!(ui.get_title(), "Share Work");
    assert_eq!((ui.get_name().as_str(), ui.get_can_send()), ("Work", true));
    assert!(ui.get_sub().contains("your GitHub name"));
    assert!(!ui.get_sub().contains("left out"), "nothing is");
    both_sizes(&c, "share");

    // The name has the focus. Typed as a person does it, through every field.
    let clear = |n: usize| (0..n).for_each(|_| press_key(&c.window, Key::Backspace));
    press_key(&c.window, Key::End);
    clear(4);
    assert_eq!(ui.get_send_tip(), "Give it a name first");
    press_text(&c.window, "Aurora");
    settle();
    assert_eq!(ui.get_name_error(), "That name is already taken.");
    assert!(!ui.get_can_send());
    press_key(&c.window, Key::Tab);
    press_text(&c.window, "Lampkey");
    settle();
    assert_eq!(ui.get_author_error(), "That name is kept for Lampkey.");
    both_sizes(&c, "share-refused");
    ui.invoke_send();
    assert!(c.host.links.borrow().is_empty());
    clear(7);
    press_text(&c.window, "mika");
    // The chips, then "More": Neon has none of its own yet.
    press_key(&c.window, Key::Tab);
    press_text(&c.window, " ");
    press_key(&c.window, Key::Tab);
    press_key(&c.window, Key::Return);
    settle();
    shot("share-tags-dark");
    for _ in 0..3 {
        press_key(&c.window, Key::DownArrow);
    }
    press_key(&c.window, Key::Return);
    settle();
    let chips: Vec<_> = ui.get_chips().iter().map(|c| c.text).collect();
    assert_eq!(chips, ["Calm", "Warm", "Neon"]);
    assert_eq!(
        ui.get_chips_on().iter().collect::<Vec<_>>(),
        [true, false, true]
    );
    press_key(&c.window, Key::Tab);
    press_text(&c.window, "Quiet light for work.");
    settle();
    assert_eq!(ui.get_count(), "21 of 280");
    ui.set_name("Work\u{200b} light".into());
    ui.invoke_edited();
    assert_eq!(ui.get_name(), "Work light", "what nobody can see goes");
    assert!(ui.get_can_send());
    both_sizes(&c, "share-filled");

    ui.invoke_send();
    settle();
    let url = c.host.links.borrow()[0].clone();
    assert!(url.starts_with(SHARE_FORM_URL));
    let shared = in_form(&url).expect("the form is filled");
    assert_eq!(shared.layers, layers);
    assert_eq!(shared.name, "Work light");
    assert_eq!(shared.meta.author.as_deref(), Some("mika"));
    assert_eq!(
        shared.meta.description.as_deref(),
        Some("Quiet light for work.")
    );
    assert_eq!(shared.meta.tags, ["calm", "neon"]);
    assert!(ui.get_sent() && !ui.get_copied());
    assert!(c.host.copied.borrow().as_ref().unwrap().is_empty());
    both_sizes(&c, "share-finish");
    ui.invoke_open_again();
    assert_eq!(c.host.links.borrow().as_slice(), [url.clone(), url]);

    // Back leads to the words, to change one; once more leaves.
    shell(&c.window).invoke_back();
    assert!(!ui.get_sent());
    assert_eq!(ui.get_name(), "Work light");
    ui.invoke_send();
    ui.invoke_done();
    c.pump();
    assert_eq!(nav(&c.window).get_screen(), Screen::Lighting);
    // The words of the same look are still there, and another one starts with the name of the person.
    share_menu(&c);
    assert_eq!(ui.get_description(), "Quiet light for work.");
    assert!(!ui.get_sent());
    press_key(&c.window, Key::Escape);
    assert_eq!(nav(&c.window).get_screen(), Screen::Lighting);
    c.app.use_look(&pid("gaming"));
    c.pump();
    share_menu(&c);
    assert_eq!(
        (ui.get_author().as_str(), ui.get_description().as_str()),
        ("mika", "")
    );
    // Nothing of all that asked the daemon for anything but the looks.
    let asked = c.pump();
    assert!(
        !asked
            .iter()
            .any(|r| matches!(r, Request::SaveProfile { .. })),
        "{asked:?}"
    );
}

/// What leaves this computer is on the screen before the button is pressed: the names as they are.
#[test]
fn the_names_in_the_file_are_said_before_anything_leaves() {
    let c = Ctx::new();
    let board = {
        let mut fake = c.fake.borrow_mut();
        fake.layout = board("60he-plus-ansi");
        fake.devices = devices();
        for look in &mut fake.saved {
            let names = ["Keys of my own", "Night sea"];
            let keys = [(KeyId::KeyW, Rgb::WHITE)].into();
            let mut layers = vec![
                Layer::new(EffectSpec::Paint { keys }),
                Layer::new(EffectSpec::solid(Rgb::new(10, 20, 60))),
            ];
            for (layer, name) in layers.iter_mut().zip(names) {
                layer.name = name.into();
            }
            look.layers = layers;
        }
        fake.layout.model.clone()
    };
    c.pump();
    go_to(&c, Screen::Lighting);
    share_menu(&c);
    let ui = ui(&c);
    let named = format!(
        "layers \u{201c}Keys of my own\u{201d}, \u{201c}Night sea\u{201d}, keyboard \u{201c}{board}\u{201d}."
    );
    for said in [ui.get_sub(), ui.get_sub_short()] {
        assert!(said.ends_with(&named), "{said}");
        assert!(
            said.starts_with("Continue opens GitHub with this look"),
            "{said}"
        );
        assert!(said.contains("once you submit it"), "{said}");
    }
    assert!(!ui.get_copies());
    both_sizes(&c, "share-names");
}

/// Its painted layer is off and it has one at zero strength: what is left paints no key.
const DIMMED: (&str, &str) = (
    "dimmed.json",
    r##"{ "schema": 2, "kind": "profile", "name": "Dimmed",
  "layout": { "id": "wooting/two-he-iso", "name": "Wooting Two HE (ISO)" },
  "brightness": 1.0,
  "layers": [
    { "name": "Arrows", "enabled": false, "effect": { "type": "paint", "keys": { "ArrowUp": "#ffd98a" } } },
    { "name": "Faint", "opacity": 0.0, "effect": { "type": "static", "colors": ["#ff0000"] } },
    { "name": "Low water", "effect": { "type": "static", "colors": ["#0a1c3c"] } }
  ] }"##,
);

/// A layer that is off or has no strength stays here: the line, the names and the link leave it out, and it is said.
#[test]
fn layers_that_do_not_show_are_left_out_and_it_is_said() {
    let said = "Layers that are off or at zero strength are left out.";
    let keys = [(KeyId::KeyW, Rgb::WHITE)].into();
    let mut off = Layer::new(EffectSpec::Paint { keys });
    (off.name, off.enabled) = ("Keys of my own".into(), false);
    let mut sea = Layer::new(EffectSpec::solid(Rgb::new(10, 20, 60)));
    sea.name = "Night sea".into();
    let host = Rc::new(StubHost::default());
    std::fs::create_dir_all(host.presets()).unwrap();
    std::fs::write(host.presets().join(DIMMED.0), DIMMED.1).unwrap();
    let c = Ctx::with_host(host);
    {
        let mut fake = c.fake.borrow_mut();
        fake.layout = board("60he-plus-ansi");
        fake.devices = devices();
        // Before the app first asks for them.
        for look in &mut fake.saved {
            look.layers = vec![off.clone(), sea.clone()];
        }
    }
    c.pump();
    go_to(&c, Screen::Lighting);
    share_menu(&c);
    let ui = ui(&c);
    for sub in [ui.get_sub(), ui.get_sub_short()] {
        assert!(sub.contains(said), "{sub}");
        assert!(
            sub.ends_with("In it: layer \u{201c}Night sea\u{201d}."),
            "{sub}"
        );
    }
    both_sizes(&c, "share-left-out");
    ui.invoke_send();
    let shared = in_form(&c.host.links.borrow()[0]).unwrap();
    assert_eq!((shared.layers, shared.layout), (vec![sea], None));
    ui.invoke_done();

    // An own preset, the same way.
    go_to(&c, Screen::Presets);
    c.window.global::<PresetsUi>().invoke_whose_picked(YOURS);
    settle();
    right_click(&c.window, picture_at(0));
    choose(&c.window, "Share");
    c.pump();
    let sub = ui.get_sub();
    assert!(sub.contains(said), "{sub}");
    assert!(
        sub.ends_with("In it: layer \u{201c}Low water\u{201d}."),
        "{sub}"
    );
    ui.invoke_send();
    let shared = in_form(&c.host.links.borrow()[1]).unwrap();
    let file = Preset::parse(DIMMED.1, ONLINE_PRESET_LIMIT).unwrap();
    assert_eq!(
        (shared.layers, shared.layout),
        (file.layers[2..].to_vec(), None)
    );
}

/// Every key in a colour of its own does not fit a link: it is copied, and only then the form opens.
#[test]
fn a_look_too_long_for_a_link_is_copied_first() {
    let c = Ctx::new();
    let keys: Vec<KeyId> = {
        let mut fake = c.fake.borrow_mut();
        fake.layout = board("60he-plus-ansi");
        fake.devices = devices();
        fake.layout.keys.iter().map(|k| k.id).collect()
    };
    let paint = |shift: u8| {
        let keys = keys.iter().enumerate();
        let keys = keys.map(|(i, &k)| (k, Rgb::new(40 + 3 * i as u8, shift, 200 - 2 * i as u8)));
        Layer::new(EffectSpec::Paint {
            keys: keys.collect(),
        })
    };
    let mut layers: Vec<Layer> = (0..4).map(|i| paint(i * 60)).collect();
    // More names than two lines hold.
    for (i, layer) in layers.iter_mut().enumerate() {
        layer.name = format!("A layer with a name that takes its room, number {i}");
    }
    for look in &mut c.fake.borrow_mut().saved {
        look.layers.clone_from(&layers);
    }
    c.pump();
    go_to(&c, Screen::Lighting);
    share_menu(&c);
    let ui = ui(&c);
    ui.set_name("All keys".into());
    ui.invoke_edited();
    assert!(ui.get_copies(), "the button says that it copies");
    let sub = ui.get_sub();
    assert!(sub.starts_with("The button copies this look and"), "{sub}");
    assert!(sub.contains("number 3\u{201d}"), "{sub}");
    assert!(
        c.host.copied.borrow().as_ref().unwrap().is_empty(),
        "nothing before the click"
    );
    settle();
    both_sizes(&c, "share-too-long");

    // Another program holds the clipboard: no form that asks for what is not there.
    let copied = c.host.copied.borrow_mut().take();
    ui.invoke_send();
    assert!(error(&c.window).starts_with("Couldn't copy the preset."));
    assert!(c.host.links.borrow().is_empty() && !ui.get_sent());
    *c.host.copied.borrow_mut() = copied;

    ui.invoke_send();
    settle();
    let copies = || c.host.copied.borrow().clone().unwrap();
    let shared = Preset::parse(&copies()[0], ONLINE_PRESET_LIMIT).unwrap();
    assert_eq!((shared.name.as_str(), shared.layers), ("All keys", layers));
    assert!(
        in_form(&c.host.links.borrow()[0]).is_none(),
        "the form has the name alone"
    );
    assert!(ui.get_sent() && ui.get_copied());
    assert_eq!(error(&c.window), "");
    both_sizes(&c, "share-copied");
    ui.invoke_copy_again();
    assert_eq!(copies().len(), 2);
}

#[test]
fn an_own_preset_is_shared_with_the_words_it_has() {
    let c = on_board("60he-plus-ansi", &[STUDIO]);
    go_to(&c, Screen::Presets);
    c.window.global::<PresetsUi>().invoke_whose_picked(YOURS);
    settle();
    right_click(&c.window, picture_at(0));
    choose(&c.window, "Share");
    c.pump();
    let ui = ui(&c);
    assert_eq!(nav(&c.window).get_screen(), Screen::Share);
    assert_eq!((ui.get_place(), ui.get_author().as_str()), (1, "kiko"));
    assert_eq!(
        ui.get_description(),
        "Shortcut keys in amber over a slow blue tide."
    );
    ui.invoke_send();
    let shared = in_form(&c.host.links.borrow()[0]).unwrap();
    let file = Preset::parse(STUDIO.1, ONLINE_PRESET_LIMIT).unwrap();
    // Not the keys as they are placed here: everyone places them on the own keyboard.
    assert_eq!((shared.layers, shared.layout), (file.layers, file.layout));
    ui.invoke_done();
    assert_eq!(nav(&c.window).get_screen(), Screen::Presets);

    // From its page too. The light of a preset everyone has is refused before anything opens.
    open(&c, "yours/studio-keys.json");
    let page = c.window.global::<PresetUi>();
    let at = page
        .get_rows()
        .iter()
        .position(|r| r.text == "Share")
        .unwrap();
    page.invoke_picked(at as i32);
    c.pump();
    press_key(&c.window, Key::Escape);
    assert_eq!(nav(&c.window).get_screen(), Screen::Preset);
    open(&c, "effect/candy");
    page.invoke_save();
    c.pump();
    let copy = c
        .app
        .my_looks()
        .into_iter()
        .find(|l| l.name == "Candy")
        .unwrap();
    c.app.use_look(&copy.id);
    c.pump();
    share_menu(&c);
    assert!(ui.get_trouble() && !ui.get_can_send());
    assert!(ui.get_sub().contains("\u{201c}Candy\u{201d}"));
    both_sizes(&c, "share-same-light");
}
