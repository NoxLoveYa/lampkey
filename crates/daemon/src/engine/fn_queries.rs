//! The questions about `Fn` layers that are on their way to the boards. An answer wakes the engine, which gives it to
//! the signs; a question whose answer nobody wants any more is called off.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Weak,
        mpsc::{self, Sender, TryRecvError},
    },
    time::{Duration, Instant},
};

use led_core::{Answered, DeviceId, FnLayer, Pending};

use super::{Command, Engine};

/// The signs look for an answer at a time of their own, a few ms after they are told of the question. They are told
/// only once it is here, and made to look as if that time had come.
const LOOKED: Duration = Duration::from_secs(1);

struct Query {
    answer: Pending<FnLayer>,
    asked: Instant,
}

pub struct FnQueries {
    /// The engine's own channel.
    engine: Weak<Sender<Command>>,
    under_way: HashMap<DeviceId, Query>,
    /// The boards that have answered at least once, or failed to.
    heard: HashSet<DeviceId>,
}

impl FnQueries {
    pub fn new(engine: Weak<Sender<Command>>) -> Self {
        Self {
            engine,
            under_way: HashMap::new(),
            heard: HashSet::new(),
        }
    }

    /// A board is being asked that nothing is known of yet.
    pub fn first_under_way(&self) -> bool {
        self.under_way.keys().any(|id| !self.heard.contains(id))
    }

    /// Calls off every question.
    pub fn clear(&mut self) {
        self.under_way.clear();
    }

    fn waker(&self) -> Answered {
        let engine = self.engine.clone();
        Box::new(move || {
            if let Some(engine) = engine.upgrade() {
                let _ = engine.send(Command::Answered);
            }
        })
    }
}

impl Engine {
    /// Asks every board what its `Fn` layer holds now: the user may have changed it, or the profile, since the last
    /// time. Until it answers the layer it gave before is shown.
    pub(super) fn read_fn_layers(&mut self) {
        if self.pause.locked || self.pause.display_off {
            return;
        }
        let now = Instant::now();
        for dev in self.devices.iter().filter(|d| d.connected()) {
            let Some(live) = &dev.live else { continue };
            let Some(interface) = self.slots[live.slot].factory.fn_interface() else {
                continue;
            };
            if self.fn_queries.under_way.contains_key(&dev.id)
                || !self.signs.wants_layer(&dev.id, now)
            {
                continue;
            }
            let answered = self.fn_queries.waker();
            // `dev.usb` names the model: which id the board has on USB now is for the one who asks to find.
            if let Some(answer) = self.host.read_fn_layer(dev.usb, interface, answered) {
                let query = Query { answer, asked: now };
                self.fn_queries.under_way.insert(dev.id.clone(), query);
            }
        }
    }

    /// Gives the answers that have come to the signs, and shows what that changes.
    pub(super) fn take_fn_layers(&mut self) {
        let mut done = Vec::new();
        self.fn_queries
            .under_way
            .retain(|id, query| match query.answer.try_recv() {
                Err(TryRecvError::Empty) => true,
                answer => {
                    done.push((id.clone(), query.asked, answer.ok()));
                    false
                }
            });
        let mut changed = false;
        for (id, asked, layer) in done {
            self.fn_queries.heard.insert(id.clone());
            let device = self.devices.iter().find(|d| d.id == id);
            let Some(live) = device.and_then(|d| d.live.as_ref()) else {
                continue;
            };
            let (tx, rx) = mpsc::channel();
            if let Some(layer) = layer {
                let _ = tx.send(layer);
            }
            drop(tx);
            self.signs.asked(&id, &live.layout, rx, asked);
            changed |= self.signs.take_layers(Instant::now() + LOOKED);
        }
        if self.read_signs() | changed {
            self.show_signs();
        }
    }

    /// Calls off the questions whose answer nobody wants: the light for `Fn` is off, the session is locked or the
    /// display off, or the board is gone.
    pub(super) fn call_off_fn_queries(&mut self) {
        let settings = self.profiles.settings();
        let wanted = settings.fn_layer && !self.pause.locked && !self.pause.display_off;
        let devices = &self.devices;
        self.fn_queries
            .under_way
            .retain(|id, _| wanted && devices.iter().any(|d| &d.id == id && d.connected()));
    }
}
