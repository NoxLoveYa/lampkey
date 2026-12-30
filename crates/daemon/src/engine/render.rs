//! Keeps the keyboards showing the effective profile (the draft when one is live, else the saved active profile):
//! builds one scene per keyboard, renders when a scene is due, applies brightness and the board's switch correction,
//! sends, feeds the preview, and
//! decides what is needed of the keys. The only timer the engine owns besides the USB retry is the earliest due
//! time of an animated scene; a static profile has none.

use std::time::{Duration, Instant};

use led_core::{BoardEvent, DeviceId, KeyEvent, KeyId, KeyState, Profile, device::Event};
use platform::raw_input::KeyNeeds;

use super::{
    Engine, Sleep,
    devices::send_frame,
    scene::{REACTIVE_FPS, Scene, interval},
};

impl Engine {
    /// The engine clock: time since the engine started. `FrameCtx::t` and `KeyEvent::t` use it.
    pub(super) fn now(&self) -> Duration {
        self.epoch.elapsed()
    }

    /// What the keyboards show: the draft, or else the saved active profile.
    pub(super) fn profile(&self) -> &Profile {
        self.draft
            .as_ref()
            .map_or_else(|| self.profiles.active(), |d| &d.profile)
    }

    pub(super) fn paused(&self) -> bool {
        // Dark: nothing moves, but for a window that shows the picture.
        (self.sleep.dark() && self.preview.clients.is_empty())
            || self.profiles.settings().pause_when_locked
                && (self.pause.locked || self.pause.display_off)
    }

    pub(super) fn update_sleep(&mut self) {
        let held = !self.input.down.is_empty() || self.signs.fn_held;
        let now = Instant::now();
        if self.next_mouse_ask().is_some_and(|at| at <= now) {
            self.sleep.answered(self.host.idle(), now);
        }
        self.sleep.update(self.profiles.settings(), held, now);
    }

    /// When the host is asked whether the mouse moved. Not while the session is locked or the display is off.
    pub(super) fn next_mouse_ask(&self) -> Option<Instant> {
        if self.pause.locked || self.pause.display_off {
            return None;
        }
        self.sleep.next_ask(self.profiles.settings())
    }

    /// Profile brightness times the global one.
    fn factor(&self) -> f32 {
        self.profile().brightness * self.profiles.settings().brightness
    }

    /// Shortest time between two renders of `id`, and the shorter one a reactive animation (or a key waiting to show)
    /// gets. The first is the lowest of the settings' cap, the profile's rate and what the device takes; the second
    /// raises the rate to 60 fps but not past what the device takes.
    fn intervals_of(&self, id: &DeviceId) -> Option<(Duration, Duration)> {
        let dev = self.devices.iter().find(|d| &d.id == id)?;
        let max = u32::from(dev.live.as_ref()?.info.caps.max_fps).max(1);
        let wanted = u32::from(
            self.profile()
                .effective_fps(self.profiles.settings().fps_cap),
        );
        Some((
            interval(wanted.min(max)),
            interval(wanted.max(REACTIVE_FPS).min(max)),
        ))
    }

    /// Brings scenes, brightness, pausing and Raw Input in line with the profile, settings and devices as they are now.
    /// Called after every command that may have changed any of them.
    pub(super) fn reconcile(&mut self) {
        // Asked before anything is written, so no frame goes out with an old Caps Lock light.
        let relit = self.read_signs();
        let layers = self.profile().layers.clone();
        if self.built.as_ref() != Some(&layers) {
            // The effects hold state (ripples in flight): a changed profile starts them afresh.
            self.scenes.clear();
            self.built = Some(layers);
        }
        self.sync_scenes();
        let paused = self.paused();
        if self.was_paused && !paused {
            self.render_all();
        }
        self.was_paused = paused;
        let shown = (self.factor(), self.sleep.steps());
        if shown != self.factor_sent {
            self.factor_sent = shown;
            self.rescale_all();
        }
        let devices = &self.devices;
        // A board that lost its power has all its keys on again.
        self.signs
            .keep_locks(|id| devices.iter().any(|d| &d.id == id && d.connected()));
        self.resend_unsent();
        self.update_input();
        if relit {
            self.show_signs();
        }
    }

    /// Sends again the frame of every connected board whose last write failed or never happened, so a board
    /// never keeps a stale pattern once it takes writes again. A failure here is not reported to the request
    /// that happens to be running: the write that first failed was.
    fn resend_unsent(&mut self) {
        for dev in &mut self.devices {
            let Some(live) = dev.live.as_ref() else {
                continue;
            };
            if !live.unsent
                || !dev.connected()
                || live.check.is_some()
                || live.calibration.is_some()
            {
                continue;
            }
            let Some(provider) = self.slots[live.slot].provider() else {
                continue;
            };
            if let Err(e) = send_frame(provider, dev, true) {
                log::debug!("{}: frame still not written: {e}", dev.id);
            }
        }
    }

    /// One scene per keyboard that has a layout; a connected scene without a frame yet is rendered.
    fn sync_scenes(&mut self) {
        let devices = &self.devices;
        self.scenes
            .retain(|id, _| devices.iter().any(|d| &d.id == id && d.live.is_some()));
        let layers = self.built.as_deref().unwrap_or(&[]);
        let mut to_render = Vec::new();
        for dev in &self.devices {
            let Some(live) = &dev.live else { continue };
            let connected = dev.connected();
            let scene = match self.scenes.get_mut(&dev.id) {
                Some(scene) if scene.layout_id == live.layout.id => scene,
                _ => {
                    let scene = Scene::new(&live.layout, (self.renderer)(layers));
                    self.scenes
                        .entry(dev.id.clone())
                        .insert_entry(scene)
                        .into_mut()
                }
            };
            let was = std::mem::replace(&mut scene.connected, connected);
            // A scene that never rendered does so at once, also for a board that is unplugged: its frame is kept
            // and goes out when the board comes back.
            if scene.raw.is_empty() || (connected && !was) {
                to_render.push(dev.id.clone());
            }
        }
        for id in to_render {
            self.render_scene(&id);
        }
    }

    /// Renders now and sends. The device is skipped while it is down: it gets a frame when it comes back.
    pub(super) fn render_scene(&mut self, id: &DeviceId) {
        let now = self.now();
        let Some(scene) = self.scenes.get_mut(id) else {
            return;
        };
        scene.render(now);
        self.send_scene(id);
        self.push_preview(id);
    }

    fn render_all(&mut self) {
        let ids: Vec<DeviceId> = self
            .scenes
            .iter()
            .filter(|(_, s)| s.connected)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            self.render_scene(&id);
        }
    }

    /// Applies the brightness and the board's switch correction to the scene's last frame and writes it when it
    /// differs from what the board shows. A frame of a scene that waits (no timer) is written as still; the first
    /// one after frames that moved is written even when equal in 8 bit, since the provider may have left a key a
    /// level off for the motion. The scene's own frame (`raw`, the preview) stays as authored.
    pub(super) fn send_scene(&mut self, id: &DeviceId) {
        let factor = self.factor();
        let fading = self.sleep.fading();
        let effect = self.profiles.settings().sleep_effect;
        let woke = self.sleep.woke();
        let Some(scene) = self.scenes.get_mut(id) else {
            return;
        };
        let Some(dev) = self.devices.iter_mut().find(|d| &d.id == id) else {
            return;
        };
        let Some(live) = dev.live.as_mut() else {
            return;
        };
        let mut frame = self.signs.over(id, &scene.raw, &scene.keys);
        // The middle one of the lights of a space bar.
        let woke = woke.and_then(|key| {
            let lights = scene.keys.iter().enumerate();
            let its: Vec<usize> = lights
                .filter(|(_, k)| **k == key || k.base() == key)
                .map(|(i, _)| i)
                .collect();
            its.get(its.len() / 2).copied()
        });
        let levels = scene.levels.at(&self.sleep, effect, woke);
        live.correction
            .apply_each(frame.as_mut_slice(), factor, levels);
        // A fade moves too, so the provider may smooth its steps.
        let still = scene.still() && !fading;
        if live.frame.as_ref() == Some(&frame) && !live.unsent && !(still && scene.sent_moving) {
            log::debug!("{id}: frame unchanged, not written");
            return;
        }
        live.frame = Some(frame);
        let slot = live.slot;
        let Some(provider) = self.slots[slot].provider() else {
            return;
        };
        let was_up = dev.connected();
        let sent = send_frame(provider, dev, still);
        if was_up && !dev.connected() {
            self.lost.push(id.clone());
        }
        match sent {
            Ok(()) => {
                scene.write_failed = false;
                scene.sent_moving = !still;
            }
            Err(e) => {
                // Logged once, not on every frame of an animation; the request that caused it hears it.
                if !scene.write_failed {
                    scene.write_failed = true;
                    log::warn!("{id}: cannot write a frame: {e}");
                }
                self.write_error = Some(e);
            }
        }
    }

    fn rescale_all(&mut self) {
        let ids: Vec<DeviceId> = self.scenes.keys().cloned().collect();
        for id in ids {
            self.send_scene(&id);
        }
    }

    /// When the engine must wake for a frame without a command: a USB retry, the earliest animated scene, or the
    /// next frame of a calibration fade. `None`: block (but for a calibration's idle deadline, `next_timer`).
    pub(super) fn next_wake(&self) -> Option<Instant> {
        let retry = self.pending.iter().map(|p| p.due).min();
        let scenes = if self.paused() {
            None
        } else {
            self.scenes
                .iter()
                .filter(|(_, s)| s.connected)
                .filter_map(|(id, s)| {
                    let (normal, fast) = self.intervals_of(id)?;
                    s.due(normal, fast)
                })
                .min()
                .map(|t| self.epoch + t)
        };
        [retry, scenes, self.next_calibration_frame()]
            .into_iter()
            .flatten()
            .min()
    }

    /// Renders every scene whose time has come.
    pub(super) fn render_due(&mut self) {
        if self.paused() {
            return;
        }
        let now = self.now();
        let due: Vec<DeviceId> = self
            .scenes
            .iter()
            .filter(|(_, s)| s.connected)
            .filter(|(id, s)| {
                self.intervals_of(id)
                    .and_then(|(normal, fast)| s.due(normal, fast))
                    .is_some_and(|t| t <= now)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in due {
            self.render_scene(&id);
        }
    }

    /// A key went down or up (already without key repeat). Reactive effects get it with the engine's time; the
    /// preview gets the keys that are down. Nothing is kept or logged.
    pub(super) fn on_key(&mut self, key: KeyId, state: KeyState) {
        if !self.input.needs.any() {
            return; // an event that was already on its way when the registration ended
        }
        if self.sleep.seen(Instant::now(), Some(key)) {
            self.reconcile();
        }
        if key == KeyId::Fn {
            // Only the engine wants it: where `Fn` lies on the board is not known here, so no effect lights it.
            self.signs.fn_held = state == KeyState::Down;
            if self.signs.fn_held && self.profiles.settings().fn_layer {
                self.read_fn_layers();
            }
            self.update_signs();
            return;
        }
        // For the Caps Lock light alone the window names no other key; one may still be on its way from before.
        if !self.input.needs.every_key && key != KeyId::CapsLock {
            if state == KeyState::Down {
                self.on_press();
            }
            return;
        }
        if key == KeyId::CapsLock {
            if self.caps_shown() {
                self.signs.caps_moved();
            }
            self.update_signs();
        } else if state == KeyState::Down {
            self.on_press();
        }
        if state == KeyState::Down && self.signs.works(key) {
            self.show_signs();
        }
        match state {
            KeyState::Down => {
                if self.input.down.is_empty() {
                    self.input.check_at = Some(Instant::now() + self.held_check);
                }
                self.input.down.insert(key)
            }
            KeyState::Up => self.input.down.remove(&key),
        };
        // A release always reaches the scenes, so a key held when the pause began does not stay lit.
        if !self.paused() || state == KeyState::Up {
            let event = KeyEvent {
                key,
                state,
                t: self.now(),
            };
            for scene in self.scenes.values_mut() {
                scene.push_input(event);
            }
            self.render_due();
        }
        // Scenes `render_due` rendered pushed already; an unchanged state is not sent twice.
        self.push_previews();
    }

    /// Some key was pressed. Caps Lock pressed while an elevated window had the focus was never heard, so Windows
    /// is asked again: a wrong light mends itself with the next key.
    pub(super) fn on_press(&mut self) {
        if self.caps_shown() {
            self.signs.pressed(Instant::now());
            self.update_signs();
        }
    }

    /// When the keys down are next asked about. `None` while no key is down: nothing is armed for it.
    pub(super) fn next_held_check(&self) -> Option<Instant> {
        self.input.check_at.filter(|_| !self.input.down.is_empty())
    }

    pub(super) fn check_held_keys(&mut self) {
        let now = Instant::now();
        if self.next_held_check().is_some_and(|due| due <= now) {
            self.input.check_at = Some(now + self.held_check);
            self.host.check_held_keys();
        }
    }

    /// Ends every key the engine thinks is down, in every scene: after a lock the releases went to another
    /// desktop and never arrive, and after key reading ends none is heard.
    fn release_keys(&mut self) {
        self.signs.fn_held = false;
        let down = std::mem::take(&mut self.input.down);
        if down.is_empty() {
            return;
        }
        let t = self.now();
        for scene in self.scenes.values_mut() {
            for &key in &down {
                scene.push_input(KeyEvent {
                    key,
                    state: KeyState::Up,
                    t,
                });
            }
        }
        // While paused the releases wait: the render when the pause ends takes them.
        self.render_due();
        self.push_previews();
    }

    fn push_previews(&mut self) {
        let ids: Vec<DeviceId> = self.scenes.keys().cloned().collect();
        for id in ids {
            self.push_preview(&id);
        }
    }

    /// The scene's last frame, before brightness, with the keys down: to every preview subscriber, when it differs
    /// from what they were last sent.
    fn push_preview(&mut self, id: &DeviceId) {
        let watched = self.preview.has_clients();
        let Some(scene) = self.scenes.get_mut(id) else {
            return;
        };
        if !watched {
            scene.last_preview = None;
            return;
        }
        if scene.raw.is_empty() {
            return;
        }
        let keys_down: Vec<KeyId> = self.input.down.iter().copied().collect();
        let frame = self.signs.over(id, &scene.raw, &scene.keys);
        if scene
            .last_preview
            .as_ref()
            .is_some_and(|(shown, down)| *shown == frame && *down == keys_down)
        {
            return;
        }
        scene.last_preview = Some((frame.clone(), keys_down.clone()));
        self.preview.push(Event::Preview {
            device: id.clone(),
            frame,
            keys_down,
        });
    }

    pub(super) fn preview_event(&self, id: &DeviceId) -> Option<Event> {
        let scene = self.scenes.get(id).filter(|s| !s.raw.is_empty())?;
        Some(Event::Preview {
            device: id.clone(),
            frame: self.signs.over(id, &scene.raw, &scene.keys),
            keys_down: self.input.down.iter().copied().collect(),
        })
    }

    pub(super) fn preview_ids(&self) -> Vec<DeviceId> {
        self.scenes.keys().cloned().collect()
    }

    /// Every key is needed while an effect on a connected keyboard reads keys, the light for the `Fn` layer or locked keys
    /// or the sleep mode is on or someone watches the preview, and Caps Lock while a board can show its light. Raw Input
    /// is registered only while either holds.
    /// A board in a layout check or a calibration shows no effect, so it needs none.
    pub(super) fn update_input(&mut self) {
        let caps_needs = self.caps_shown();
        if !caps_needs {
            self.signs.cancel_checks();
        }
        let effect_needs = self.devices.iter().any(|d| {
            d.connected()
                && d.live
                    .as_ref()
                    .is_some_and(|live| live.check.is_none() && live.calibration.is_none())
                && self.scenes.get(&d.id).is_some_and(|scene| scene.listens)
        });
        // A locked key that types after all was not locked.
        let settings = self.profiles.settings();
        let own_needs = (settings.fn_layer || settings.lock_light)
            && self.devices.iter().any(|d| {
                let live = d.live.as_ref().filter(|_| d.connected());
                live.is_some_and(|l| self.has_key_interface(l.slot))
            });
        // Which key it is matters to one of its effects, and one that is held keeps the light up.
        let sleep_needs = Sleep::wanted(self.profiles.settings())
            && self
                .devices
                .iter()
                .any(|d| d.connected() && d.live.is_some());
        let needs = KeyNeeds {
            every_key: effect_needs || own_needs || sleep_needs || self.preview.has_clients(),
            caps_lock: caps_needs,
        };
        if needs == self.input.needs {
            return;
        }
        let before = std::mem::replace(&mut self.input.needs, needs);
        if !needs.every_key && (before.every_key || !needs.any()) {
            // No release will be heard any more: a key held now must not stay lit when its board comes back.
            self.release_keys();
            self.push_previews();
        }
        self.host.input_needs(needs);
    }

    /// Whether a connected board can show the Caps Lock light now. One in a layout check or a calibration cannot.
    fn caps_shown(&self) -> bool {
        self.profiles.settings().caps_light
            && !self.paused()
            && self.devices.iter().any(|d| {
                d.connected()
                    && d.live
                        .as_ref()
                        .is_some_and(|live| live.check.is_none() && live.calibration.is_none())
                    && self
                        .scenes
                        .get(&d.id)
                        .is_some_and(|s| s.keys.contains(&KeyId::CapsLock))
            })
    }

    /// Notes what the signs show with the settings, the keys and Windows as they are now; whether that is a change. While
    /// paused it stays as it is: nothing is written for it until the pause ends.
    fn read_signs(&mut self) -> bool {
        if self.paused() {
            return false;
        }
        let settings = self.profiles.settings();
        let show_fn = settings.fn_layer && self.signs.fn_held;
        let caps = (settings.caps_light && self.host.caps_lock()).then_some(settings.caps_color);
        let lock = settings.lock_light.then_some(settings.lock_color);
        self.signs.show(show_fn, caps, lock)
    }

    /// Shows a change of the signs on every board: over the frame it has, so no effect starts afresh.
    fn update_signs(&mut self) {
        if self.read_signs() {
            self.show_signs();
        }
    }

    /// Brings what lies over the look to the boards and to those who watch.
    fn show_signs(&mut self) {
        self.rescale_all();
        self.push_previews();
    }

    /// A key was turned off or on. Which board said so is not told, so it counts for all of those that can.
    pub(super) fn on_board_event(&mut self, event: BoardEvent) {
        if !self.input.needs.any() {
            return;
        }
        let BoardEvent::Lock(row, col) = event;
        let mut keys = Vec::new();
        for dev in self.devices.iter().filter(|d| d.connected()) {
            let Some(live) = dev.live.as_ref().filter(|l| self.has_key_interface(l.slot)) else {
                continue;
            };
            let key = live.layout.keys.iter().find(|k| k.matrix == (row, col));
            keys.extend(key.map(|k| (dev.id.clone(), k.id)));
        }
        if self.sleep.seen(Instant::now(), keys.first().map(|k| k.1)) {
            self.reconcile();
        }
        for (board, key) in &keys {
            self.signs.lock_turned(board, *key);
        }
        self.show_signs();
    }

    /// Whether the boards of the provider have a key interface, which tells more than Raw Input.
    fn has_key_interface(&self, slot: usize) -> bool {
        self.slots[slot].factory.key_interface().is_some()
    }

    /// Asks every board what its `Fn` layer holds now: the user may have changed it, or the profile, since the last
    /// time. Until it answers the layer it gave before is shown.
    fn read_fn_layers(&mut self) {
        let now = Instant::now();
        for dev in self.devices.iter().filter(|d| d.connected()) {
            let Some(live) = &dev.live else { continue };
            let factory = self.slots[live.slot].factory;
            let Some(interface) = factory.fn_interface() else {
                continue;
            };
            // `dev.usb` is the id of the model. The one it has on USB now depends on its mode.
            let Some(usb) = self
                .usb
                .iter()
                .find(|u| factory.base_usb(u.vid, u.pid) == dev.usb)
            else {
                continue;
            };
            if self.signs.wants_layer(&dev.id, now)
                && let Some(answer) = self.host.read_fn_layer((usb.vid, usb.pid), interface)
            {
                self.signs.asked(&dev.id, &live.layout, answer, now);
            }
        }
    }

    /// Asks Windows for Caps Lock again when that is due, and takes the `Fn` layers that boards have answered with.
    pub(super) fn check_signs(&mut self) {
        let now = Instant::now();
        if self.signs.take_check(now) {
            self.update_signs();
        }
        if self.signs.take_layers(now) {
            self.show_signs();
        }
    }

    /// The session locked, the display went off, and their opposites.
    pub(super) fn on_power(&mut self, event: platform::system_events::PowerEvent) {
        use platform::system_events::PowerEvent::*;
        match event {
            SessionLocked => self.pause.locked = true,
            SessionUnlocked => self.pause.locked = false,
            DisplayOff => self.pause.display_off = true,
            DisplayOn => self.pause.display_off = false,
        }
        let settings = self.profiles.settings();
        let wakes = match event {
            SessionUnlocked => settings.wake_unlock,
            DisplayOn => settings.wake_screen,
            SessionLocked | DisplayOff => false,
        };
        if wakes {
            self.sleep.seen(Instant::now(), None);
        }
        // Win+L, Ctrl+Alt+Del and the like: key releases are not delivered while the other desktop has the keyboard.
        if matches!(event, SessionLocked | SessionUnlocked) {
            self.release_keys();
        }
        // It may have changed while nothing was heard.
        if matches!(event, SessionUnlocked | DisplayOn) && self.caps_shown() {
            self.signs.caps_moved();
        }
    }
}
