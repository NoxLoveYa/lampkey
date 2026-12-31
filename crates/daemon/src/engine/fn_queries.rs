//! The questions about `Fn` layers that are on their way to the boards. An answer wakes the engine, which gives it to
//! the signs; a question whose answer nobody wants any more, or that is overdue, is called off.

use std::{
    collections::HashMap,
    sync::{
        Weak,
        mpsc::{Sender, TryRecvError},
    },
    time::{Duration, Instant},
};

use led_core::{Answered, DeviceId, FnLayer, Pending};
use platform::system_events::UsbId;

use super::{
    Command, Engine,
    devices::{Device, Live},
    matches_usb,
};

/// How long an answer is waited for. An exchange takes a few seconds at most, and one board's may stand behind
/// another's; a board that lets none end still has to show the map built in.
pub const EXPIRY: Duration = Duration::from_secs(10);

struct Query {
    answer: Pending<FnLayer>,
    asked: Instant,
    /// The layout of the board as it was asked.
    layout: String,
}

pub struct FnQueries {
    /// The engine's own channel.
    engine: Weak<Sender<Command>>,
    under_way: HashMap<DeviceId, Query>,
}

impl FnQueries {
    pub fn new(engine: Weak<Sender<Command>>) -> Self {
        Self {
            engine,
            under_way: HashMap::new(),
        }
    }

    /// Whether `board` is yet to answer.
    pub fn under_way(&self, board: &DeviceId) -> bool {
        self.under_way.contains_key(board)
    }

    /// Calls off every question.
    pub fn clear(&mut self) {
        self.under_way.clear();
    }

    /// When the next question is overdue.
    pub fn next_expiry(&self) -> Option<Instant> {
        self.under_way.values().map(|q| q.asked + EXPIRY).min()
    }

    /// Tests move the time on by making all that happened older.
    #[cfg(test)]
    pub fn age(&mut self, by: Duration) {
        for query in self.under_way.values_mut() {
            query.asked -= by;
        }
    }

    pub(super) fn waker(&self) -> Answered {
        let engine = self.engine.clone();
        Box::new(move || {
            if let Some(engine) = engine.upgrade() {
                let _ = engine.send(Command::Answered);
            }
        })
    }
}

/// `board`, while it is there with the layout `layout`.
fn there<'a>(devices: &'a [Device], board: &DeviceId, layout: &str) -> Option<&'a Live> {
    let device = devices.iter().find(|d| &d.id == board && d.connected())?;
    device.live.as_ref().filter(|l| l.layout.id == layout)
}

impl Engine {
    /// Asks the boards on which `Fn` just went down (`pressed`, by their USB ids) what their layer holds now: the user
    /// may have changed it, or the profile, since the last time. Until one answers, the layer it gave before is shown.
    pub(super) fn read_fn_layers(&mut self, pressed: &[(u16, u16)]) {
        if self.pause.locked || self.pause.display_off {
            return;
        }
        let now = Instant::now();
        for dev in &self.devices {
            let Some(live) = dev.live.as_ref().filter(|_| dev.connected()) else {
                continue;
            };
            if live.check.is_some()
                || live.calibration.is_some()
                || !self
                    .alone(&dev.id)
                    .is_some_and(|usb| pressed.contains(&usb))
                || self.fn_queries.under_way(&dev.id)
                || !self.signs.wants_layer(&dev.id, now)
            {
                continue;
            }
            let Some(interface) = self.slots[live.slot].brand.factory.fn_interface() else {
                continue;
            };
            let answered = self.fn_queries.waker();
            // `dev.usb` names the model: which id the board has on USB now is for the one who asks to find.
            if let Some(answer) = self.host.read_fn_layer(dev.usb, interface, answered) {
                let query = Query {
                    answer,
                    asked: now,
                    layout: live.layout.id.clone(),
                };
                self.fn_queries.under_way.insert(dev.id.clone(), query);
            }
        }
    }

    /// Gives the answers that have come to the signs, and shows what that changes. An overdue question counts as one
    /// without an answer, and is called off as it is dropped.
    pub(super) fn take_fn_layers(&mut self) {
        let now = Instant::now();
        let mut done = Vec::new();
        self.fn_queries
            .under_way
            .retain(|id, query| match query.answer.try_recv() {
                Err(TryRecvError::Empty) if now < query.asked + EXPIRY => true,
                answer => {
                    done.push((id.clone(), query.layout.clone(), answer.ok(), query.asked));
                    false
                }
            });
        let any = !done.is_empty();
        for (id, layout, layer, asked) in done {
            if let Some(live) = there(&self.devices, &id, &layout) {
                self.signs.told(&id, &live.layout, layer, asked);
            }
        }
        if any && self.signs.fn_down() {
            self.show_signs();
        }
    }

    /// Calls off the questions whose answer nobody wants (the light for `Fn` is off, the session is locked or the
    /// display off, the board is gone, has another layout or shows a test pattern), and forgets the layers of boards
    /// that are gone or have another layout now.
    pub(super) fn drop_old_fn_layers(&mut self) {
        let settings = self.profiles.settings();
        let wanted = settings.fn_layer && !self.pause.locked && !self.pause.display_off;
        let devices = &self.devices;
        self.fn_queries.under_way.retain(|id, query| {
            let live = there(devices, id, &query.layout);
            wanted && live.is_some_and(|l| l.check.is_none() && l.calibration.is_none())
        });
        self.signs
            .retain_layers(|id, layout| there(devices, id, layout).is_some());
    }

    /// The board `usb` of the providers `slots` was unplugged. It may be back before its SDK has seen it go, so what is
    /// known of the boards of its model is forgotten here. Whether a key of one blinked: that ends, and its frame is to
    /// be made anew.
    pub(super) fn forget_fn_layers(&mut self, usb: UsbId, slots: &[usize]) -> bool {
        let mut blinked = false;
        for dev in &self.devices {
            let gone = dev.live.as_ref().is_some_and(|live| {
                let factory = self.slots[live.slot].brand.factory;
                slots.contains(&live.slot)
                    && matches_usb(factory, usb)
                    && factory.base_usb(usb.vid, usb.pid) == live.info.usb
            });
            if gone {
                self.signs.forget_layer(&dev.id);
                self.fn_queries.under_way.remove(&dev.id);
                self.legends.forget(&dev.id);
                blinked |= self.signs.stop_blink(&dev.id);
            }
        }
        blinked
    }
}
