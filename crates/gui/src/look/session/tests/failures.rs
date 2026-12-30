//! What goes wrong: refusals, locked files, late answers and a close in the middle. No order of actions may lose a
//! look, a draft or a file that was there.

use led_core::ipc::{Request, Response};

use super::{
    super::Notice,
    CANDY, FIRE, ORDERS,
    daemon::{Events, Rig},
    preset_on, settle_all,
};

/// Held the way a backup or a virus scanner holds a file: `share` 0 lets nobody else in, 1 lets others read.
#[cfg(windows)]
fn held(path: &std::path::Path, share: u32) -> std::fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    options.read(true).share_mode(share).open(path).unwrap()
}

fn failures(rig: &Rig) -> usize {
    let failed = |n: &&Notice| matches!(n, Notice::Failed(_));
    rig.notices.iter().filter(failed).count()
}

/// A look "A" with a draft that is on disk.
fn dimmed(names: &[&str]) -> Rig {
    let mut rig = Rig::new(names);
    rig.dim(0.4);
    rig.wait();
    rig.settle();
    rig
}

#[test]
fn undo_delete_survives_a_refused_import() {
    let mut rig = dimmed(&["A", "B"]);
    let a = rig.daemon.id("A");
    rig.do_(|s| s.delete(&a));
    rig.settle();
    rig.daemon.refuse = Some(|r| matches!(r, Request::ImportProfile { .. }));
    rig.do_(|s| s.undo_delete());
    rig.settle();
    rig.daemon.refuse = None;
    rig.do_(|s| s.undo_delete());
    rig.settle();
    assert_eq!(rig.looks(), ["A", "B"]);
    assert_eq!(rig.session.shown().unwrap().brightness, 0.4);
}

#[test]
fn edits_of_a_preset_the_daemon_refuses_are_kept_and_asked_for_again() {
    let mut rig = Rig::new(&["A"]);
    rig.daemon.refuse = Some(|r| matches!(r, Request::ImportProfile { .. }));
    rig.use_preset(CANDY);
    rig.dim(0.4);
    rig.settle();
    assert_eq!(rig.session.shown().unwrap().brightness, 0.4);
    rig.daemon.refuse = None;
    rig.do_(|s| s.save());
    rig.settle();
    assert_eq!(rig.daemon.keyboard().brightness, 0.4);
}

#[test]
fn edits_of_a_preset_being_made_survive_a_close() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    rig.dim(0.4);
    rig.lose_replies();
    rig.restart();
    rig.settle();
    let found = rig
        .session
        .looks()
        .iter()
        .any(|p| rig.session.look(&p.id).is_some_and(|l| l.brightness == 0.4));
    assert!(found, "{:?}", rig.looks());
}

/// As `profile_store::set_active`: the switch holds, the error is about `settings.json`.
#[test]
fn presets_are_swept_when_only_the_settings_cannot_be_written() {
    let mut rig = Rig::new(&["A"]);
    for key in [CANDY, FIRE, "effect/glacier", CANDY, FIRE] {
        rig.use_preset(key);
        while let Some((request, tag)) = rig.daemon.queue.front().cloned() {
            let Request::SetActiveProfile { id } = &request else {
                rig.step();
                continue;
            };
            rig.daemon.queue.pop_front();
            rig.daemon.activate(id);
            let why = "cannot save settings.json".into();
            let out = rig.session.reply(tag, Response::Error(why));
            rig.run(out);
            rig.release();
        }
    }
    assert_eq!(rig.daemon.names().len(), 2, "{:?}", rig.daemon.names());
    assert_eq!(failures(&rig), 1, "said once: {:?}", rig.notices);
}

#[test]
fn two_refused_deletes_lose_no_draft() {
    let mut rig = dimmed(&["A", "B", "C"]);
    let (a, b) = (rig.daemon.id("A"), rig.daemon.id("B"));
    rig.use_look("C");
    rig.settle();
    rig.daemon.refuse = Some(|r| matches!(r, Request::DeleteProfile { .. }));
    rig.do_(|s| s.delete(&a));
    rig.do_(|s| s.delete(&b));
    rig.settle();
    assert!(rig.session.not_saved(&a) && rig.draft_file(&a));
}

#[test]
fn a_late_save_answer_leaves_the_next_look_alone() {
    let mut rig = Rig::new(&["A", "B"]);
    let a = rig.daemon.id("A");
    rig.use_look("B");
    rig.settle();
    rig.dim(0.3);
    rig.settle();
    rig.use_look("A");
    rig.settle();
    rig.dim(0.5);
    rig.settle();
    rig.order = Events::Held;
    let mut same = rig.daemon.profiles[&a].clone();
    same.brightness = 0.5;
    rig.daemon.save(same);
    rig.do_(|s| s.save());
    rig.use_look("B");
    rig.settle();
    rig.release();
    rig.settle();
    assert_eq!(rig.session.shown().unwrap().brightness, 0.3);
    assert_eq!(rig.daemon.keyboard().brightness, 0.3);
}

#[test]
fn undo_changes_during_a_save_puts_the_saved_look_back() {
    let mut rig = Rig::new(&["A"]);
    rig.dim(0.5);
    rig.settle();
    rig.do_(|s| s.save());
    rig.step();
    rig.do_(|s| s.undo_changes());
    rig.settle();
    let undone = |n: &Notice| matches!(n, Notice::ChangesUndone { .. });
    assert!(rig.notices.iter().any(undone));
    assert_eq!(rig.session.shown().unwrap().brightness, 1.0);
    assert_eq!(rig.daemon.get("A").brightness, 1.0);
}

#[test]
fn a_rename_during_a_save_holds() {
    let mut rig = Rig::new(&["A"]);
    let a = rig.daemon.id("A");
    rig.dim(0.5);
    rig.settle();
    rig.do_(|s| s.save());
    rig.do_(|s| s.rename(&a, "New"));
    rig.settle();
    assert_eq!(rig.daemon.names(), ["New"]);
}

#[cfg(windows)]
#[test]
fn a_kept_preset_is_not_deleted_when_in_use_was_locked() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    rig.settle();
    assert!(preset_on(&rig).is_some());
    let file = held(&rig.dir.path().join("in-use.json"), 1);
    rig.do_(|s| s.keep());
    rig.settle();
    drop(file);
    // Said that it failed, and nothing else.
    assert_eq!(failures(&rig), 1, "{:?}", rig.notices);
    let kept = |n: &Notice| matches!(n, Notice::Kept { .. });
    assert!(!rig.notices.iter().any(kept));
    rig.use_look("A");
    rig.settle();
    assert_eq!(rig.looks().len(), 2, "{:?}", rig.daemon.names());
}

#[test]
fn a_layer_name_with_a_joined_emoji_keeps_the_draft() {
    let mut rig = Rig::new(&["A"]);
    let a = rig.daemon.id("A");
    let mut draft = crate::draft::Draft::new(rig.session.shown().unwrap().clone());
    draft.rename_layer(0, "\u{1F469}\u{200D}\u{1F4BB} work");
    let mut edited = draft.profile().clone();
    edited.brightness = 0.4;
    let now = rig.now;
    rig.do_(|s| s.edit(edited, now));
    rig.wait();
    rig.restart();
    assert!(rig.session.not_saved(&a), "{:?}", rig.notices);
}

#[cfg(windows)]
#[test]
fn a_draft_that_was_locked_at_the_start_is_not_written_over() {
    let mut rig = dimmed(&["A"]);
    let a = rig.daemon.id("A");
    let path = rig.dir.path().join(format!("drafts/{a}.json"));
    let before = std::fs::read(&path).unwrap();
    let file = held(&path, 0);
    rig.crash_and_restart();
    drop(file);
    rig.dim(0.9);
    rig.wait();
    rig.settle();
    let kept = std::fs::read(path.with_extension("json.bad")).unwrap();
    assert_eq!(kept, before);
}

#[test]
fn a_refused_rename_leaves_a_preset_in_use_a_preset() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    rig.settle();
    let id = rig.daemon.id("Candy");
    rig.daemon.refuse = Some(|r| matches!(r, Request::RenameProfile { .. }));
    rig.do_(|s| s.rename(&id, "Mine"));
    rig.settle();
    assert_eq!(preset_on(&rig), Some("Candy"));
}

#[test]
fn a_look_the_daemon_could_not_read_once_keeps_its_draft() {
    let mut rig = dimmed(&["A", "B"]);
    let a = rig.daemon.id("A");
    // The daemon starts while a.json is locked: it skips the file.
    let b = rig.daemon.id("B");
    rig.daemon.activate(&b);
    let file = rig.daemon.profiles.remove(&a).unwrap();
    rig.daemon.skipped = vec![a.clone()];
    rig.restart();
    rig.settle();
    // Next start it is there again.
    rig.daemon.skipped.clear();
    rig.daemon.profiles.insert(a.clone(), file);
    rig.restart();
    rig.settle();
    assert_eq!(rig.looks(), ["A", "B"]);
    assert!(rig.session.not_saved(&a));
}

#[test]
fn undo_changes_while_a_preset_is_made_can_be_undone() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    rig.dim(0.4);
    rig.do_(|s| s.undo_changes());
    assert!(!rig.session.edited());
    let undone = |n: &Notice| matches!(n, Notice::ChangesUndone { .. });
    assert!(rig.notices.iter().any(undone), "{:?}", rig.notices);
    // The toast is still up when the profile has arrived.
    rig.settle();
    rig.do_(|s| s.restore_changes());
    rig.settle();
    assert_eq!(rig.daemon.keyboard().brightness, 0.4);
    assert!(rig.session.edited());
}

#[test]
fn a_refused_check_forgets_the_second_save() {
    let mut rig = Rig::new(&["A"]);
    rig.dim(0.5);
    rig.settle();
    rig.daemon.refuse = Some(|r| matches!(r, Request::GetProfile { .. }));
    rig.do_(|s| s.save());
    rig.do_(|s| s.save());
    rig.settle();
    rig.daemon.refuse = None;
    rig.do_(|s| s.save());
    rig.step();
    rig.dim(0.7);
    rig.settle();
    // One Save was pressed since: what came after it is not saved.
    assert_eq!(rig.daemon.get("A").brightness, 0.5);
}

#[test]
fn a_preset_the_tray_chose_during_the_sweep_is_not_deleted() {
    let mut rig = Rig::new(&["A"]);
    rig.use_preset(CANDY);
    rig.settle();
    let candy = rig.daemon.id("Candy");
    rig.use_look("A");
    while !matches!(
        rig.daemon.queue.front(),
        Some((Request::DeleteUnused { .. }, _))
    ) {
        assert!(rig.step());
    }
    rig.daemon.activate(&candy);
    rig.settle();
    assert_eq!(rig.daemon.names(), ["A", "Candy"]);
    assert_eq!(rig.daemon.keyboard().name, "Candy");
}

#[test]
fn a_preset_is_said_to_be_on_the_keyboard_only_once_it_is() {
    let mut rig = Rig::new(&["A"]);
    let said = |rig: &Rig| {
        let on = |n: &&Notice| matches!(n, Notice::OnKeyboard { .. });
        rig.notices.iter().filter(on).count()
    };
    rig.use_preset(CANDY);
    rig.do_(|s| s.say_when_on_keyboard("Candy"));
    assert_eq!(said(&rig), 0);
    rig.settle();
    assert_eq!(said(&rig), 1);
    rig.daemon.refuse = Some(|r| matches!(r, Request::ImportProfile { .. }));
    rig.use_preset(FIRE);
    rig.do_(|s| s.say_when_on_keyboard("Fire"));
    rig.settle();
    assert_eq!(said(&rig), 1, "{:?}", rig.notices);
}

/// "Use" on the page of a preset, and what its message offers.
fn use_and_say(rig: &mut Rig, key: &str) {
    rig.use_preset(key);
    let name = rig.session.name().unwrap().to_owned();
    rig.do_(|s| s.say_when_on_keyboard(&name));
}

/// The last message, and whether it has an "Undo".
fn said_last(rig: &Rig) -> (&str, bool) {
    match rig.notices.last() {
        Some(Notice::OnKeyboard { name, undo }) => (name, *undo),
        other => panic!("not said: {other:?}"),
    }
}

#[test]
fn undo_of_use_brings_a_look_back_with_its_unsaved_changes() {
    let mut rig = Rig::new(&["A", "B"]);
    rig.dim(0.5);
    rig.settle();
    use_and_say(&mut rig, CANDY);
    rig.settle();
    assert_eq!(said_last(&rig), ("Candy", true));
    rig.do_(|s| s.undo_use());
    rig.settle();
    assert_eq!(rig.session.name(), Some("A"));
    assert!(rig.session.edited());
    assert_eq!(rig.daemon.keyboard().brightness, 0.5);
    assert_eq!(rig.daemon.get("A").brightness, 1.0, "still not saved");
    assert_eq!(rig.daemon.names(), ["A", "B"], "no Candy is left");
}

/// The preset's profile is deleted once another is on the keyboard: at any moment of that the way back is the same.
#[test]
fn undo_of_use_brings_a_preset_back_at_any_moment() {
    for order in ORDERS {
        for steps in 0..12 {
            let mut rig = Rig::new(&["A"]);
            rig.order = order;
            use_and_say(&mut rig, CANDY);
            settle_all(&mut rig);
            use_and_say(&mut rig, FIRE);
            for _ in 0..steps {
                rig.step();
            }
            rig.do_(|s| s.undo_use());
            settle_all(&mut rig);
            let at = format!("{order:?} after {steps}");
            assert_eq!(preset_on(&rig), Some("Candy"), "{at}");
            assert_eq!(rig.daemon.keyboard().name, "Candy", "{at}");
            assert_eq!(rig.daemon.names(), ["A", "Candy"], "{at}");
            assert_eq!(rig.looks(), ["A"], "{at}: it is not kept");
        }
    }
}

#[test]
fn undo_after_two_quick_uses_goes_to_the_one_before_and_loses_no_draft() {
    for order in ORDERS {
        let mut rig = Rig::new(&["A"]);
        rig.order = order;
        rig.dim(0.5);
        use_and_say(&mut rig, CANDY);
        // Changed before the daemon has made it: a look of the user's from here on.
        rig.dim(0.4);
        use_and_say(&mut rig, FIRE);
        settle_all(&mut rig);
        assert_eq!(said_last(&rig), ("Wildfire", true), "{order:?}");
        rig.do_(|s| s.undo_use());
        settle_all(&mut rig);
        assert_eq!(rig.session.name(), Some("Candy"), "{order:?}");
        assert_eq!(rig.daemon.keyboard().brightness, 0.4, "{order:?}");
        assert_eq!(rig.looks(), ["A", "Candy"], "{order:?}");
        let a = rig.daemon.id("A");
        assert_eq!(rig.session.look(&a).unwrap().brightness, 0.5, "{order:?}");
    }
}

#[test]
fn undo_before_the_daemon_has_made_either_preset() {
    let mut rig = Rig::new(&["A"]);
    use_and_say(&mut rig, CANDY);
    rig.dim(0.4);
    use_and_say(&mut rig, FIRE);
    rig.do_(|s| s.undo_use());
    settle_all(&mut rig);
    assert_eq!(rig.session.name(), Some("Candy"));
    assert_eq!(rig.daemon.keyboard().brightness, 0.4);
}

#[test]
fn undo_of_the_first_use_brings_the_first_run_back() {
    let mut rig = Rig::new(&["Default"]);
    assert!(rig.session.first_run());
    use_and_say(&mut rig, CANDY);
    rig.settle();
    rig.do_(|s| s.undo_use());
    rig.settle();
    assert!(rig.session.first_run());
    assert_eq!(rig.daemon.names(), ["Default"]);
}

#[test]
fn what_is_gone_or_was_there_already_has_no_undo() {
    let mut rig = Rig::new(&["A", "B"]);
    let a = rig.daemon.id("A");
    use_and_say(&mut rig, CANDY);
    // The same card again, before and after the answer.
    use_and_say(&mut rig, CANDY);
    rig.settle();
    use_and_say(&mut rig, CANDY);
    assert_eq!(said_last(&rig), ("Candy", true), "A is still the way back");
    rig.daemon.delete(&a);
    settle_all(&mut rig);
    use_and_say(&mut rig, CANDY);
    assert_eq!(said_last(&rig), ("Candy", false));

    // The tray chose another look and then this one again: the old way back is not offered.
    let mut rig = Rig::new(&["A", "B"]);
    use_and_say(&mut rig, CANDY);
    rig.settle();
    for name in ["B", "Candy"] {
        let id = rig.daemon.id(name);
        rig.daemon.activate(&id);
        settle_all(&mut rig);
    }
    assert_eq!(preset_on(&rig), Some("Candy"));
    use_and_say(&mut rig, CANDY);
    assert_eq!(said_last(&rig), ("Candy", false));
}
