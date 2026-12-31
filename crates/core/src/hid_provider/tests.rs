//! A small sample brand, held to the rules and breaking them, and what the provider does beyond one keyboard.

use std::{collections::BTreeMap, io};

use super::*;
use crate::{
    hid::{AnswerBy, AppId, SendBy, VendorHid},
    testing::{StandBus, StandIn, hid_rules},
};

mod paged;

const A75: (u16, u16) = (0x1234, 0x0075);
const BOARDS: &[AppId] = &[AppId {
    usb: A75,
    model: A75,
}];
/// The only firmware the sample brand knows.
const FIRMWARE: u8 = 3;

const INFO: u8 = 1;
const READ_EFFECT: u8 = 2;
const KEY: u8 = 3;
const EFFECT: u8 = 4;

/// The sample brand, with the mistakes a test gives it.
#[derive(Clone, Copy, Default)]
struct Sample {
    writes_early: bool,
    forgets_restore: bool,
    knows_all: bool,
}

impl HidBrand for Sample {
    /// The effect the board has saved.
    type Board = u8;

    fn hid(&self) -> LightHid {
        LightHid {
            hid: VendorHid {
                usage_page: 0xFF60,
                usage: 0x61,
                input_report: 33,
                feature_report: 33,
                boards: BOARDS,
            },
            send: SendBy::Feature,
            answer: AnswerBy::Input,
        }
    }

    fn greet(&self, _: &HidBoard, port: &mut dyn HidPort) -> io::Result<Greeting<u8>> {
        let firmware = port.ask(&[0, INFO], &|a| a[1] == INFO)?[2];
        if firmware != FIRMWARE && !self.knows_all {
            return Ok(Greeting::Refused(
                "Lampkey doesn't know this keyboard's firmware".into(),
            ));
        }
        if self.writes_early {
            port.ask(&[0, EFFECT, 0], &|a| a[1] == EFFECT)?;
        }
        let effect = port.ask(&[0, READ_EFFECT], &|a| a[1] == READ_EFFECT)?[2];
        Ok(Greeting::Known(Model {
            slug: "a75",
            name: "Acme A75",
            layout: "acme/a75-ansi",
            status: LayoutStatus::Exact,
            matrix: (2, 3),
            max_fps: 30,
            board: effect,
        }))
    }

    fn show(
        &self,
        _: &mut u8,
        link: &mut dyn HidLink,
        layout: &Layout,
        frame: &[Rgb],
    ) -> io::Result<()> {
        for (key, color) in layout.keys.iter().zip(frame) {
            let (row, col) = key.matrix;
            link.send(&[0, KEY, row, col, color.r, color.g, color.b])?;
        }
        Ok(())
    }

    fn restore(&self, effect: &mut u8, link: &mut dyn HidLink) -> io::Result<()> {
        if self.forgets_restore {
            return Ok(());
        }
        link.send(&[0, EFFECT, *effect])
    }
}

/// The sample keyboard: the effect it runs, or the keys that were written over it.
#[derive(Clone, Debug, PartialEq)]
struct Board {
    firmware: u8,
    effect: u8,
    keys: BTreeMap<[u8; 2], [u8; 3]>,
}

fn with_effect(effect: u8) -> Board {
    Board {
        firmware: FIRMWARE,
        effect,
        keys: BTreeMap::new(),
    }
}

/// Every report is acknowledged, those that change the board too.
fn take(board: &mut Board, report: &[u8]) -> Option<Vec<u8>> {
    let command = report[1];
    let value = match command {
        INFO => board.firmware,
        READ_EFFECT => board.effect,
        KEY => {
            let at = report[2..4].try_into().ok()?;
            board.keys.insert(at, report[4..7].try_into().ok()?);
            0
        }
        EFFECT => {
            board.effect = report[2];
            board.keys.clear();
            0
        }
        _ => return None,
    };
    Some(vec![0, command, value])
}

fn stand_in() -> StandIn<Board> {
    StandIn {
        usb: A75,
        known: with_effect(5),
        unknown: Board {
            firmware: FIRMWARE + 1,
            ..with_effect(5)
        },
        other: with_effect(7),
        take,
        sets_mode: |_| false,
    }
}

#[test]
fn the_sample_brand_keeps_the_rules() {
    hid_rules(Sample::default, &stand_in());
}

#[test]
#[should_panic(expected = "the brand wrote to it before it knew it")]
fn a_brand_that_writes_as_it_greets_fails_the_rules() {
    let brand = Sample {
        writes_early: true,
        ..Sample::default()
    };
    hid_rules(move || brand, &stand_in());
}

#[test]
#[should_panic(expected = "does not have its own light after restore")]
fn a_brand_that_does_not_restore_fails_the_rules() {
    let brand = Sample {
        forgets_restore: true,
        ..Sample::default()
    };
    hid_rules(move || brand, &stand_in());
}

#[test]
#[should_panic(expected = "an unknown firmware was not refused")]
fn a_brand_that_takes_any_firmware_as_known_fails_the_rules() {
    let brand = Sample {
        knows_all: true,
        ..Sample::default()
    };
    hid_rules(move || brand, &stand_in());
}

fn provider(bus: &'static StandBus<Board>) -> HidProvider<Sample> {
    HidProvider::new("acme", "Acme", Sample::default(), bus)
}

fn ids(provider: &mut HidProvider<Sample>) -> Vec<String> {
    let list = provider.devices().unwrap();
    list.into_iter().map(|d| d.id.0).collect()
}

fn light(provider: &mut HidProvider<Sample>, id: &str) -> Result<(), ProviderError> {
    let layout = Layout::generic_grid(2, 3);
    let frame = [Rgb::WHITE; 6];
    provider.write_frame(&DeviceId(id.into()), &layout, &frame)
}

#[test]
fn two_of_one_model_keep_their_ids_and_only_the_lit_one_is_written() {
    let bus = StandBus::leak(take);
    bus.plug("a", A75, with_effect(5));
    bus.plug("b", A75, with_effect(6));
    let mut p = provider(bus);
    assert_eq!(ids(&mut p), ["acme:a75:0", "acme:a75:1"]);
    light(&mut p, "acme:a75:1").unwrap();
    assert_eq!((bus.sent("a"), bus.sent("b")), (0, 6));

    bus.unplug("a");
    assert_eq!(ids(&mut p), ["acme:a75:1"], "the other keeps its id");
    assert!(matches!(
        light(&mut p, "acme:a75:0"),
        Err(ProviderError::Disconnected)
    ));
    // In another port it is new to the bus, and takes the number that is free.
    bus.plug("c", A75, with_effect(5));
    let mut now = ids(&mut p);
    now.sort();
    assert_eq!(now, ["acme:a75:0", "acme:a75:1"]);
    drop(p);
    assert_eq!(bus.board("b"), with_effect(6));
    assert_eq!(bus.sent("c"), 0, "never lit, never written");
}

#[test]
fn a_board_left_out_while_another_arrives_is_not_unplugged() {
    let bus = StandBus::leak(take);
    bus.plug("a", A75, with_effect(5));
    let mut p = provider(bus);
    assert_eq!(ids(&mut p), ["acme:a75:0"]);
    bus.hide("a", true);
    assert_eq!(ids(&mut p), ["acme:a75:0"]);
    light(&mut p, "acme:a75:0").unwrap();
    p.release();
    assert_eq!(bus.board("a"), with_effect(5));
}

#[test]
fn a_refused_board_is_asked_again_only_after_a_replug() {
    let bus = StandBus::leak(take);
    bus.plug("a", A75, stand_in().unknown);
    let mut p = provider(bus);
    assert_eq!(ids(&mut p), [""; 0]);
    let asked = bus.reports("a");
    bus.hide("a", true);
    ids(&mut p);
    bus.hide("a", false);
    ids(&mut p);
    assert_eq!(bus.reports("a"), asked);
    assert_eq!(p.refused().len(), 1);

    bus.unplug("a");
    ids(&mut p);
    assert!(p.refused().is_empty());
    // Its firmware was updated meanwhile.
    bus.plug("a", A75, with_effect(5));
    assert_eq!(ids(&mut p), ["acme:a75:0"]);
}

#[test]
fn after_a_replug_the_light_the_board_has_then_is_its_own() {
    // Between two looks, where the bus tells the plug-ins apart; else it has to be seen gone.
    for timed in [true, false] {
        let bus = StandBus::leak(take);
        if !timed {
            bus.untimed();
        }
        bus.plug("a", A75, with_effect(5));
        let mut p = provider(bus);
        ids(&mut p);
        light(&mut p, "acme:a75:0").unwrap();
        bus.unplug("a");
        if !timed {
            ids(&mut p);
        }
        bus.plug("a", A75, with_effect(7));
        assert_eq!(ids(&mut p), ["acme:a75:0"], "timed: {timed}");
        light(&mut p, "acme:a75:0").unwrap();
        p.release();
        assert_eq!(bus.board("a"), with_effect(7), "timed: {timed}");
    }
}
