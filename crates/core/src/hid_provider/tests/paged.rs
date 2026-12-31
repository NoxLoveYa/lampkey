//! A second sample brand, for a board that answers by feature report and is lit through pages of an effect it has to
//! be set to first, as the Akko TAC75 HE of issue 6 is. Its ids, commands, checksum and pages are made up.

use std::{thread, time::Duration};

use super::*;

const ID: (u16, u16) = (0x1234, 0x0080);
const BOARDS: &[AppId] = &[AppId { usb: ID, model: ID }];
/// What the board calls its model, and the only firmware of it that the brand knows.
const MODEL: u16 = 1234;
const FIRMWARE: u8 = 7;

const INFO: u8 = 0x81;
const READ_EFFECT: u8 = 0x82;
const SET_EFFECT: u8 = 0x02;
const PAGE: u8 = 0x05;

/// The rows and columns of the light matrix.
const MATRIX: (u8, u8) = (4, 8);
/// The bytes of a page of live colours, four a light: a phase and the colour.
const DATA: usize = 56;
const PAGES: usize = 3;
const FIRST_PAGE: u8 = 12;
/// A phase that the effect does not move on, so a light stays as it was written.
const STEADY: u8 = 9;
/// A page that did not change goes again with this many frames, in case it was lost.
const AGAIN: u8 = 20;
/// After a page, or the board drops the next.
const GAP: Duration = Duration::from_millis(2);

/// An effect: mode, speed, brightness, flags, red, green, blue.
type Effect = [u8; 7];
/// The effect that shows the pages.
const LIVE: Effect = [3, 0, 4, 8, 0, 0, 0];
/// The effect a board comes with.
const DEFAULT: Effect = [1, 2, 4, 0, 255, 255, 255];

/// Where the checksum of a command is, after the report id. It covers all that comes before it.
fn sum_at(command: u8) -> usize {
    if command == SET_EFFECT { 8 } else { 7 }
}

fn checksum(bytes: &[u8]) -> u8 {
    !bytes.iter().fold(0, |sum: u8, b| sum.wrapping_add(*b))
}

/// The report id 0 and 64 bytes: the command with its arguments, the checksum, and `data` from the ninth byte.
fn report(head: &[u8], data: &[u8]) -> [u8; 65] {
    let mut report = [0; 65];
    report[1..=head.len()].copy_from_slice(head);
    let at = sum_at(head[0]);
    report[1 + at] = checksum(&report[1..=at]);
    report[9..9 + data.len()].copy_from_slice(data);
    report
}

fn set(link: &mut dyn HidLink, effect: Effect) -> io::Result<()> {
    let mut head = [SET_EFFECT; 8];
    head[1..].copy_from_slice(&effect);
    link.send(&report(&head, &[]))
}

/// The sample brand, with the mistakes a test gives it.
#[derive(Clone, Copy, Default)]
struct Paged {
    sets_mode_each_frame: bool,
    sets_mode_once_a_board: bool,
    forgets_pages_on_restore: bool,
    restores_only_after_a_frame: bool,
}

/// What it keeps of a board.
struct Own {
    effect: Effect,
    /// Each page as it last went on this link, and how many frames ago.
    sent: [Option<([u8; DATA], u8)>; PAGES],
    /// For `sets_mode_once_a_board`.
    on: bool,
}

impl HidBrand for Paged {
    type Board = Own;

    fn hid(&self) -> LightHid {
        LightHid {
            hid: VendorHid {
                usage_page: 0xFFFF,
                usage: 2,
                input_report: 0,
                feature_report: 65,
                boards: BOARDS,
            },
            send: SendBy::Feature,
            answer: AnswerBy::Feature {
                after: Duration::from_millis(50),
            },
        }
    }

    fn greet(&self, _: &HidBoard, port: &mut dyn HidPort) -> io::Result<Greeting<Own>> {
        let info = port.ask(&report(&[INFO], &[]), &|a| a[1] == INFO)?;
        if (u16::from_le_bytes([info[2], info[3]]), info[4]) != (MODEL, FIRMWARE) {
            return Ok(Greeting::Refused(
                "Lampkey doesn't know this keyboard's firmware".into(),
            ));
        }
        let answer = port.ask(&report(&[READ_EFFECT], &[]), &|a| a[1] == READ_EFFECT)?;
        let mut effect = Effect::default();
        effect.copy_from_slice(&answer[2..9]);
        // Ours, which the board saved: a crash, a power cut or an unplug left it. What it had before is lost.
        if effect == LIVE {
            effect = DEFAULT;
        }
        Ok(Greeting::Known(Model {
            slug: "p32",
            name: "Acme P32",
            layout: "acme/p32-ansi",
            status: LayoutStatus::Exact,
            matrix: MATRIX,
            max_fps: 20,
            board: Own {
                effect,
                sent: [None; PAGES],
                on: false,
            },
        }))
    }

    fn start(&self, own: &mut Own, link: &mut dyn HidLink) -> io::Result<()> {
        if self.sets_mode_once_a_board {
            return Ok(());
        }
        // Setting the effect empties its pages, so every one has to go again.
        if !self.forgets_pages_on_restore {
            own.sent = [None; PAGES];
        }
        set(link, LIVE)
    }

    fn show(
        &self,
        own: &mut Own,
        link: &mut dyn HidLink,
        layout: &Layout,
        frame: &[Rgb],
    ) -> io::Result<()> {
        if self.sets_mode_each_frame || self.sets_mode_once_a_board && !own.on {
            set(link, LIVE)?;
            own.on = true;
        }
        let mut live = [0; PAGES * DATA];
        for light in live.chunks_mut(4) {
            light[0] = STEADY;
        }
        for (key, color) in layout.keys.iter().zip(frame) {
            let (row, col) = key.matrix;
            let at = 4 * (usize::from(row) * usize::from(MATRIX.1) + usize::from(col));
            live[at + 1..at + 4].copy_from_slice(&[color.r, color.g, color.b]);
        }
        let pages = live.as_chunks::<DATA>().0.iter().zip(&mut own.sent);
        for (number, (page, sent)) in (FIRST_PAGE..).zip(pages) {
            match sent {
                Some((last, age)) if last == page && *age + 1 < AGAIN => *age += 1,
                _ => {
                    let head = [PAGE, 4, 0xFF, number, DATA as u8, 0, 0];
                    link.send(&report(&head, page))?;
                    *sent = Some((*page, 0));
                    thread::sleep(GAP);
                }
            }
        }
        Ok(())
    }

    fn restore(&self, own: &mut Own, link: &mut dyn HidLink) -> io::Result<()> {
        if self.restores_only_after_a_frame && own.sent.iter().all(Option::is_none) {
            return Ok(());
        }
        if self.forgets_pages_on_restore || self.sets_mode_once_a_board {
            own.sent = [None; PAGES];
        }
        set(link, own.effect)
    }
}

/// The sample keyboard: the effect it has, and the memory of the live one.
#[derive(Clone, Debug, PartialEq)]
struct Board {
    firmware: u8,
    effect: Effect,
    live: [[u8; DATA]; PAGES],
}

/// A question is answered in the feature report. Anything else leaves that report as it is, as does a wrong checksum.
fn take(board: &mut Board, report: &[u8]) -> Option<Vec<u8>> {
    let body = &report[1..];
    let at = sum_at(body[0]);
    if body[at] != checksum(&body[..at]) {
        return None;
    }
    let mut answer = vec![0, body[0]];
    match body[0] {
        INFO => {
            answer.extend(MODEL.to_le_bytes());
            answer.push(board.firmware);
        }
        READ_EFFECT => answer.extend(board.effect),
        SET_EFFECT => {
            board.effect.copy_from_slice(&body[1..8]);
            board.live = [[0; DATA]; PAGES];
            return None;
        }
        PAGE => {
            let page = usize::from(body[3].checked_sub(FIRST_PAGE)?);
            board.live.get_mut(page)?.copy_from_slice(&body[8..64]);
            return None;
        }
        _ => return None,
    }
    Some(answer)
}

fn with_effect(effect: Effect) -> Board {
    Board {
        firmware: FIRMWARE,
        effect,
        live: [[0; DATA]; PAGES],
    }
}

fn stand_in() -> StandIn<Board> {
    let own = with_effect([6, 2, 3, 0, 10, 20, 30]);
    StandIn {
        usb: ID,
        unknown: Board {
            firmware: FIRMWARE + 1,
            ..own.clone()
        },
        known: own,
        take,
        sets_mode: |report| report[1] == SET_EFFECT,
    }
}

#[test]
fn a_brand_of_pages_and_feature_answers_keeps_the_rules() {
    hid_rules(Paged::default, &stand_in());
}

#[test]
#[should_panic(expected = "set again with a later frame")]
fn a_brand_that_sets_its_mode_with_each_frame_fails_the_rules() {
    let brand = Paged {
        sets_mode_each_frame: true,
        ..Paged::default()
    };
    hid_rules(move || brand, &stand_in());
}

#[test]
#[should_panic(expected = "shows something else after restore")]
fn a_brand_that_notes_in_its_board_that_the_mode_is_on_fails_the_rules() {
    let brand = Paged {
        sets_mode_once_a_board: true,
        ..Paged::default()
    };
    hid_rules(move || brand, &stand_in());
}

#[test]
#[should_panic(expected = "shows something else on a new link")]
fn a_brand_that_keeps_what_it_sent_over_to_a_new_link_fails_the_rules() {
    let brand = Paged {
        forgets_pages_on_restore: true,
        ..Paged::default()
    };
    hid_rules(move || brand, &stand_in());
}

#[test]
#[should_panic(expected = "after a start that no frame followed")]
fn a_brand_that_restores_only_after_a_frame_fails_the_rules() {
    let brand = Paged {
        restores_only_after_a_frame: true,
        ..Paged::default()
    };
    hid_rules(move || brand, &stand_in());
}

#[test]
fn the_start_has_a_turn_of_its_own_before_the_first_frame_and_after_a_restore() {
    let bus = StandBus::leak(take);
    bus.plug("a", ID, stand_in().known);
    let mut p = HidProvider::new("acme", "Acme", Paged::default(), bus);
    let id = p.devices().unwrap().remove(0).id;
    let layout = Layout::generic_grid(MATRIX.0, MATRIX.1);
    let frame = vec![Rgb::WHITE; layout.keys.len()];
    let mut turns = bus.turns("a");
    let mut taken = || {
        let before = turns;
        turns = bus.turns("a");
        turns - before
    };
    p.write_frame(&id, &layout, &frame).unwrap();
    assert_eq!(taken(), 2);
    p.write_frame(&id, &layout, &frame).unwrap();
    assert_eq!(taken(), 1);
    p.restore(&id).unwrap();
    p.write_frame(&id, &layout, &frame).unwrap();
    assert_eq!(taken(), 3);
    p.forget_sent();
    assert_eq!(taken(), 0, "a system sleep writes nothing by itself");
    p.write_frame(&id, &layout, &frame).unwrap();
    assert_eq!(taken(), 2);
}

#[test]
fn a_board_found_in_our_mode_gets_its_default_back() {
    let bus = StandBus::leak(take);
    // As a kill left it, or an unplug while it was lit.
    bus.plug("a", ID, with_effect(LIVE));
    let mut p = HidProvider::new("acme", "Acme", Paged::default(), bus);
    let id = p.devices().unwrap().remove(0).id;
    let layout = Layout::generic_grid(MATRIX.0, MATRIX.1);
    let frame = vec![Rgb::WHITE; layout.keys.len()];
    p.write_frame(&id, &layout, &frame).unwrap();
    p.release();
    assert_eq!(bus.board("a").effect, DEFAULT);
}
