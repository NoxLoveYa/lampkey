//! The rules every brand without a vendor library keeps, and what only this board needs: that the lighting given back
//! is the board's own.

mod board;

use led_core::{
    AppId, BoardId,
    testing::{StandBus, StandIn, hid_rules},
};

use board::{Keyboard, OWN, Slow, answer_of};

use super::*;

const USB: (u16, u16) = (VID, 0x5030);
const LIVE: [u8; 7] = [21, 0, 4, 0, 0, 0, 0];

fn greet(port: &mut Slow) -> Model<Board> {
    let at = HidBoard {
        app: AppId {
            usb: USB,
            model: USB,
        },
        id: BoardId::new("a"),
        arrived: 1,
    };
    match Akko.greet(&at, port).expect("it answers") {
        Greeting::Known(model) => model,
        Greeting::InOurMode { .. } => panic!("taken to be in our mode"),
        Greeting::Refused(why) => panic!("{why}"),
    }
}

#[test]
fn keeps_the_rules() {
    let known = Keyboard::with(OWN);
    let stand = StandIn {
        usb: USB,
        // An RGB 5075 V3, which has another device id.
        unknown: Keyboard {
            device_id: 2753,
            ..known.clone()
        },
        other: Keyboard::with([9, 1, 2, 8, 1, 2, 3]),
        known,
        take: board::take,
        sets_mode: |report| report[1] == packet::SET_LIGHTING,
    };
    hid_rules(|| Akko, &stand);
}

#[test]
fn a_board_left_in_our_mode_gets_the_default_back_and_is_not_set_to_it_again() {
    let bus = StandBus::leak(board::take);
    // As a kill left it, or an unplug while it was lit.
    bus.plug("a", USB, Keyboard::with(LIVE));
    let mut provider = factory().load(None, bus).unwrap();
    let id = provider.devices().unwrap().remove(0).id;
    let layout = Layout::generic_grid(1, 1);
    for _ in 0..2 {
        provider.write_frame(&id, &layout, &[Rgb::WHITE]).unwrap();
    }
    let commands = |command| bus.log("a").iter().filter(|r| r[1] == command).count();
    assert_eq!(commands(packet::SET_LIGHTING), 0);
    assert_eq!(commands(packet::he5075::COLOUR), 1, "only a change is sent");
    provider.release();
    assert_eq!(bus.board("a").lighting, [1, 0, 4, 8, 255, 255, 255]);
}

#[test]
fn the_lighting_given_back_is_neither_an_earlier_answer_nor_the_question() {
    for shows_question in [false, true] {
        let mut port = Slow::new(Keyboard::with(OWN));
        // Read before the user chose another effect on the keyboard.
        port.held = answer_of([9, 0, 1, 7, 1, 2, 3]);
        port.shows_question = shows_question;
        let kept = greet(&mut port).board.own;
        assert_eq!(
            Some(kept),
            Lighting::parse(&answer_of(OWN)),
            "{shows_question}"
        );
    }
}

#[test]
fn a_mode_read_earlier_does_not_stand_for_the_board_now() {
    let mut port = Slow::new(Keyboard::with(OWN));
    let mut model = greet(&mut port);
    // Read while it was in our mode; the user has left it since.
    port.held = answer_of(LIVE);
    Akko.start(&mut model.board, &mut port).unwrap();
    assert_eq!(port.board.lighting, LIVE);
}
