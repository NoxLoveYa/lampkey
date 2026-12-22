//! Section 5.2 of the design, against the daemon of `daemon.rs`.

mod daemon;

use led_core::ipc::Request;

use self::daemon::{Events, Rig};
use super::{Notice, OnKeyboard};

const CANDY: &str = "effect/candy";
const FIRE: &str = "effect/wildfire";
const ORDERS: [Events; 3] = [Events::BeforeReply, Events::AfterReply, Events::Held];

/// The preset on the keyboard, by name.
fn preset_on(rig: &Rig) -> Option<&str> {
    match rig.session.on_keyboard() {
        OnKeyboard::Preset { name, .. } => Some(name),
        _ => None,
    }
}

fn settle_all(rig: &mut Rig) {
    rig.settle();
    rig.release();
    rig.settle();
}

#[test]
fn a_refused_preview_is_told_unless_the_tray_chose_another_look() {
    let mut rig = Rig::new(&["A", "B"]);
    rig.daemon.refuse = Some(|r| matches!(r, Request::PreviewProfile(_)));
    rig.dim(0.5);
    rig.settle();
    assert_eq!(
        rig.notices,
        [Notice::Failed(
            "The keyboard doesn't show your change: refused".into()
        )]
    );

    let mut rig = Rig::new(&["A", "B"]);
    rig.dim(0.5);
    let b = rig.daemon.id("B");
    rig.daemon.activate(&b);
    settle_all(&mut rig);
    assert_eq!(rig.session.name(), Some("B"));
    assert!(rig.notices.is_empty(), "{:?}", rig.notices);
}

#[test]
fn switching_away_and_back_keeps_the_edits() {
    let mut rig = Rig::new(&["A", "B"]);
    rig.dim(0.5);
    rig.settle();
    assert_eq!(rig.daemon.keyboard().brightness, 0.5);
    rig.use_look("B");
    rig.settle();
    assert_eq!(rig.daemon.keyboard().name, "B");
    assert!(rig.session.not_saved(&rig.daemon.id("A")) && !rig.session.edited());
    rig.use_look("A");
    rig.settle();
    assert_eq!(rig.daemon.keyboard().brightness, 0.5);
    assert_eq!(rig.session.shown().unwrap().brightness, 0.5);
    assert_eq!(
        rig.daemon.get("A").brightness,
        1.0,
        "nothing is saved by itself"
    );
    assert!(rig.notices.is_empty(), "{:?}", rig.notices);
}

#[test]
fn a_preset_then_another_leaves_no_profile_behind() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    rig.settle();
    assert_eq!(rig.daemon.keyboard().name, "Candy");
    assert_eq!((preset_on(&rig), rig.looks()), (Some("Candy"), vec!["A"]));
    rig.use_preset(FIRE);
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A", "Wildfire"]);
    rig.use_preset(FIRE);
    assert!(
        rig.daemon.queue.is_empty(),
        "the same card again does nothing"
    );
    rig.use_look("A");
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A"]);
    assert_eq!(rig.daemon.active, rig.daemon.id("A"));
}

#[test]
fn a_preset_stays_in_use_over_a_restart_and_the_tray_leaves_it_alone() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    rig.settle();
    rig.restart();
    assert_eq!(preset_on(&rig), Some("Candy"));
    assert_eq!(rig.looks(), ["A"]);
    // The tray picks a look: the preset's profile stays until a card is used here.
    let a = rig.daemon.id("A");
    rig.daemon.activate(&a);
    settle_all(&mut rig);
    assert_eq!(rig.session.on_keyboard(), OnKeyboard::Look(&a));
    assert_eq!(rig.daemon.names(), ["A", "Candy"]);
    rig.use_preset(CANDY);
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A", "Candy"], "no second Candy");
    assert_eq!(rig.daemon.keyboard().name, "Candy");
}

#[test]
fn the_first_edit_of_a_preset_keeps_it() {
    let mut rig = Rig::new(&["Candy", "A"]);
    rig.use_preset(CANDY);
    rig.settle();
    assert_eq!(
        rig.session.name(),
        Some("Candy"),
        "the preset's name while in use"
    );
    rig.dim(0.5);
    rig.settle();
    assert_eq!(rig.looks(), ["A", "Candy", "Candy 2"]);
    assert_eq!(rig.session.name(), Some("Candy 2"));
    assert!(rig.session.edited());
    assert_eq!(rig.daemon.keyboard().brightness, 0.5);
    assert_eq!(
        rig.notices,
        [Notice::Kept {
            name: "Candy 2".into(),
            undo: false
        }]
    );
    rig.use_look("A");
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A", "Candy", "Candy 2"]);
}

#[test]
fn an_edit_before_the_profile_exists_is_not_lost() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    rig.dim(0.5);
    // Another card before the reply: the edited one is a look all the same.
    rig.use_look("A");
    rig.settle();
    assert_eq!(rig.looks(), ["A", "Candy"]);
    let candy = rig.daemon.id("Candy");
    assert_eq!(rig.session.look(&candy).unwrap().brightness, 0.5);
    assert!(rig.draft_file(&candy));
    assert_eq!(rig.daemon.keyboard().name, "A");
}

#[test]
fn save_to_my_looks_and_its_undo() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    rig.settle();
    rig.do_(|s| s.save());
    assert_eq!(rig.looks(), ["A", "Candy"]);
    rig.do_(|s| s.undo_keep());
    assert_eq!((preset_on(&rig), rig.looks()), (Some("Candy"), vec!["A"]));
    rig.do_(|s| s.keep());
    rig.use_look("A");
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A", "Candy"]);
}

#[test]
fn a_preset_changed_elsewhere_is_a_look_and_is_not_deleted() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    rig.settle();
    let mut other = rig.daemon.get("Candy").clone();
    other.brightness = 0.3;
    rig.order = Events::Held;
    rig.daemon.save(other);
    // The next card comes before the event: the profile is read before it would be deleted.
    rig.use_look("A");
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A", "Candy"]);
    assert_eq!(rig.looks(), ["A", "Candy"]);
}

#[test]
fn quick_clicks_end_on_the_last_card_whatever_the_order() {
    for order in ORDERS {
        let mut rig = Rig::new(&["A", "B", "C"]);
        rig.order = order;
        rig.use_look("B");
        rig.use_look("C");
        settle_all(&mut rig);
        assert_eq!(rig.session.name(), Some("C"), "{order:?}");
        assert_eq!(rig.daemon.keyboard().name, "C", "{order:?}");

        rig.use_preset(CANDY);
        rig.use_preset(FIRE);
        settle_all(&mut rig);
        assert_eq!(rig.daemon.keyboard().name, "Wildfire", "{order:?}");
        assert_eq!(rig.daemon.names(), ["A", "B", "C", "Wildfire"], "{order:?}");

        rig.use_preset(CANDY);
        rig.step();
        rig.use_preset(FIRE);
        rig.use_preset(CANDY);
        settle_all(&mut rig);
        assert_eq!(rig.daemon.keyboard().name, "Candy", "{order:?}");
        assert_eq!(rig.daemon.names(), ["A", "B", "C", "Candy"], "{order:?}");

        rig.use_preset(FIRE);
        rig.use_look("A");
        settle_all(&mut rig);
        assert_eq!(rig.daemon.names(), ["A", "B", "C"], "{order:?}");
        assert_eq!(rig.daemon.keyboard().name, "A", "{order:?}");
        assert_eq!(preset_on(&rig), None, "{order:?}");
    }
}

#[test]
fn a_late_word_from_the_tray_does_not_undo_a_newer_click() {
    let mut rig = Rig::new(&["A", "B", "C"]);
    rig.order = Events::Held;
    let b = rig.daemon.id("B");
    rig.daemon.activate(&b);
    rig.use_look("C");
    settle_all(&mut rig);
    assert_eq!(rig.session.name(), Some("C"));
    rig.daemon.activate(&b);
    settle_all(&mut rig);
    assert_eq!(
        rig.session.name(),
        Some("B"),
        "a switch after the click is followed"
    );
}

#[test]
fn a_draft_is_restored_after_a_restart() {
    let mut rig = Rig::new(&["A", "B"]);
    rig.dim(0.5);
    rig.settle();
    let a = rig.daemon.id("A");
    assert!(!rig.draft_file(&a), "not before 500 ms");
    assert!(rig.session.next_write().is_some());
    rig.wait();
    assert!(rig.draft_file(&a) && rig.session.next_write().is_none());
    rig.crash_and_restart();
    assert!(rig.session.edited());
    assert_eq!(rig.daemon.keyboard().brightness, 0.5);
    // Edited back by hand: nothing is unsaved.
    rig.dim(1.0);
    rig.settle();
    assert!(!rig.session.edited() && !rig.draft_file(&a));
    assert!(rig.daemon.preview.is_none());
    // Closing writes at once.
    rig.dim(0.7);
    rig.restart();
    assert_eq!(rig.session.shown().unwrap().brightness, 0.7);
}

#[test]
fn save_while_a_write_is_pending() {
    let mut rig = Rig::new(&["A"]);
    let a = rig.daemon.id("A");
    rig.dim(0.5);
    rig.do_(|s| s.save());
    rig.settle();
    rig.wait();
    assert_eq!(rig.daemon.get("A").brightness, 0.5);
    assert!(!rig.session.edited() && !rig.draft_file(&a));
    assert!(rig.daemon.preview.is_none());
}

#[test]
fn edits_and_saves_while_a_save_is_on_its_way() {
    let mut rig = Rig::new(&["A"]);
    rig.dim(0.5);
    rig.do_(|s| s.save());
    rig.settle();
    rig.dim(0.6);
    rig.do_(|s| s.save());
    // The check is answered, the save is on its way.
    while !matches!(rig.daemon.queue.front(), Some((Request::SaveProfile(_), _))) {
        assert!(rig.step());
    }
    rig.dim(0.4);
    rig.settle();
    assert_eq!(rig.daemon.get("A").brightness, 0.6);
    assert!(rig.session.edited());
    assert_eq!(rig.daemon.keyboard().brightness, 0.4);
    rig.do_(|s| s.save());
    rig.dim(0.3);
    rig.do_(|s| s.save());
    rig.settle();
    assert_eq!(
        rig.daemon.get("A").brightness,
        0.3,
        "the second Save is not lost"
    );
    assert!(!rig.session.edited());
    assert!(rig.notices.is_empty(), "{:?}", rig.notices);
}

#[test]
fn undo_changes_and_the_undo_of_its_toast() {
    let mut rig = Rig::new(&["A"]);
    let a = rig.daemon.id("A");
    rig.dim(0.5);
    rig.wait();
    rig.settle();
    rig.do_(|s| s.undo_changes());
    rig.settle();
    assert!(!rig.session.edited() && !rig.draft_file(&a));
    assert_eq!(rig.daemon.keyboard().brightness, 1.0);
    assert_eq!(rig.notices, [Notice::ChangesUndone { name: "A".into() }]);
    rig.do_(|s| s.restore_changes());
    rig.settle();
    assert!(rig.session.edited() && rig.draft_file(&a));
    assert_eq!(rig.daemon.keyboard().brightness, 0.5);
}

#[test]
fn edits_stay_off_the_keyboard_when_it_is_asked() {
    let mut rig = Rig::new(&["A"]);
    rig.dim(0.5);
    rig.settle();
    rig.do_(|s| s.set_live(false));
    rig.settle();
    assert!(rig.daemon.preview.is_none());
    rig.dim(0.4);
    rig.settle();
    assert!(rig.daemon.preview.is_none());
    rig.do_(|s| s.set_live(true));
    rig.settle();
    assert_eq!(rig.daemon.keyboard().brightness, 0.4);
}

#[test]
fn a_look_changed_elsewhere_is_never_overwritten() {
    // With the news and before it.
    for order in [Events::AfterReply, Events::Held] {
        let mut rig = Rig::new(&["A"]);
        rig.dim(0.5);
        rig.wait();
        rig.settle();
        rig.order = order;
        let mut other = rig.daemon.get("A").clone();
        other.brightness = 0.2;
        rig.daemon.save(other);
        rig.settle();
        rig.do_(|s| s.save());
        settle_all(&mut rig);
        assert_eq!(rig.daemon.get("A").brightness, 0.2, "{order:?}");
        assert_eq!(rig.daemon.get("A 2").brightness, 0.5, "{order:?}");
        assert_eq!(rig.session.name(), Some("A 2"));
        assert_eq!(rig.daemon.keyboard().name, "A 2");
        assert!(!rig.session.not_saved(&rig.daemon.id("A")));
        assert!(!rig.draft_file(&rig.daemon.id("A")));
        assert_eq!(
            rig.notices,
            [
                Notice::ChangedElsewhere { name: "A".into() },
                Notice::SavedAsNew { name: "A 2".into() }
            ]
        );
    }
}

#[test]
fn a_rename_elsewhere_keeps_the_draft() {
    let mut rig = Rig::new(&["A"]);
    rig.dim(0.5);
    rig.settle();
    let mut other = rig.daemon.get("A").clone();
    other.name = "Desk".into();
    rig.daemon.save(other);
    settle_all(&mut rig);
    assert_eq!(rig.session.name(), Some("Desk"));
    rig.do_(|s| s.save());
    rig.settle();
    assert_eq!(
        (rig.daemon.names(), rig.daemon.get("Desk").brightness),
        (vec!["Desk"], 0.5)
    );
    assert!(rig.notices.is_empty(), "{:?}", rig.notices);
}

#[test]
fn a_draft_whose_look_was_deleted_becomes_a_look() {
    for while_closed in [true, false] {
        let mut rig = Rig::new(&["A", "B"]);
        rig.dim(0.5);
        rig.wait();
        rig.settle();
        let a = rig.daemon.id("A");
        if while_closed {
            rig.daemon.delete(&a);
            rig.restart();
        } else {
            rig.daemon.delete(&a);
            settle_all(&mut rig);
        }
        assert_eq!(rig.daemon.names(), ["A", "B"], "{while_closed}");
        assert_eq!(rig.daemon.get("A").brightness, 0.5);
        assert!(!rig.draft_file(&a) && !rig.session.not_saved(&a));
        assert_eq!(rig.daemon.keyboard().name, "B");
        assert_eq!(rig.notices, [Notice::DeletedElsewhere { name: "A".into() }]);
    }
}

#[test]
fn a_broken_draft_file_is_said_and_set_aside() {
    let mut rig = Rig::new(&["A"]);
    std::fs::create_dir_all(rig.dir.path().join("drafts")).unwrap();
    std::fs::write(rig.dir.path().join("drafts/p1.json"), "{").unwrap();
    rig.restart();
    assert_eq!(
        rig.notices,
        [Notice::DraftUnreadable {
            file: "p1.json".into()
        }]
    );
    assert!(!rig.session.edited());
    assert!(rig.dir.path().join("drafts/p1.json.bad").exists());
}

#[test]
fn a_failed_write_keeps_the_draft_in_memory_and_says_so() {
    let mut rig = Rig::new(&["A"]);
    // A file where the folder should be.
    let drafts = rig.dir.path().join("drafts");
    std::fs::write(&drafts, "").unwrap();
    rig.dim(0.5);
    rig.wait();
    rig.dim(0.4);
    rig.wait();
    assert!(matches!(
        rig.notices.as_slice(),
        [Notice::DraftNotWritten { name, .. }] if name == "A"
    ));
    assert_eq!(rig.session.shown().unwrap().brightness, 0.4);
    std::fs::remove_file(&drafts).unwrap();
    rig.do_(|s| s.close());
    assert!(rig.draft_file(&rig.daemon.id("A")));
}

#[test]
fn delete_a_look_then_undo() {
    let mut rig = Rig::new(&["A", "B", "C"]);
    rig.use_look("B");
    rig.settle();
    rig.dim(0.5);
    rig.settle();
    let b = rig.daemon.id("B");
    rig.do_(|s| s.delete(&b));
    assert_eq!(rig.looks(), ["A", "C"]);
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A", "C"]);
    assert_eq!(rig.daemon.keyboard().name, "C", "the next one takes over");
    assert!(!rig.draft_file(&b));
    rig.do_(|s| s.undo_delete());
    rig.settle();
    assert_eq!(rig.looks(), ["A", "B", "C"]);
    assert_eq!(rig.session.name(), Some("B"));
    assert!(rig.session.edited());
    assert_eq!(rig.daemon.keyboard().brightness, 0.5);
    assert_eq!(rig.daemon.get("B").brightness, 1.0);

    // One that is not on the keyboard.
    let a = rig.daemon.id("A");
    rig.do_(|s| s.delete(&a));
    rig.settle();
    rig.do_(|s| s.undo_delete());
    rig.settle();
    assert_eq!(rig.looks(), ["A", "B", "C"]);
    assert_eq!(rig.session.name(), Some("B"));
}

#[test]
fn after_the_last_look_warm_white_is_in_use() {
    let mut rig = Rig::new(&["Mine"]);
    let mine = rig.daemon.id("Mine");
    rig.do_(|s| s.delete(&mine));
    assert_eq!(preset_on(&rig), Some("Warm white"));
    assert!(rig.looks().is_empty());
    rig.settle();
    assert_eq!(rig.daemon.names(), ["Warm white"]);
    assert!(rig.looks().is_empty() && !rig.session.first_run());
    rig.do_(|s| s.undo_delete());
    rig.settle();
    assert_eq!(rig.daemon.names(), ["Mine"]);
    assert_eq!(rig.session.name(), Some("Mine"));
}

#[test]
fn undo_before_the_last_look_left_the_daemon() {
    let mut rig = Rig::new(&["Mine"]);
    let mine = rig.daemon.id("Mine");
    rig.do_(|s| s.delete(&mine));
    rig.do_(|s| s.undo_delete());
    rig.settle();
    assert_eq!(rig.daemon.names(), ["Mine"]);
    assert_eq!(rig.daemon.id("Mine"), mine, "it never left");
    assert_eq!(rig.daemon.keyboard().name, "Mine");
}

#[test]
fn what_the_daemon_refuses_is_put_back_and_said() {
    let mut rig = Rig::new(&["A", "B"]);
    rig.dim(0.5);
    rig.settle();
    let a = rig.daemon.id("A");
    rig.daemon.refuse = Some(|r| matches!(r, Request::DeleteProfile { .. }));
    rig.do_(|s| s.delete(&a));
    rig.settle();
    assert_eq!(rig.looks(), ["A", "B"]);
    assert!(rig.session.not_saved(&a) && rig.draft_file(&a));

    rig.daemon.refuse = Some(|r| matches!(r, Request::SaveProfile(_)));
    rig.use_look("A");
    rig.do_(|s| s.save());
    rig.settle();
    assert!(rig.session.edited());

    rig.daemon.refuse = Some(|r| matches!(r, Request::ImportProfile { .. }));
    rig.use_preset(CANDY);
    rig.settle();
    assert_eq!(rig.session.name(), Some("A"));
    let refused = rig
        .notices
        .iter()
        .filter(|n| **n == Notice::Failed("refused".into()));
    assert_eq!(refused.count(), 3, "{:?}", rig.notices);
}

#[test]
fn the_daemon_goes_away_and_comes_back() {
    let mut rig = Rig::new(&["A", "B"]);
    rig.dim(0.5);
    rig.settle();
    rig.disconnect();
    rig.dim(0.4);
    let b = rig.daemon.id("B");
    rig.do_(|s| s.delete(&b));
    rig.do_(|s| s.save());
    assert_eq!(rig.notices, [Notice::NotConnected, Notice::NotConnected]);
    rig.wait();
    rig.connect();
    assert_eq!(rig.daemon.keyboard().brightness, 0.4);
    assert_eq!(rig.looks(), ["A", "B"]);

    rig.disconnect();
    rig.use_look("B");
    rig.connect();
    assert_eq!(rig.daemon.keyboard().name, "B");
    assert!(rig.session.not_saved(&rig.daemon.id("A")));

    // Gone while a preset is on its way.
    rig.use_preset(CANDY);
    rig.disconnect();
    rig.connect();
    assert_eq!(rig.daemon.keyboard().name, "Candy");
    assert_eq!(rig.daemon.names(), ["A", "B", "Candy"]);
}

#[test]
fn a_crash_after_the_profile_was_made_leaves_an_extra_look() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    // The daemon makes it; the process dies before it hears of it.
    rig.lose_replies();
    rig.crash_and_restart();
    assert_eq!(rig.looks(), ["A", "Candy"]);
    rig.use_preset(FIRE);
    rig.settle();
    rig.use_look("A");
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A", "Candy"]);
}

#[test]
fn a_crash_before_the_last_preset_was_deleted_loses_nothing() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    rig.settle();
    rig.use_preset(FIRE);
    // Made and used, then the process dies: Candy is still there.
    rig.step();
    rig.step();
    rig.crash_and_restart();
    assert_eq!(rig.daemon.names(), ["A", "Candy", "Wildfire"]);
    assert_eq!(
        (preset_on(&rig), rig.looks()),
        (Some("Wildfire"), vec!["A"])
    );
    rig.use_look("A");
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A"]);
}

#[test]
fn on_a_first_run_the_untouched_default_is_in_use() {
    let mut rig = Rig::new(&["Default"]);
    assert!(rig.session.first_run() && rig.looks().is_empty());
    rig.restart();
    assert!(rig.session.first_run(), "still so at the next start");
    rig.use_preset(CANDY);
    rig.settle();
    assert_eq!(rig.daemon.names(), ["Candy"]);
    assert!(!rig.session.first_run());

    // With another look beside it, "Default" is the user's, also once it is the only one.
    let mut rig = Rig::new(&["Default", "Work"]);
    let work = rig.daemon.id("Work");
    rig.do_(|s| s.delete(&work));
    rig.settle();
    rig.restart();
    assert!(!rig.session.first_run());
    assert_eq!(rig.looks(), ["Default"]);
}

#[test]
fn deleting_a_preset_in_use_goes_to_a_look() {
    let mut rig = Rig::new(&["A", "B"]);
    rig.use_preset(CANDY);
    rig.settle();
    let candy = rig.daemon.id("Candy");
    rig.do_(|s| s.delete(&candy));
    rig.do_(|s| s.delete(&candy));
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A", "B"]);
    assert_eq!(rig.session.name(), Some("A"));
    rig.do_(|s| s.undo_delete());
    rig.settle();
    assert_eq!(rig.looks(), ["A", "B", "Candy"]);
}

#[test]
fn an_edit_back_to_the_old_value_during_a_save_is_kept() {
    let mut rig = Rig::new(&["A"]);
    rig.dim(0.5);
    rig.do_(|s| s.save());
    while !matches!(rig.daemon.queue.front(), Some((Request::SaveProfile(_), _))) {
        assert!(rig.step());
    }
    rig.dim(1.0);
    rig.settle();
    assert_eq!(rig.daemon.get("A").brightness, 0.5);
    assert_eq!(rig.session.shown().unwrap().brightness, 1.0);
    assert!(rig.session.edited());
    assert_eq!(rig.daemon.keyboard().brightness, 1.0);
}
#[test]
fn new_look_and_rename() {
    let mut rig = Rig::new(&["A"]);
    rig.do_(|s| s.new_look("  Night  "));
    rig.settle();
    assert_eq!(rig.looks(), ["A", "Night"]);
    assert_eq!(rig.daemon.keyboard().name, "Night");
    let night = rig.daemon.id("Night");
    rig.dim(0.5);
    rig.do_(|s| s.rename(&night, "Late"));
    rig.settle();
    assert_eq!(rig.session.name(), Some("Late"));
    assert!(rig.session.edited());
    rig.do_(|s| s.rename(&night, "  "));
    assert!(matches!(rig.notices.as_slice(), [Notice::Failed(_)]));
}

#[test]
fn a_value_saved_earlier_and_written_again_elsewhere_is_not_overwritten() {
    let mut rig = Rig::new(&["A"]);
    rig.dim(0.5);
    rig.do_(|s| s.save());
    rig.settle();
    let mine = rig.daemon.get("A").clone();
    let mut other = mine.clone();
    other.brightness = 0.2;
    rig.daemon.save(other);
    settle_all(&mut rig);
    rig.dim(0.7);
    rig.settle();
    // The other window goes back to what was saved from here: still a change since these edits began.
    rig.daemon.save(mine);
    settle_all(&mut rig);
    rig.do_(|s| s.save());
    settle_all(&mut rig);
    assert_eq!(rig.daemon.get("A").brightness, 0.5);
    assert_eq!(rig.daemon.get("A 2").brightness, 0.7);
}

#[test]
fn saves_of_a_stale_look_make_one_new_look() {
    let mut rig = Rig::new(&["A"]);
    rig.dim(0.5);
    rig.settle();
    let mut other = rig.daemon.get("A").clone();
    other.brightness = 0.2;
    rig.daemon.save(other);
    settle_all(&mut rig);
    rig.do_(|s| s.save());
    rig.do_(|s| s.save());
    rig.step();
    rig.do_(|s| s.save());
    settle_all(&mut rig);
    assert_eq!(rig.daemon.names(), ["A", "A 2"]);

    // Saved elsewhere with the very same changes: nothing is left to save.
    rig.use_look("A");
    rig.settle();
    rig.dim(0.4);
    rig.settle();
    let mut same = rig.session.shown().unwrap().clone();
    same.brightness = 0.4;
    rig.order = Events::Held;
    rig.daemon.save(same);
    rig.do_(|s| s.save());
    settle_all(&mut rig);
    assert_eq!(rig.daemon.names(), ["A", "A 2"]);
    assert!(!rig.session.edited());
}

#[test]
fn a_save_whose_reply_was_lost_is_not_a_change_from_elsewhere() {
    let mut rig = Rig::new(&["A"]);
    rig.dim(0.5);
    rig.do_(|s| s.save());
    while !matches!(rig.daemon.queue.front(), Some((Request::SaveProfile(_), _))) {
        assert!(rig.step());
    }
    rig.dim(0.4);
    rig.lose_replies();
    rig.disconnect();
    rig.connect();
    rig.do_(|s| s.save());
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A"]);
    assert_eq!(rig.daemon.get("A").brightness, 0.4);
    assert!(rig.notices.is_empty(), "{:?}", rig.notices);
}

#[test]
fn the_last_look_stays_deleted_over_a_reconnect() {
    let mut rig = Rig::new(&["Mine"]);
    let mine = rig.daemon.id("Mine");
    rig.do_(|s| s.delete(&mine));
    rig.disconnect();
    let out = rig.session.connected();
    rig.run(out);
    while rig.step() {
        assert!(rig.looks().is_empty(), "{:?}", rig.looks());
    }
    assert_eq!(rig.daemon.names(), ["Warm white"]);
}
