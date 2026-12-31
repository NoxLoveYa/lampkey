//! A preset that is tried must never cost the look in use, or its unsaved changes.

use led_core::{EffectSpec, Layer, Profile, ProfileId, Rgb, ipc::Request};

use super::{CANDY, daemon::Rig, settle_all};
use crate::look::{Notice, OnKeyboard};

fn red(red: u8) -> Profile {
    let mut profile = Profile::new(ProfileId::new("any").unwrap(), "Tried");
    profile.layers = vec![Layer::new(EffectSpec::solid(Rgb::new(red, 0, 0)))];
    profile
}

/// The keyboard shows `red(n)`.
fn shows(rig: &Rig, n: u8) -> bool {
    rig.daemon.keyboard().layers == red(n).layers
}

#[test]
fn it_shows_and_the_saved_look_is_back_after_it() {
    let mut rig = Rig::new(&["A", "B"]);
    let before = rig.daemon.get("A").clone();
    rig.do_(|s| s.try_on(red(200)));
    rig.settle();
    assert!(shows(&rig, 200) && rig.session.trying());
    assert_eq!(
        rig.session.shown(),
        Some(&before),
        "the screens keep the look"
    );
    assert!(!rig.session.edited(), "it is no change");
    // On to the next one.
    rig.do_(|s| s.try_on(red(100)));
    rig.settle();
    assert!(shows(&rig, 100));
    rig.do_(|s| s.try_off());
    rig.settle();
    assert_eq!(rig.daemon.keyboard(), &before);
    assert_eq!(rig.daemon.get("A"), &before, "nothing was saved");
    rig.do_(|s| s.try_off());
    assert!(rig.daemon.queue.is_empty(), "there is nothing to take back");
}

#[test]
fn unsaved_changes_come_back_and_stay_on_disk_as_they_were() {
    let mut rig = Rig::new(&["A", "B"]);
    rig.dim(0.5);
    rig.settle();
    rig.do_(|s| s.try_on(red(200)));
    // The window closes in the middle of it: the draft that is written is that of the look.
    rig.do_(|s| s.close());
    rig.settle();
    assert!(shows(&rig, 200));
    rig.do_(|s| s.try_off());
    rig.settle();
    assert_eq!(rig.daemon.keyboard().brightness, 0.5);
    assert_eq!(rig.session.shown().unwrap().brightness, 0.5);
    assert!(rig.session.edited());

    rig.do_(|s| s.try_on(red(200)));
    rig.settle();
    // What the daemon does when the connection ends.
    rig.daemon.preview = None;
    rig.restart();
    assert!(!rig.session.trying());
    assert_eq!(rig.session.shown().unwrap().brightness, 0.5);
    assert_eq!(rig.daemon.keyboard().brightness, 0.5);
}

#[test]
fn changes_that_do_not_show_on_the_keyboard_do_not_appear_there_after_it() {
    let mut rig = Rig::new(&["A"]);
    rig.do_(|s| s.set_live(false));
    rig.dim(0.5);
    rig.do_(|s| s.try_on(red(200)));
    rig.settle();
    assert!(shows(&rig, 200), "asked for, so it shows");
    rig.do_(|s| s.try_off());
    rig.settle();
    assert_eq!(rig.daemon.keyboard().brightness, 1.0);
    assert!(rig.session.edited());
}

#[test]
fn it_is_taken_back_also_when_it_was_only_on_its_way() {
    let mut rig = Rig::new(&["A"]);
    let before = rig.daemon.get("A").clone();
    rig.do_(|s| s.try_on(red(200)));
    rig.do_(|s| s.try_on(red(100)));
    rig.do_(|s| s.try_off());
    rig.settle();
    assert_eq!(rig.daemon.keyboard(), &before);
}

#[test]
fn every_other_choice_ends_it() {
    type Choose = fn(&mut Rig);
    let choices: [(&str, Choose); 4] = [
        ("a look", |rig| rig.use_look("B")),
        ("a preset", |rig| rig.use_preset(CANDY)),
        ("the tray", |rig| {
            let b = rig.daemon.id("B");
            rig.daemon.activate(&b);
        }),
        ("the look that is there", |rig| rig.use_look("A")),
    ];
    for (what, choose) in choices {
        let mut rig = Rig::new(&["A", "B"]);
        rig.do_(|s| s.try_on(red(200)));
        rig.settle();
        choose(&mut rig);
        settle_all(&mut rig);
        assert!(!rig.session.trying(), "{what}");
        assert!(!shows(&rig, 200), "{what}");
        assert!(rig.daemon.preview.is_none(), "{what}");
        assert!(rig.notices.is_empty(), "{what}: {:?}", rig.notices);
    }
}

#[test]
fn an_edit_or_a_save_ends_it_and_is_what_shows() {
    let mut rig = Rig::new(&["A"]);
    rig.dim(0.5);
    rig.do_(|s| s.try_on(red(200)));
    rig.settle();
    rig.dim(0.7);
    rig.settle();
    assert!(!rig.session.trying());
    assert_eq!(rig.daemon.keyboard().brightness, 0.7);
    rig.do_(|s| s.try_on(red(200)));
    rig.settle();
    rig.do_(|s| s.save());
    rig.settle();
    assert!(!rig.session.trying() && !rig.session.edited());
    assert_eq!(rig.daemon.get("A").brightness, 0.7);
    assert_eq!(rig.daemon.keyboard(), rig.daemon.get("A"));
}

#[test]
fn a_refused_one_ends_and_says_why() {
    let mut rig = Rig::new(&["A"]);
    rig.daemon.refuse = Some(|r| matches!(r, Request::PreviewProfile(_)));
    rig.do_(|s| s.try_on(red(200)));
    rig.settle();
    assert!(!rig.session.trying());
    let why = "Couldn't show it on your keyboard: refused";
    assert_eq!(rig.notices, [Notice::Failed(why.into())]);
}

#[test]
fn a_preset_that_could_not_be_used_leaves_the_look_not_what_was_tried() {
    let mut rig = Rig::new(&["A"]);
    let before = rig.daemon.get("A").clone();
    rig.do_(|s| s.try_on(red(200)));
    rig.settle();
    rig.daemon.refuse = Some(|r| matches!(r, Request::ImportProfile { .. }));
    rig.use_preset(CANDY);
    settle_all(&mut rig);
    assert!(matches!(rig.session.on_keyboard(), OnKeyboard::Look(_)));
    assert_eq!(rig.daemon.keyboard(), &before);
}

#[test]
fn nothing_is_tried_while_the_daemon_still_makes_a_look() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    assert!(!rig.session.can_try());
    rig.do_(|s| s.try_on(red(200)));
    settle_all(&mut rig);
    assert!(!rig.session.trying() && rig.session.can_try());
    assert_eq!(rig.daemon.keyboard().name, "Candy");
}
