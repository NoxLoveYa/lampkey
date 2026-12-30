//! What the engine asks of the rest of the process: what it needs of the keys, the tray's text and menu, the logger.
//! The engine thread calls these, so they must return quickly and never wait on the engine.

use std::{sync::mpsc::Receiver, time::Duration};

use led_core::{FnInterface, FnLayer, KeySetup, Settings};
use platform::{
    raw_input::KeyNeeds,
    tray::{Notice, TrayModel},
};

pub trait Host: Send + Sync {
    /// What is needed of the keys now: Raw Input is registered while that is anything. Called only when the answer
    /// changes.
    fn input_needs(&self, _needs: KeyNeeds) {}

    /// Asked once a second while a key is down: the input source reports `Up` for each key it saw go down that the OS
    /// no longer holds. A release that goes to an elevated window never arrives.
    fn check_held_keys(&self) {}

    /// Whether Caps Lock is on.
    fn caps_lock(&self) -> bool {
        false
    }

    /// How long ago the user last used a keyboard or the mouse. `None`: nothing here can tell.
    fn idle(&self) -> Option<Duration> {
        None
    }

    /// Starts to read the `Fn` layer of a board. The answer comes later on the channel, which closes without one when
    /// the board cannot be read. `None`: nothing here can read it.
    fn read_fn_layer(
        &self,
        _usb: (u16, u16),
        _interface: FnInterface,
    ) -> Option<Receiver<FnLayer>> {
        None
    }

    /// The same for its profile and what the keys do there.
    fn read_keys(&self, _usb: (u16, u16), _interface: FnInterface) -> Option<Receiver<KeySetup>> {
        None
    }

    /// A timer is armed (`true`) or not: the finer clock tick is wanted only while one is. Called only when the
    /// answer changes.
    fn fine_timer(&self, _on: bool) {}

    /// The status line, profile list and active profile for the tray.
    fn tray(&self, _model: TrayModel) {}

    /// A one-off notification: a keyboard that needs its vendor SDK was found. Called at most once per board and run.
    fn notify(&self, _notice: Notice) {}

    /// The settings at start and after every change.
    fn settings(&self, _settings: &Settings) {}
}
