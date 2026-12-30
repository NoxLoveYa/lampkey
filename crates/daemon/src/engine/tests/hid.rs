//! What a brand without a vendor library adds to the engine: boards that are left alone, and a layout no file has.

use super::*;

#[test]
fn a_refused_board_is_listed_with_why_never_written_and_leaves_with_its_plug() {
    let mut odd = board("R", "ansi", LayoutStatus::Exact);
    odd.refused = Some("Lampkey doesn't know this keyboard's firmware");
    let r = Rig::new(vec![board("A", "ansi", LayoutStatus::Exact), odd]);
    r.subscribe();
    r.plug("A");
    r.plug("R");
    assert_eq!(
        r.device("R").status,
        DeviceStatus::Refused("Lampkey doesn't know this keyboard's firmware".into())
    );
    assert_eq!(r.device("R").layout, None);
    r.req(Request::SetStaticColor {
        device: Rig::id("A"),
        color: RED,
    });
    assert_eq!(r.colors("A"), [RED; 4]);
    assert!(r.fake.writes_to("R").is_empty());
    assert_eq!(
        r.req(Request::GetLayout {
            device: Rig::id("R"),
            layout_id: None
        }),
        Response::Error(
            "Fake R: Lampkey doesn't know this keyboard's firmware, so it leaves it alone.".into()
        )
    );
    // It counts as there: nothing is asked again.
    assert!(!r.engine.armed());
    // The tray names a board that is left alone only while no other works.
    let tray = || r.host.tray.lock().unwrap().last().unwrap().status.clone();
    assert!(tray().starts_with("Fake A \u{b7} "), "{}", tray());
    r.unplug("A");
    assert_eq!(tray(), "Fake R \u{b7} Left alone");
    r.events();

    r.unplug("R");
    assert!(!r.devices().iter().any(|d| d.id == Rig::id("R")));
    assert!(r.events().contains(&Event::DeviceRemoved(Rig::id("R"))));
    assert!(tray().starts_with("No keyboard \u{b7} "), "{}", tray());
}

#[test]
fn a_detected_layout_that_no_file_has_is_a_plain_grid_of_the_matrix() {
    let mut new = board("A", "nowhere", LayoutStatus::Exact);
    new.matrix = Some((2, 3));
    let r = Rig::new(vec![new]);
    r.plug("A");
    let dev = r.device("A");
    assert_eq!(dev.status, DeviceStatus::UnknownModel);
    let layout = dev.layout.expect("a grid");
    assert_eq!(layout.id, "generic-2x3");
    assert_eq!(layout.choices.len(), 1);
    r.req(Request::SetStaticColor {
        device: Rig::id("A"),
        color: RED,
    });
    assert_eq!(r.colors("A"), [RED; 6]);
}
