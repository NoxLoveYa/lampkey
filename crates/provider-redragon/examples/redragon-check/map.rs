//! Step 5: light one slot at a time and record the key the tester presses.

use std::{
    io::{self, Write},
    sync::mpsc::{Receiver, RecvTimeoutError},
    thread::sleep,
    time::{Duration, Instant},
};

use led_core::Rgb;
use provider_redragon::{hid::Keyboard, report::SLOTS};

use crate::{
    console,
    keys::{Event, KeyHook, Press},
    log::Log,
};

const WAIT_SECONDS: u64 = 4;
/// Holding Esc this long ends the step: the one gesture that pressing a lit key cannot be.
const STOP_HOLD: Duration = Duration::from_secs(3);
/// After the last key comes up: some keys send several presses, which all belong to the same light.
const QUIET: Duration = Duration::from_millis(150);
const VK_ESCAPE: u32 = 0x1B;

#[derive(PartialEq)]
pub enum Flow {
    Done,
    /// Ctrl+C.
    Quit,
}

enum Answer {
    Key(Press),
    Nothing,
    Finish,
    Abort,
}

pub fn run(keyboard: &Keyboard, log: &mut Log) -> io::Result<Flow> {
    println!(
        "\nStep 5 of 6: which light belongs to which key.\n\
         One light at a time turns white. Press the lit key, on the Redragon keyboard.\n\
         - If no key lights up, just wait: it moves on after {WAIT_SECONDS} seconds. Many of the {SLOTS} places\n  \
           have no key, that is normal.\n\
         - A lit key that does nothing when pressed (such as Fn): just wait, you can name it afterwards.\n\
         - While this step runs, keys do nothing else in Windows (no Start menu, no volume change).\n  \
           Leave the mouse alone.\n\
         - To finish this step early, hold Esc for 3 seconds. To stop the program, press Ctrl+C or close\n  \
           this window.\n\
         This takes about 8 minutes: the places without a key press come round a second time.\n\
         Press Enter to start, then let go of it."
    );
    console::line();
    // That Enter may still be down: it must not count as the first key.
    sleep(Duration::from_millis(700));
    let hook = match KeyHook::install() {
        Ok(hook) => hook,
        Err(e) => {
            println!(
                "Windows would not let the program watch the keys ({e}). This step is left out."
            );
            log.line(format!(
                "map_ended=no_hook error={}",
                e.raw_os_error().unwrap_or(0)
            ));
            return Ok(Flow::Done);
        }
    };

    let mut queue: Vec<usize> = (0..SLOTS).collect();
    let mut unpressed = Vec::new();
    let mut ended = "complete";
    'passes: for pass in 1..=2 {
        if pass == 2 {
            queue = std::mem::take(&mut unpressed);
            if queue.is_empty() {
                break;
            }
            println!(
                "\nSecond chance: the {} places without a key press come round once more.",
                queue.len()
            );
        }
        for (done, &slot) in queue.iter().enumerate() {
            let number = slot + 1;
            let answer = wait(&hook.events, |left| {
                // Sent again every second: this also notices a keyboard that went away.
                keyboard.send(&only(slot))?;
                print!("\r  Light {number:>3} of {SLOTS}: press the lit key, or wait {left} s ");
                // Only the keyboard can fail this step: a console that cannot flush is no lost keyboard.
                let _ = io::stdout().flush();
                Ok(())
            })?;
            let result = match answer {
                Answer::Key(press) => {
                    log.line(format!(
                        "slot={slot} scan=0x{:02X} ext={} vk=0x{:02X}",
                        press.scan,
                        u8::from(press.extended),
                        press.vk
                    ));
                    "got it"
                }
                Answer::Nothing => {
                    log.line(format!("slot={slot} none"));
                    unpressed.push(slot);
                    "skipped"
                }
                Answer::Finish => {
                    ended = "early";
                    // In the second pass these have all been lit once, so they can still be named.
                    if pass == 2 {
                        unpressed.extend_from_slice(&queue[done..]);
                    }
                    println!("\nFinishing this step. Let go of Esc.");
                    let deadline = Instant::now() + Duration::from_secs(10);
                    while let Ok(event) = hook
                        .events
                        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    {
                        if event == Event::Released {
                            break;
                        }
                    }
                    break 'passes;
                }
                Answer::Abort => {
                    ended = "ctrl_c";
                    break 'passes;
                }
            };
            println!("\r  Light {number:>3} of {SLOTS}: {result:<40}");
        }
    }
    drop(hook);
    log.line(format!("map_ended={ended}"));
    keyboard.send(&[Rgb::BLACK; SLOTS])?;
    if ended == "ctrl_c" {
        return Ok(Flow::Quit);
    }
    name_silent(keyboard, log, &unpressed)?;
    Ok(Flow::Done)
}

fn only(slot: usize) -> [Rgb; SLOTS] {
    let mut colours = [Rgb::BLACK; SLOTS];
    colours[slot] = Rgb::WHITE;
    colours
}

/// Waits for the lit key. `tick` is called once a second with the seconds left.
fn wait(
    events: &Receiver<Event>,
    mut tick: impl FnMut(u64) -> io::Result<()>,
) -> io::Result<Answer> {
    // What came in between two lights belongs to neither.
    if events.try_iter().any(|event| event == Event::Abort) {
        return Ok(Answer::Abort);
    }
    for left in (1..=WAIT_SECONDS).rev() {
        tick(left)?;
        let end = Instant::now() + Duration::from_secs(1);
        loop {
            match events.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(Event::Down(press)) => return Ok(settle(events, press)),
                Ok(Event::Released) => {}
                Ok(Event::Abort) | Err(RecvTimeoutError::Disconnected) => return Ok(Answer::Abort),
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
    }
    Ok(Answer::Nothing)
}

/// After the first press: wait until the keys are up and quiet. Esc still down after [`STOP_HOLD`] ends the step.
fn settle(events: &Receiver<Event>, first: Press) -> Answer {
    let held_until = Instant::now() + STOP_HOLD;
    let mut released = false;
    loop {
        let wait = if released {
            QUIET
        } else {
            held_until.saturating_duration_since(Instant::now())
        };
        match events.recv_timeout(wait) {
            Ok(Event::Down(_)) => released = false,
            Ok(Event::Released) => released = true,
            Ok(Event::Abort) | Err(RecvTimeoutError::Disconnected) => return Answer::Abort,
            Err(RecvTimeoutError::Timeout) => break,
        }
    }
    if !released && first.vk == VK_ESCAPE {
        Answer::Finish
    } else {
        Answer::Key(first)
    }
}

/// With the hook gone, the tester can say what the lights were that no key press came for.
fn name_silent(keyboard: &Keyboard, log: &mut Log, unpressed: &[usize]) -> io::Result<()> {
    if unpressed.is_empty() {
        return Ok(());
    }
    println!();
    let any = console::yes_no(
        "Did any key or light come on that you could not record, for example the Fn key?",
    )
    .unwrap_or(false);
    log.line(format!("silent_lights={}", if any { "y" } else { "n" }));
    if !any {
        return Ok(());
    }
    println!(
        "The {} places without a key press light up once more, one by one. Type and press Enter:\n  \
           nothing (just Enter) = nothing is lit\n  \
           1 = the Fn key\n  \
           2 = another key\n  \
           3 = a light that is not on a key (side strip, logo, knob)\n  \
           q = I have named them all",
        unpressed.len()
    );
    'slots: for &slot in unpressed {
        keyboard.send(&only(slot))?;
        loop {
            print!("Light {} of {SLOTS}: ", slot + 1);
            let name = match console::line().as_deref() {
                None | Some("q") => break 'slots,
                Some("") => break,
                Some("1") => "fn",
                Some("2") => "other_key",
                Some("3") => "not_a_key",
                Some(_) => {
                    println!("Please type 1, 2, 3 or q, or just press Enter.");
                    continue;
                }
            };
            log.line(format!("slot={slot} named={name}"));
            break;
        }
    }
    keyboard.send(&[Rgb::BLACK; SLOTS])
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    fn press(vk: u32) -> Press {
        Press {
            scan: 1,
            extended: false,
            vk,
        }
    }

    fn answer(events: &[Event]) -> Answer {
        let (sender, receiver) = mpsc::channel();
        for &event in events {
            sender.send(event).unwrap();
        }
        settle(&receiver, press(VK_ESCAPE))
    }

    #[test]
    fn a_short_press_of_esc_is_a_key() {
        assert!(matches!(answer(&[Event::Released]), Answer::Key(_)));
    }

    #[test]
    fn control_c_after_a_press_stops() {
        assert!(matches!(answer(&[Event::Abort]), Answer::Abort));
    }
}
