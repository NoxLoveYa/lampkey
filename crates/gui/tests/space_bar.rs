//! The 5-LED space bar of a 60HE in the editor and in the dialogs about the physical key, through the whole GUI,
//! off-screen: the real controller and window, a recording daemon, no OS window and no keyboard. Lighting draws the
//! bar as one cap of 5 segments (`Space.1..5`); the layout check and the per-key switch dialog draw one `Space` cap.
//! Screens go to `crates/gui/target-shots/space-bar-*.png`.
//!
//! One `#[test]` only: a process can set the Slint platform once.

mod switch_rig;

use std::time::Duration;

use effects::{Compositor, KeyGrid};
use gui::{Screen, Tool, app::Tag, client::Incoming};
use led_core::{
    DeviceId, EffectKind, EffectSpec, Frame, KeyId, Layer, Layout, Profile, ProfileId, Rgb,
    device::{DeviceStatus, Event, LayoutCheckState},
    ipc::{Request, Response},
    key::SPACE_LEDS,
    profile::{ActiveProfile, ProfileList},
    switches::{NEUTRAL, SwitchSetting},
};
use slint::Model as _;
use switch_rig::{Rig, device, settle, shot_both};

fn layout() -> Layout {
    Layout::from_json(include_str!(
        "../../provider-wooting/layouts/wooting/60he-plus-ansi.json"
    ))
    .unwrap()
}

fn slot(n: u8) -> KeyId {
    KeyId::SpaceLed(n)
}

/// The centre of `key` in key units, where the canvas callbacks take their points.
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
fn the_space_bar_is_five_segments_in_the_editor_and_one_key_in_the_dialogs() {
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
    let model = rig.model();
    let jade = SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", NEUTRAL);
    let mut entry = device("d1", "Wooting 60HE", DeviceStatus::Ready, Some(jade));
    entry.layout.as_mut().unwrap().id = layout.id.clone();
    rig.set_device(entry);
    rig.app
        .handle(Incoming::Event(Event::ActiveProfile(ActiveProfile {
            id: profile.id.clone(),
            unsaved: false,
        })));
    model.set_screen(Screen::Lighting);
    pump(&rig, &layout, &profile, &frame);
    assert!(model.get_has_keyboard() && model.get_insp_paint());

    // The bar is 5 caps, joined, one legend; a wave gives it 5 colours.
    let caps: Vec<_> = model.get_keys().iter().collect();
    assert_eq!(caps.len(), layout.keys.len());
    let at = |key: KeyId| layout.index_of(key).unwrap();
    let joined: Vec<_> = (1..=SPACE_LEDS)
        .map(|n| (caps[at(slot(n))].join_left, caps[at(slot(n))].join_right))
        .collect();
    assert_eq!(
        joined,
        [
            (false, true),
            (true, true),
            (true, true),
            (true, true),
            (true, false)
        ]
    );
    assert_eq!(
        caps.iter().filter(|c| c.label == "Space").count(),
        1,
        "one legend on the bar"
    );
    assert_eq!(caps[at(slot(3))].label, "Space");
    assert!(
        caps.iter()
            .all(|c| !(c.join_left || c.join_right) || c.w < 1.5)
    );
    let wave = colors_of(&rig);
    let bar: Vec<Rgb> = (1..=SPACE_LEDS).map(|n| wave[&slot(n)]).collect();
    assert!(
        bar.windows(2).all(|w| w[0] != w[1]),
        "a wave gives the bar 5 colours: {bar:?}"
    );
    shot_both("space-bar-wave", &model);

    // Hover names the segment: the legend sits on the third, so the name must not come from it.
    for n in [3, 1, 5] {
        let (x, y) = centre(&layout, slot(n));
        model.invoke_canvas_move(x, y, false);
        assert_eq!(model.get_hover_name(), format!("Space {n}"));
        assert_eq!(
            model.get_hover_hex(),
            format!(
                "#{:02X}{:02X}{:02X}",
                wave[&slot(n)].r,
                wave[&slot(n)].g,
                wave[&slot(n)].b
            ),
            "the colour of that segment"
        );
    }
    let (x, y) = centre(&layout, KeyId::KeyV);
    model.invoke_canvas_move(x, y, false);
    assert_eq!(model.get_hover_name(), "V");
    model.invoke_canvas_leave();

    // The eyedropper on Space.5 picks the colour of that segment (and hands the brush back).
    model.set_tool(Tool::Eyedropper);
    let (x, y) = centre(&layout, slot(5));
    model.invoke_canvas_down(x, y, false, false);
    model.invoke_canvas_up(x, y);
    let want = wave[&slot(5)];
    assert_eq!(
        model.get_picked(),
        slint::Color::from_rgb_u8(want.r, want.g, want.b)
    );
    assert_ne!(want, wave[&slot(1)]);
    assert_eq!(model.get_tool(), Tool::Brush);

    // A brush across the bar paints its 5 slots and nothing else.
    model.set_hue(210.0);
    model.set_sat(0.9);
    model.set_val(1.0);
    model.invoke_color_edited();
    let paint = model.get_picked();
    let (from, to) = (centre(&layout, slot(1)), centre(&layout, slot(5)));
    model.invoke_canvas_down(from.0, from.1, false, false);
    model.invoke_canvas_move(to.0, to.1, true);
    model.invoke_canvas_up(to.0, to.1);
    let drawn = rig.app.draft_profile().expect("a draft");
    let EffectSpec::Paint { keys } = &drawn.layers[0].effect else {
        panic!("the top layer is the paint layer");
    };
    assert_eq!(
        keys.keys().copied().collect::<Vec<_>>(),
        (1..=SPACE_LEDS).map(slot).collect::<Vec<_>>(),
        "5 slots, no `Space`"
    );
    let painted = colors_of(&rig);
    for n in 1..=SPACE_LEDS {
        let c = painted[&slot(n)];
        assert_eq!(slint::Color::from_rgb_u8(c.r, c.g, c.b), paint, "Space.{n}");
    }
    assert_eq!(
        painted[&KeyId::KeyV],
        wave[&KeyId::KeyV],
        "the neighbours are untouched"
    );

    // A held Space sinks all 5 segments; another key sinks only itself.
    rig.app.handle(Incoming::Event(Event::Preview {
        device: d1.clone(),
        frame: frame.clone(),
        keys_down: vec![KeyId::Space],
    }));
    settle();
    let down: Vec<usize> = model
        .get_keys()
        .iter()
        .enumerate()
        .filter(|(_, c)| c.down)
        .map(|(i, _)| i)
        .collect();
    let mut want: Vec<usize> = (1..=SPACE_LEDS).map(|n| at(slot(n))).collect();
    want.sort_unstable();
    assert_eq!(down, want);
    shot_both("space-bar-held", &model);
    rig.app.handle(Incoming::Event(Event::Preview {
        device: d1.clone(),
        frame: frame.clone(),
        keys_down: vec![KeyId::KeyV],
    }));
    settle();
    let down: Vec<_> = model.get_keys().iter().filter(|c| c.down).collect();
    assert_eq!(down.len(), 1);
    rig.app.handle(Incoming::Event(Event::Preview {
        device: d1.clone(),
        frame,
        keys_down: vec![],
    }));

    // The layout check asks for the physical key: one lit `Space` cap.
    model.invoke_start_check("d1".into());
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
    let check: Vec<_> = model.get_check_keys().iter().collect();
    assert_eq!(
        check.len(),
        layout.keys.len() - 4,
        "the 5 segments are one cap"
    );
    let lit: Vec<_> = check.iter().filter(|c| c.lit).collect();
    assert_eq!(lit.len(), 1, "one lit cap");
    assert_eq!(lit[0].label, "Space");
    assert_eq!(lit[0].w, 6.25, "the whole bar");
    assert!(check.iter().all(|c| !c.join_left && !c.join_right));
    shot_both("space-bar-check", &model);
    model.invoke_check_cancel();
    std::mem::take(&mut *rig.sent.borrow_mut());

    // The per-key switch dialog: one `Space` cap, and an override on it is stored as `Space`.
    let sw = rig.sw();
    sw.invoke_open_keys("d1".into());
    let (request, tag) = rig.take().remove(0);
    assert_eq!(tag, Tag::SwitchLayout(d1.clone()));
    assert!(matches!(request, Request::GetLayout { .. }));
    rig.app
        .handle(Incoming::Reply(tag, Response::Layout(layout.clone())));
    assert!(sw.get_keys_open());
    let caps: Vec<_> = sw.get_keys().iter().collect();
    assert_eq!(caps.len(), layout.keys.len() - 4);
    assert_eq!(caps.iter().filter(|c| c.label == "Space").count(), 1);
    let (x, y) = centre(&layout, slot(4));
    sw.invoke_keys_down(x, y, false, false);
    sw.invoke_keys_up(x, y);
    assert_eq!(
        sw.get_selected_count(),
        1,
        "a click on a segment picks the key"
    );
    sw.invoke_choose_for_selected();
    sw.invoke_pick("wooting/lekker-l60".into());
    assert_eq!(sw.get_overrides().row_count(), 1);
    shot_both("space-bar-switches", &model);
    sw.invoke_keys_apply();
    let sent = rig.sent_switch("d1").expect("a setting");
    assert_eq!(
        sent.keys.keys().copied().collect::<Vec<_>>(),
        [KeyId::Space],
        "the override is on the physical key"
    );
    assert_eq!(sent.keys[&KeyId::Space].id, "wooting/lekker-l60");
}
