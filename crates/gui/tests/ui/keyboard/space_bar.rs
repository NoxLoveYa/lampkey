//! The space bar of a 60HE with its 4 lights: the editor draws it as one cap of 4 segments (`Space.n`); the layout check and
//! the page of the single keys, which are about the physical key, draw one `Space` cap.

use std::time::Duration;

use effects::{Compositor, KeyGrid};
use gui::{
    CustomiseTool, CustomiseUi, KeyboardPage, LayersUi, Screen, Stage, app::Tag, client::Incoming,
};
use led_core::{
    DeviceId, EffectKind, EffectSpec, Frame, KeyId, Layer, Layout, Profile, ProfileId, Rgb,
    device::{DeviceStatus, Event, LayoutCheckState},
    ipc::{Request, Response},
    profile::{ActiveProfile, ProfileList},
    switches::{NEUTRAL, SwitchSetting},
};
use slint::{ComponentHandle, Model as _};

use super::{
    desk::{chosen_on_stage, key_at},
    rig::{Rig, device},
};
use crate::support::{click, go, settle, shot_both};

fn layout() -> Layout {
    Layout::from_json(include_str!(
        "../../../../provider-wooting/layouts/wooting/60he-plus-ansi.json"
    ))
    .unwrap()
}

fn slot(n: u8) -> KeyId {
    KeyId::SpaceLed(n)
}

/// The lights of a 60HE+, left to right: none at the switch in the middle.
const LIGHTS: [u8; 4] = [1, 2, 4, 5];

/// The centre of `key` in key units, where the stage takes its points.
fn centre(layout: &Layout, key: KeyId) -> (f32, f32) {
    let [x, y, w, h] = layout.key(key).unwrap().rect;
    (x + w / 2.0, y + h / 2.0)
}

/// What the effects render for `layers` on `layout`: a wave, as the daemon would send it.
fn rendered(layout: &Layout, layers: &[Layer]) -> Frame {
    let grid = KeyGrid::from_layout(layout);
    let t = Duration::from_millis(1100);
    Compositor::new(layers).render(&grid.ctx(t, t, &[])).0
}

fn colors_of(rig: &Rig) -> std::collections::BTreeMap<KeyId, Rgb> {
    rig.app.frame_colors()
}

/// Answers what the GUI asked the daemon until it asks no more.
fn pump(rig: &Rig, layout: &Layout, profile: &Profile, frame: &Frame) {
    settle();
    loop {
        let batch = std::mem::take(&mut *rig.sent.borrow_mut());
        if batch.is_empty() {
            return;
        }
        for (request, tag) in batch {
            let response = match request {
                Request::GetLayout { .. } => Response::Layout(layout.clone()),
                Request::GetFrame { .. } => Response::Frame(frame.clone()),
                Request::ListProfiles => Response::Profiles(ProfileList {
                    skipped: Vec::new(),
                    unread: false,
                    profiles: vec![profile.summary()],
                    active: ActiveProfile {
                        id: profile.id.clone(),
                        unsaved: false,
                    },
                }),
                Request::GetProfile { .. } => Response::Profile(profile.clone()),
                _ => Response::Ok,
            };
            rig.app.handle(Incoming::Reply(tag, response));
        }
        settle();
    }
}

#[test]
fn the_space_bar_is_four_segments_to_paint_and_one_key_on_the_keyboard_screen() {
    let layout = layout();
    let d1 = DeviceId("d1".into());
    let layers = vec![
        Layer::new(EffectSpec::default_for(EffectKind::Paint)),
        Layer::new(EffectSpec::default_for(EffectKind::Wave)),
    ];
    let profile = Profile {
        id: ProfileId::new("space").unwrap(),
        name: "Space".into(),
        layers: layers.clone(),
        fps: None,
        brightness: 1.0,
    };
    let frame = rendered(&layout, &layers);

    let rig = Rig::new(None);
    let jade = SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", NEUTRAL);
    let mut entry = device("d1", "Wooting 60HE", DeviceStatus::Ready, Some(jade));
    entry.layout.as_mut().unwrap().id = layout.id.clone();
    rig.set_device(entry);
    rig.app
        .handle(Incoming::Event(Event::ActiveProfile(ActiveProfile {
            id: profile.id.clone(),
            unsaved: false,
        })));
    go(&rig.window, Screen::Lighting);
    pump(&rig, &layout, &profile, &frame);
    // Every segment is a key of the stage, and a wave gives the bar 4 colours.
    let stage = rig.window.global::<Stage>();
    let at = |key: KeyId| layout.index_of(key).unwrap();
    assert_eq!(stage.get_keys().row_count(), layout.keys.len());
    for (i, n) in LIGHTS.into_iter().enumerate() {
        let key = stage.get_keys().row_data(at(slot(n))).unwrap();
        assert_eq!(key.name, format!("Space bar, part {} of 4", i + 1));
    }
    let wave = colors_of(&rig);
    let bar: Vec<Rgb> = LIGHTS.map(|n| wave[&slot(n)]).to_vec();
    assert!(
        bar.windows(2).all(|w| w[0] != w[1]),
        "a wave gives the bar 4 colours: {bar:?}"
    );
    shot_both("space-bar-wave", &rig.window);

    // Pick on Space.5 takes the colour of that segment (and hands the brush back).
    go(&rig.window, Screen::Customise);
    pump(&rig, &layout, &profile, &frame);
    rig.window.global::<LayersUi>().invoke_choose(0);
    pump(&rig, &layout, &profile, &frame);
    let customise = rig.window.global::<CustomiseUi>();
    customise.invoke_tool_picked(CustomiseTool::Pick);
    let (x, y) = centre(&layout, slot(5));
    stage.invoke_pointer_down(x, y, false, false);
    stage.invoke_pointer_up(x, y);
    let want = wave[&slot(5)];
    assert_eq!(
        customise.get_picked(),
        slint::Color::from_rgb_u8(want.r, want.g, want.b)
    );
    assert_ne!(want, wave[&slot(1)]);
    assert_eq!(customise.get_tool(), CustomiseTool::Brush);

    // A brush across the bar paints its 4 slots and nothing else.
    customise.invoke_colour_edited(210.0, 0.9, 1.0);
    let paint = customise.get_picked();
    let (from, to) = (centre(&layout, slot(1)), centre(&layout, slot(5)));
    stage.invoke_pointer_down(from.0, from.1, false, false);
    stage.invoke_pointer_move(to.0, to.1, true);
    stage.invoke_pointer_up(to.0, to.1);
    let drawn = rig.app.draft_profile().expect("a draft");
    let EffectSpec::Paint { keys } = &drawn.layers[0].effect else {
        panic!("the top layer is the paint layer");
    };
    assert_eq!(
        keys.keys().copied().collect::<Vec<_>>(),
        LIGHTS.map(slot),
        "4 slots, no `Space`"
    );
    let painted = colors_of(&rig);
    for n in LIGHTS {
        let c = painted[&slot(n)];
        assert_eq!(slint::Color::from_rgb_u8(c.r, c.g, c.b), paint, "Space.{n}");
    }
    assert_eq!(
        painted[&KeyId::KeyV],
        wave[&KeyId::KeyV],
        "the neighbours are untouched"
    );

    // The layout check asks for the physical key: one lit `Space` cap.
    let ui = rig.ui();
    let on_stage = || -> Vec<_> { rig.window.global::<Stage>().get_keys().iter().collect() };
    ui.invoke_check();
    let asked = std::mem::take(&mut *rig.sent.borrow_mut());
    assert!(
        asked
            .iter()
            .any(|(r, _)| *r == Request::StartLayoutCheck { device: d1.clone() }),
        "{asked:?}"
    );
    rig.app.handle(Incoming::Reply(
        Tag::CheckStart(d1.clone()),
        Response::LayoutCheck(LayoutCheckState::Step {
            step: 1,
            of: 3,
            key: KeyId::Space,
            layout_id: layout.id.clone(),
        }),
    ));
    rig.app.handle(Incoming::Reply(
        Tag::CheckLayout(d1.clone(), layout.id.clone()),
        Response::Layout(layout.clone()),
    ));
    assert_eq!(rig.app.check_lit(), Some(KeyId::Space));
    settle();
    let check = on_stage();
    assert_eq!(
        check.len(),
        layout.keys.len() - 3,
        "the 4 segments are one cap"
    );
    let lit: Vec<_> = check.iter().filter(|c| c.selected).collect();
    assert_eq!(lit.len(), 1, "one lit cap");
    assert_eq!(lit[0].name, "Space");
    assert_eq!(lit[0].w, 6.25, "the whole bar");
    shot_both("space-bar-check", &rig.window);
    ui.invoke_leave();
    std::mem::take(&mut *rig.sent.borrow_mut());

    // The page of the single keys: one `Space` cap, and another switch on it is stored as `Space`.
    let sw = rig.sw();
    ui.invoke_choose_switch();
    sw.invoke_some_differ();
    let (request, tag) = rig.take().remove(0);
    assert_eq!(tag, Tag::SwitchLayout(d1.clone()));
    assert!(matches!(request, Request::GetLayout { .. }));
    rig.app
        .handle(Incoming::Reply(tag, Response::Layout(layout.clone())));
    settle();
    assert_eq!(ui.get_page(), KeyboardPage::Keys);
    let caps = on_stage();
    assert_eq!(caps.len(), layout.keys.len() - 3);
    assert_eq!(caps.iter().filter(|c| c.name == "Space").count(), 1);
    click(&rig.window, key_at(&rig.window, &layout, slot(4)));
    assert_eq!(
        chosen_on_stage(&rig.window),
        ["Space"],
        "a click on a segment picks the key"
    );
    ui.invoke_keys_choose_switch();
    sw.invoke_pick("wooting/lekker-l60".into());
    assert_eq!(ui.get_keys_groups().row_count(), 1);
    shot_both("space-bar-switches", &rig.window);
    let sent = rig.sent_switch("d1").expect("a setting");
    assert_eq!(
        sent.keys.keys().copied().collect::<Vec<_>>(),
        [KeyId::Space],
        "the switch is on the physical key"
    );
    assert_eq!(sent.keys[&KeyId::Space].id, "wooting/lekker-l60");
}
