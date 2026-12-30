//! Keeps the keyboards showing the effective profile (the draft when one is live, else the saved active profile):
//! builds one scene per keyboard, renders when a scene is due, applies brightness and the board's switch correction,
//! sends, feeds the preview, and
//! decides what is needed of the keys. The only timer the engine owns besides the USB retry is the earliest due
//! time of a scene that moves, by its effect or by the sleep mode's fade; a static profile has none.

use std::{
    collections::{BTreeSet, HashMap},
    mem, thread,
    time::{Duration, Instant},
};

use led_core::{
    BoardEvent, Cells, DeviceId, KeyEvent, KeyId, KeyPress, KeyState, Profile, device::Event,
    settings::SleepEffect,
};
use platform::{raw_input::KeyNeeds, system_events::UsbId};

use super::{
    Engine, Sleep, SlotState, Struck,
    devices::{Live, send_frame, show_again},
    matches_usb,
    scene::{REACTIVE_FPS, Scene, interval},
    sleep,
};

/// Between the tries to leave a board lit: few and short, as this also runs at log off.
const LEAVE_WAITS: [Duration; 3] = [
    Duration::from_millis(20),
    Duration::from_millis(50),
    Duration::from_millis(100),
];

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
        let dark = !self.light || self.sleep.dark();
        (dark && self.preview.clients.is_empty()) || self.resting()
    }

    /// "Rest while you are away" holds: the session is locked or the display off.
    fn resting(&self) -> bool {
        self.profiles.settings().pause_when_locked && (self.pause.locked || self.pause.display_off)
    }

    pub(super) fn update_sleep(&mut self) {
        let now = Instant::now();
        // A key that is down says that someone is there, but not for ever: one can be stuck as down.
        let vouched = |at| self.sleep.holds(at, now);
        let held = self.holding() && self.input.vouched.is_some_and(vouched);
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

    /// Profile brightness times the global one; none while the light is switched off, which leaves both as they are set.
    fn factor(&self) -> f32 {
        if !self.light {
            return 0.0;
        }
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
        // Before anything is rendered: a keyboard that comes back after none was there gets the full light, and so does
        // one whose light is switched on again. Until then there is nothing to put to sleep.
        self.sleep
            .attend(self.board_there() && self.light, Instant::now());
        if self.resting() {
            self.sleep.settle();
        }
        self.signs.use_fn_layer(self.profiles.settings().fn_layer);
        let unblinked = !self.blinks_profiles() && self.signs.stop_blinks();
        self.drop_old_fn_layers();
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
        let factor = self.factor();
        if factor != self.factor_sent {
            self.factor_sent = factor;
            self.rescale_all();
        }
        self.relight_unscheduled();
        self.resend_unsent();
        self.update_input();
        self.compose_returned();
        if relit || unblinked {
            self.show_signs();
        }
    }

    /// The frames no timer sees to get the sleep mode's light as it is now: those kept for boards that are away, and,
    /// while resting, all of them, as frames that stay.
    fn relight_unscheduled(&mut self) {
        let (revision, resting) = (self.sleep.revision(), self.resting());
        let ids: Vec<DeviceId> = self
            .scenes
            .iter()
            .filter(|(_, s)| s.lit != revision && (resting || !s.connected))
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            self.put_scene(&id, resting);
        }
    }

    /// For a daemon that leaves the boards as they are: nothing would wake one left dim or dark, so the look goes
    /// out at full light, and again after a short wait to a board that did not take it. No `Fn` picture stays either.
    /// The same for a light that is switched off: the switch is gone with the daemon.
    pub(super) fn leave_lit(&mut self) {
        let switched_on = !mem::replace(&mut self.light, true);
        if switched_on {
            self.read_signs();
        }
        self.sleep.full_at_once();
        // Then every frame is made again, and those that differ go out.
        let pictured = self.signs.release_fn() | self.signs.stop_blinks();
        // Also a board still waiting for room to take the end of a fade, and one that did not take that end.
        let revision = self.sleep.revision();
        let behind = |id: &DeviceId, scene: &Scene| {
            let dev = self.devices.iter().find(|d| &d.id == id);
            let lost_fade = dev.is_some_and(|d| {
                d.wrote.is_some_and(|(_, step)| step) && d.live.as_ref().is_some_and(|l| l.unsent)
            });
            switched_on || pictured || scene.lit != revision || lost_fade
        };
        let behind = self.scenes.iter().filter(|(id, s)| behind(id, s));
        let ids: Vec<DeviceId> = behind.map(|(id, _)| id.clone()).collect();
        // Those that can be expected to take it: connected, or lost a moment ago and due to be asked for again.
        let there = |id: &&DeviceId| {
            self.devices.iter().any(|d| {
                let retried = |l: &Live| self.pending.iter().any(|p| p.slot == l.slot);
                &d.id == *id && (d.connected() || d.live.as_ref().is_some_and(retried))
            })
        };
        let mut owed: Vec<DeviceId> = ids.iter().filter(there).cloned().collect();
        for id in &ids {
            self.put_scene(id, true);
        }
        let mut waits = LEAVE_WAITS.into_iter();
        loop {
            let mut slots = Vec::new();
            owed.retain(|id| {
                let dev = self.devices.iter().find(|d| &d.id == id);
                let Some((dev, live)) = dev.and_then(|d| Some((d, d.live.as_ref()?))) else {
                    return false;
                };
                let failed = live.unsent || !dev.connected();
                if failed && !slots.contains(&live.slot) {
                    slots.push(live.slot);
                }
                failed
            });
            if owed.is_empty() {
                return;
            }
            let Some(wait) = waits.next() else { break };
            thread::sleep(wait);
            // As a USB retry does: the provider is asked again for a board that is gone, and the frames go out.
            for slot in slots {
                self.refresh_slot(slot, 0);
            }
        }
        for id in owed {
            log::warn!(
                "{id}: did not take the look at full light; the keyboard may stay dim or dark"
            );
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
            // Also a write on a key's way here ([`Self::heard`]): it was connected before.
            if !dev.connected() {
                self.lost.push(dev.id.clone());
            }
        }
    }

    /// One scene per keyboard that has a layout; a connected scene without a frame yet is rendered.
    fn sync_scenes(&mut self) {
        let devices = &self.devices;
        self.scenes
            .retain(|id, _| devices.iter().any(|d| &d.id == id && d.live.is_some()));
        let layers = self.built.as_deref().unwrap_or(&[]);
        let revision = self.sleep.revision();
        let mut to_render = Vec::new();
        for dev in &self.devices {
            let Some(live) = &dev.live else { continue };
            let connected = dev.connected();
            let scene = match self.scenes.get_mut(&dev.id) {
                Some(scene) if scene.layout_id == live.layout.id => scene,
                _ => {
                    let mut scene = Scene::new(&live.layout, (self.renderer)(layers));
                    // It owes the board nothing for the sleep mode's light: its first frame has that as it is.
                    scene.lit = revision;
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
        self.put_scene(id, false);
    }

    /// [`Self::send_scene`]; `stays`: written at once, as a frame that no other follows.
    fn put_scene(&mut self, id: &DeviceId, stays: bool) {
        let now = self.now();
        let fast = self
            .intervals_of(id)
            .map_or(Duration::ZERO, |(_, fast)| fast);
        self.sleep.advance(Instant::now());
        let factor = self.factor();
        let fading = self.sleep.fading();
        let revision = self.sleep.revision();
        let effect = self.profiles.settings().sleep_effect;
        let woke = self.sleep.woke().filter(|_| effect == SleepEffect::Key);
        let woke = woke.map(|struck| struck.on(id));
        let board = self.lock_board(id);
        let layer = self.shows_fn(id).then_some(id);
        let Some(scene) = self.scenes.get_mut(id) else {
            return;
        };
        let Some(dev) = self.devices.iter_mut().find(|d| &d.id == id) else {
            return;
        };
        let Some(live) = dev.live.as_mut() else {
            return;
        };
        // While the sleep mode's light is on its way, a frame too soon after the last one waits for the next step,
        // which carries what it had; so does one that comes right after the last step.
        let moving = fading || scene.lit != revision;
        let soon = dev
            .wrote
            .is_some_and(|(at, step)| (moving || step) && at.elapsed() < fast);
        if soon && !stays && scene.connected {
            // The board is owed this one: `light_due` sends what there is by then.
            scene.lit = revision.wrapping_sub(1);
            return;
        }
        (scene.lit, scene.lit_at) = (revision, Some(now));
        let signed = self
            .signs
            .over(id, board, layer, &scene.raw, &scene.keys, &scene.switches);
        let mut frame = signed.into_owned();
        match self.sleep.even() {
            Some(level) => live.correction.apply(frame.as_mut_slice(), factor * level),
            None => {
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
            }
        }
        // A fade moves too, so the provider may smooth its steps. Without light nothing does.
        let still = (scene.still() || stays || !self.light) && !fading;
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
        if was_up {
            dev.wrote = Some((Instant::now(), moving));
        }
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

    /// When a connected scene is next to be rendered, unless nothing moves, and when the sleep mode's light is next
    /// to be put on the frame it has.
    fn dues(&self, id: &DeviceId, scene: &Scene) -> (Option<Duration>, Option<Duration>) {
        let Some((normal, fast)) = self.intervals_of(id) else {
            return (None, None);
        };
        let effect = (!self.paused()).then(|| scene.due(normal, fast)).flatten();
        let dev = self.devices.iter().find(|d| &d.id == id);
        let wrote = dev.and_then(|d| d.wrote);
        let room = wrote.map(|(at, _)| at.saturating_duration_since(self.epoch) + fast);
        (effect, self.light_due(scene, room))
    }

    /// Every step while the light moves, and once after. No sooner than `room`, when the board takes another frame.
    fn light_due(&self, scene: &Scene, room: Option<Duration>) -> Option<Duration> {
        if self.resting() || !self.sleep.fading() && scene.lit == self.sleep.revision() {
            return None;
        }
        let step = scene.lit_at.map(|at| at + sleep::STEP);
        Some(step.max(room).unwrap_or_default())
    }

    /// When the engine must wake for a frame without a command: a USB retry, the earliest scene that moves, or the
    /// next frame of a calibration fade. `None`: block (but for a calibration's idle deadline, `next_timer`).
    pub(super) fn next_wake(&self) -> Option<Instant> {
        let retry = self.pending.iter().map(|p| p.due).min();
        let scenes = self
            .scenes
            .iter()
            .filter(|(_, s)| s.connected)
            .flat_map(|(id, s)| <[_; 2]>::from(self.dues(id, s)))
            .flatten()
            .min()
            .map(|t| self.epoch + t);
        [retry, scenes, self.next_calibration_frame()]
            .into_iter()
            .flatten()
            .min()
    }

    /// Renders every scene whose time has come, and puts the light of the sleep mode on those that wait for it
    /// alone: one write for both when both are due.
    pub(super) fn render_due(&mut self) {
        let now = self.now();
        let due: Vec<(DeviceId, bool)> = self
            .scenes
            .iter()
            .filter(|(_, s)| s.connected)
            .filter_map(|(id, s)| {
                let (effect, light) = self.dues(id, s);
                let render = effect.is_some_and(|t| t <= now);
                (render || light.is_some_and(|t| t <= now)).then(|| (id.clone(), render))
            })
            .collect();
        for (id, render) in due {
            if render {
                self.render_scene(&id);
            } else {
                self.send_scene(&id);
            }
        }
    }

    /// A key went down or up (already without key repeat). Reactive effects get it with the engine's time; the
    /// preview gets the keys that are down. Nothing is kept or logged.
    pub(super) fn on_key(&mut self, press: KeyPress, state: KeyState) {
        if !self.input.needs.any() {
            return; // an event that was already on its way when the registration ended
        }
        let key = press.key;
        // For the Caps Lock light alone the window names no other key; one may still be on its way from before.
        if !self.input.needs.every_key && key != KeyId::CapsLock {
            if state == KeyState::Down {
                self.on_press();
            }
            return;
        }
        // A release is of what the press was, whatever has changed since.
        let struck = match state {
            KeyState::Down => self.strike(press),
            KeyState::Up => {
                let down = self.input.down.get(&press);
                down.cloned().unwrap_or_else(|| key.into())
            }
        };
        self.someone_there(Some(struck.clone()));
        if key == KeyId::CapsLock {
            if self.caps_shown() {
                self.signs.caps_moved(Instant::now());
            }
            self.update_signs();
        } else if state == KeyState::Down {
            self.recheck_caps();
        }
        match state {
            KeyState::Down => {
                self.arm_held_check();
                self.input.down.insert(press, struck.clone());
            }
            KeyState::Up => {
                self.input.down.remove(&press);
            }
        }
        self.show_key(press, &struck, state);
    }

    /// Where the key of `press` lies, when its board told and can be told apart from the others.
    fn strike(&self, press: KeyPress) -> Struck {
        let lies = press.at.and_then(|at| {
            let (id, key) = self.key_at(self.key_identity(at.board), at.cell)?;
            self.alone(id).map(|_| (id.clone(), key))
        });
        Struck {
            typed: press.key,
            lies,
        }
    }

    /// The key at the matrix place `cell` of a connected board with the ids `board`.
    fn key_at(&self, board: Option<(u16, u16)>, cell: (u8, u8)) -> Option<(&DeviceId, KeyId)> {
        let connected = self.devices.iter().filter(|d| d.connected());
        let with_ids = connected.filter_map(|d| Some((d, d.live.as_ref()?)));
        with_ids
            .filter(|(_, live)| Some(live.info.usb) == board)
            .find_map(|(d, live)| {
                let mut keys = live.layout.switches().zip(&live.layout.keys);
                let (_, key) = keys.find(|(at, _)| *at == cell)?;
                Some((&d.id, key.id.base()))
            })
    }

    /// The window gives up a key it had named: it is up for the effects and the preview. Nobody did anything, so it
    /// says nothing of someone being there.
    pub(super) fn on_let_go(&mut self, press: KeyPress) {
        let Some(struck) = self.input.down.remove(&press) else {
            return;
        };
        // It may well be down still: the sleep mode goes on counting it, with no name.
        self.input.unnamed |= self.input.needs.activity;
        self.show_key(press, &struck, KeyState::Up);
    }

    /// A press that went down or up, for the scenes and the preview. Two presses may be one key of a board (two keys
    /// set alike, or another keyboard's): it goes down with the first and up with the last.
    fn show_key(&mut self, press: KeyPress, struck: &Struck, state: KeyState) {
        // A release always reaches the scenes, so a key held when the pause began does not stay lit.
        if !self.paused() || state == KeyState::Up {
            let t = self.now();
            for (id, scene) in &mut self.scenes {
                let key = struck.on(id);
                let mut others = self.input.down.iter().filter(|(p, _)| **p != press);
                if !others.any(|(_, other)| other.on(id) == key) {
                    scene.push_input(KeyEvent { key, state, t });
                }
            }
            self.render_due();
        }
        // Scenes `render_due` rendered pushed already; an unchanged state is not sent twice.
        self.push_previews();
    }

    /// Some key that is not named was pressed.
    pub(super) fn on_press(&mut self) {
        if !self.input.needs.any() {
            return;
        }
        // The input window asks about a key it does not name.
        self.input.unnamed |= self.input.needs.activity;
        self.someone_there(None);
        self.recheck_caps();
    }

    /// Windows says that a key is held, named or not.
    pub(super) fn on_still_held(&mut self) {
        if self.input.needs.activity {
            self.someone_there(None);
        }
    }

    /// A key, or word of one: the sleep mode brings the light back, from `key` where it has a name.
    fn someone_there(&mut self, key: Option<Struck>) {
        let now = Instant::now();
        self.input.vouched = Some(now);
        if self.sleep.seen(now, key) {
            self.reconcile();
        }
    }

    /// Caps Lock pressed while an elevated window had the focus was never heard, so Windows is asked again with any
    /// press: a wrong light mends itself with the next key.
    fn recheck_caps(&mut self) {
        if self.caps_shown() {
            self.signs.pressed(Instant::now());
            self.update_signs();
        }
    }

    /// Whether a key is down, as far as the engine has heard.
    fn holding(&self) -> bool {
        !self.input.down.is_empty() || self.input.unnamed || self.signs.fn_down()
    }

    /// Before a key counts as down by name: the first one starts the checks.
    fn arm_held_check(&mut self) {
        if self.input.down.is_empty() {
            self.input.check_at = Some(Instant::now() + self.held_check);
        }
    }

    /// When the keys down by name are next asked about. `None` while there is none: nothing is armed for it.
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
        self.input.unnamed = false;
        let down = std::mem::take(&mut self.input.down);
        if down.is_empty() {
            return;
        }
        let t = self.now();
        for (id, scene) in &mut self.scenes {
            let keys: BTreeSet<KeyId> = down.values().map(|struck| struck.on(id)).collect();
            for key in keys {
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
        let keys_down = self.keys_down(id);
        let board = self.lock_board(id);
        let layer = self.shows_fn(id).then_some(id);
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
        let frame = self
            .signs
            .over(id, board, layer, &scene.raw, &scene.keys, &scene.switches);
        if scene
            .last_preview
            .as_ref()
            .is_some_and(|(shown, down)| *shown == *frame && *down == keys_down)
        {
            return;
        }
        let frame = frame.into_owned();
        scene.last_preview = Some((frame.clone(), keys_down.clone()));
        self.preview.push(Event::Preview {
            device: id.clone(),
            frame,
            keys_down,
        });
    }

    pub(super) fn preview_event(&self, id: &DeviceId) -> Option<Event> {
        let scene = self.scenes.get(id).filter(|s| !s.raw.is_empty())?;
        let board = self.lock_board(id);
        let layer = self.shows_fn(id).then_some(id);
        let frame = self
            .signs
            .over(id, board, layer, &scene.raw, &scene.keys, &scene.switches);
        Some(Event::Preview {
            device: id.clone(),
            frame: frame.into_owned(),
            keys_down: self.keys_down(id),
        })
    }

    /// The keys of the board that are held.
    fn keys_down(&self, id: &DeviceId) -> Vec<KeyId> {
        let down = self.input.down.values().map(|struck| struck.on(id));
        down.collect::<BTreeSet<_>>().into_iter().collect()
    }

    pub(super) fn preview_ids(&self) -> Vec<DeviceId> {
        self.scenes.keys().cloned().collect()
    }

    /// Every key is needed while an effect on a connected keyboard reads keys, someone watches the preview or the sleep
    /// mode brings the light back from the key; Caps Lock while a board can show its light; that some key was pressed
    /// while the sleep mode is on; and the key locks, where `Fn` is held, or that a profile was switched, while their
    /// light is on and a board is there that tells of them. Raw Input is registered only while any of these holds.
    /// A board in a layout check or a calibration shows no effect, so it needs none; nor does any while the light is
    /// switched off. What the locks have off is still followed then: it is told once, not again when the light is on.
    pub(super) fn update_input(&mut self) {
        let caps_needs = self.caps_shown();
        if !caps_needs {
            self.signs.cancel_checks();
        }
        let effect_needs = self.light
            && self.devices.iter().any(|d| {
                d.connected()
                    && d.live
                        .as_ref()
                        .is_some_and(|live| live.check.is_none() && live.calibration.is_none())
                    && self.scenes.get(&d.id).is_some_and(|scene| scene.listens)
            });
        let settings = self.profiles.settings();
        let sleep_needs = Sleep::wanted(settings) && self.board_there() && self.light;
        // The window's labels are those of the `Fn` layer while `Fn` is held.
        let fn_wanted = settings.fn_layer && self.light || self.legends.watching();
        // Looked for only while something asks: this runs with every animated frame.
        let tells = (settings.lock_light || fn_wanted) && self.key_board_there();
        let locks = settings.lock_light && tells;
        // Only while a board can blink: such a key wakes the light.
        let every_profile =
            self.blinks_profiles() && self.devices.iter().any(|d| self.can_blink(&d.id));
        // Each time they are wanted again is a new round.
        let again = locks && !self.input.needs.locks;
        let needs = KeyNeeds {
            every_key: effect_needs
                || self.preview.has_clients()
                || sleep_needs && settings.sleep_effect == SleepEffect::Key,
            caps_lock: caps_needs,
            activity: sleep_needs,
            locks,
            lock_round: self.input.needs.lock_round.wrapping_add(u32::from(again)),
            fn_held: fn_wanted && tells,
            profile_of: self.profile_keys_of(),
            every_profile,
        };
        if needs == self.input.needs {
            return;
        }
        let before = std::mem::replace(&mut self.input.needs, needs);
        if !needs.every_key && (before.every_key || !needs.any()) {
            // No release will be heard any more: a key held now must not stay lit when its board comes back.
            let holding = self.holding();
            self.release_keys();
            self.push_previews();
            // It may well be down still: the sleep mode goes on counting it, with no name.
            self.input.unnamed = holding && needs.activity;
        }
        if !needs.activity {
            self.input.unnamed = false;
        }
        // The window forgets them too, and hears of none until they are wanted again.
        if before.locks && !needs.locks {
            self.signs.forget_locks();
        }
        self.host.input_needs(needs);
        if before.fn_held && !needs.fn_held && self.signs.release_fn() {
            self.show_signs();
        }
    }

    /// The USB ids, as Windows names it, of the shown board, while its profile is asked for and it tells of its keys.
    fn profile_keys_of(&self) -> Option<(u16, u16)> {
        let shown = self.legends.shown().filter(|_| self.labels_askable())?;
        let board = self.alone(shown)?;
        let live = self
            .devices
            .iter()
            .find(|d| &d.id == shown)?
            .live
            .as_ref()?;
        let factory = self.slots[live.slot].brand.factory;
        factory.key_interface()?;
        let same =
            |u: &&UsbId| matches_usb(factory, **u) && factory.base_usb(u.vid, u.pid) == board;
        self.usb.iter().find(same).map(|u| (u.vid, u.pid))
    }

    /// Whether a keyboard is there that the engine can light.
    fn board_there(&self) -> bool {
        self.devices.iter().any(|d| d.connected())
    }

    /// Whether a connected board can show the Caps Lock light now. One in a layout check or a calibration cannot.
    fn caps_shown(&self) -> bool {
        self.light
            && self.profiles.settings().caps_light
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
    /// paused it stays as it is: nothing is written for it until the pause ends. Switched off, the light shows none, in
    /// the window's picture either.
    pub(super) fn read_signs(&mut self) -> bool {
        if !self.light {
            return self.signs.show(None, None);
        }
        if self.paused() {
            return false;
        }
        let settings = self.profiles.settings();
        let caps = (settings.caps_light && self.host.caps_lock()).then_some(settings.caps_color);
        let lock = settings.lock_light.then_some(settings.lock_color);
        self.signs.show(caps, lock)
    }

    /// Shows a change of the signs on every board: over the frame it has, so no effect starts afresh.
    fn update_signs(&mut self) {
        if self.read_signs() {
            self.show_signs();
        }
    }

    /// Brings what lies over the look to the boards and to those who watch.
    pub(super) fn show_signs(&mut self) {
        self.rescale_all();
        self.push_previews();
    }

    /// What the input window says of the boards themselves.
    pub(super) fn on_board_event(&mut self, event: BoardEvent) {
        match event {
            BoardEvent::Locks {
                round,
                boards,
                pressed,
            } => self.on_locks(round, boards, pressed),
            BoardEvent::Fn { boards } => self.on_fn(boards),
            BoardEvent::Profile { board } => self.on_profile_key(board),
        }
    }

    /// A key that switches the profile was let go on `board`.
    fn on_profile_key(&mut self, board: (u16, u16)) {
        let light = self.input.needs.every_profile;
        // One that was on its way when another board came to be shown says nothing of this one.
        if !light && self.input.needs.profile_of != Some(board) {
            return;
        }
        // Found before anything is woken: a key of two boards of one model, or of one in a layout check, says nothing.
        let identity = self.key_identity(board);
        let Some(id) = identity.and_then(|board| self.followed(board)) else {
            return;
        };
        // Someone is there, and a blink on a board gone dark would not be seen.
        if light {
            self.someone_there(None);
        }
        self.profile_switched(&id);
    }

    /// The boards whose `Fn` is held, all of them.
    fn on_fn(&mut self, boards: Vec<(u16, u16)>) {
        // Off, or one that was on its way when it was turned off.
        if !self.input.needs.fn_held {
            return;
        }
        let until = self.sleep.held_until(Instant::now());
        let boards = boards.into_iter().filter_map(|usb| self.key_identity(usb));
        let pressed = self.signs.hold_fn(boards.collect(), until);
        if !pressed.is_empty() {
            // Asked before anything is drawn: a board that never told shows no map until it has.
            if self.light && self.profiles.settings().fn_layer {
                self.read_fn_layers(&pressed);
            }
            self.someone_there(Some(KeyId::Fn.into()));
        }
        self.show_signs();
        self.publish_labels();
    }

    /// What the keyboards' key locks have off, all of it: it replaces what was told before.
    fn on_locks(
        &mut self,
        round: u32,
        boards: Vec<((u16, u16), Cells)>,
        pressed: Option<((u16, u16), (u8, u8))>,
    ) {
        // Off, or one that was on its way when the locks stopped being wanted, also if they are wanted again.
        if !self.input.needs.locks || round != self.input.needs.lock_round {
            return;
        }
        // Boards with the same ids cannot be told apart: nothing is kept for them.
        let mut locked: HashMap<(u16, u16), Cells> = HashMap::new();
        for (usb, cells) in boards {
            if let Some(board) = self.key_identity(usb) {
                locked
                    .entry(board)
                    .and_modify(|other| *other = Cells::default())
                    .or_insert(cells);
            }
        }
        let changed = self.signs.set_locks(locked);
        if let Some((usb, at)) = pressed {
            let lies = self.key_at(self.key_identity(usb), at);
            let key = lies.map(|(_, key)| key.into());
            self.someone_there(key);
        }
        if changed {
            self.show_signs();
        }
    }

    /// The USB ids that a provider whose boards tell of their keys reports for the one that USB shows as `usb`.
    fn key_identity(&self, (vid, pid): (u16, u16)) -> Option<(u16, u16)> {
        let mut factories = self.slots.iter().map(|s| s.brand.factory);
        let factory = factories
            .find(|&f| f.key_interface().is_some() && matches_usb(f, UsbId { vid, pid }))?;
        Some(factory.base_usb(vid, pid))
    }

    /// Whose locks `id` shows, while there are any.
    fn lock_board(&self, id: &DeviceId) -> Option<(u16, u16)> {
        self.signs.locking().then(|| self.alone(id)).flatten()
    }

    /// Whether `id` shows its `Fn` layer: `Fn` is held on it and on no board that could be it, it is in no layout check
    /// or calibration, and it is not about to tell its layer for the first time.
    fn shows_fn(&self, id: &DeviceId) -> bool {
        // Nothing is looked up while no `Fn` is held. It may be heard for the window's labels alone.
        if !self.light || !self.signs.fn_down() || !self.profiles.settings().fn_layer {
            return false;
        }
        let live = self.devices.iter().find(|d| &d.id == id);
        live.and_then(|d| d.live.as_ref())
            .is_some_and(|l| l.check.is_none() && l.calibration.is_none())
            && self.alone(id).is_some_and(|usb| self.signs.fn_down_on(usb))
            && (self.signs.knows(id) || !self.fn_queries.under_way(id))
    }

    /// The USB ids of `id`, unless another board has them too. Such boards cannot be told apart, so neither shows what
    /// is told of one of them.
    pub(super) fn alone(&self, id: &DeviceId) -> Option<(u16, u16)> {
        let live = self.devices.iter().find(|d| &d.id == id)?.live.as_ref()?;
        let factory = self.slots[live.slot].brand.factory;
        let board = live.info.usb;
        let plugged = self
            .usb
            .iter()
            .filter(|&&u| matches_usb(factory, u) && factory.base_usb(u.vid, u.pid) == board);
        let listed = self.devices.iter().filter(|d| {
            let same = |l: &Live| l.slot == live.slot && l.info.usb == board;
            d.connected() && d.live.as_ref().is_some_and(same)
        });
        (plugged.count() <= 1 && listed.count() <= 1).then_some(board)
    }

    /// Whether a board is plugged in that tells of its keys and whose vendor SDK can light it.
    fn key_board_there(&self) -> bool {
        self.slots.iter().any(|s| {
            !matches!(s.state, SlotState::Unavailable(_))
                && s.brand.factory.key_interface().is_some()
                && self.usb.iter().any(|&u| matches_usb(s.brand.factory, u))
        })
    }

    /// After boards came or went: which of them can be told apart may have changed with them.
    pub(super) fn show_signs_anew(&mut self) {
        // A board that these writes find gone is retried here: the round that follows would take it for old news.
        let down = self.disconnected();
        self.rescale_all();
        self.push_previews();
        self.retry_new_disconnects(&down);
    }

    /// Composes anew the frame of each board that is back from a layout check or a calibration: a `Fn` pressed
    /// meanwhile and still held is not on the one it was handed back, which nothing else makes again on a still look. A
    /// layer nothing is known of is asked for.
    pub(super) fn compose_returned(&mut self) {
        let held_back = |live: &Live| live.check.is_some() || live.calibration.is_some();
        let now: Vec<DeviceId> = self
            .devices
            .iter()
            .filter(|d| d.live.as_ref().is_some_and(held_back))
            .map(|d| d.id.clone())
            .collect();
        for id in mem::replace(&mut self.held_back, now) {
            if self.held_back.contains(&id) {
                continue;
            }
            let held = self.alone(&id).filter(|&usb| self.signs.fn_down_on(usb));
            if let Some(usb) = held.filter(|_| !self.signs.knows(&id)) {
                self.read_fn_layers(&[usb]);
            }
            self.send_scene(&id);
            self.push_preview(&id);
        }
    }

    /// Asks Windows for Caps Lock again when that is due, gives up on a `Fn` whose release is overdue, and moves a
    /// blinking key on.
    pub(super) fn check_signs(&mut self) {
        let now = Instant::now();
        if self.signs.take_blink(self.legends.now()) {
            self.show_signs();
        }
        if self.signs.expire_fn(now) {
            self.show_signs();
        }
        if self.signs.take_check(now) {
            self.update_signs();
        }
    }

    /// A board may have lost its frame in a system sleep with USB saying nothing: every frame goes out once more.
    fn send_again(&mut self) {
        for slot in &mut self.slots {
            if let Some(provider) = slot.provider() {
                provider.forget_sent();
            }
        }
        for dev in &mut self.devices {
            let connected = dev.connected();
            let Some(live) = dev.live.as_mut() else {
                continue;
            };
            live.unsent |= live.frame.is_some();
            // A check's key and a calibration's pattern are no frames of a scene: nothing else sends them again.
            if !connected || live.check.is_none() && live.calibration.is_none() {
                continue;
            }
            let Some(provider) = self.slots[live.slot].provider() else {
                continue;
            };
            if let Err(e) = show_again(provider, dev) {
                log::warn!("{}: cannot show the pattern again: {e}", dev.id);
            }
        }
    }

    /// The session locked, the display went off, their opposites, and the PC woke from sleep.
    pub(super) fn on_power(&mut self, event: platform::system_events::PowerEvent) {
        use platform::system_events::PowerEvent::*;
        // Windows says "on" also as it dims the screen.
        let was_off = self.pause.display_off;
        match event {
            SessionLocked => self.pause.locked = true,
            SessionUnlocked => self.pause.locked = false,
            DisplayOff => self.pause.display_off = true,
            DisplayOn => self.pause.display_off = false,
            Resumed => {
                // A question from before the PC slept has no answer any more.
                self.fn_queries.clear();
                self.legends.outdate();
                self.send_again();
            }
        }
        let settings = self.profiles.settings();
        let wakes = match event {
            SessionUnlocked => settings.wake_unlock,
            DisplayOn => settings.wake_screen && was_off,
            SessionLocked | DisplayOff | Resumed => false,
        };
        if wakes {
            self.sleep.seen(Instant::now(), None);
        }
        // The keyboard may have been set otherwise while the session was away or the screen off.
        if event == SessionUnlocked || event == DisplayOn && was_off {
            self.legends.outdate();
        }
        // Win+L, Ctrl+Alt+Del and the like: key releases are not delivered while the other desktop has the keyboard.
        if matches!(event, SessionLocked | SessionUnlocked) {
            self.release_keys();
        }
        // Its release may not be heard. The input window is then asked to say anew where it is held: that comes after
        // all it said before, so a press it had told meanwhile is not lost with the old ones.
        if matches!(event, SessionLocked | DisplayOff | Resumed) {
            if self.signs.release_fn() | self.signs.stop_blinks() {
                self.show_signs();
            }
            if self.input.needs.fn_held {
                self.host.tell_fn_anew();
            }
        }
        // It may have changed while nothing was heard.
        if matches!(event, SessionUnlocked | DisplayOn) && self.caps_shown() {
            self.signs.caps_moved(Instant::now());
        }
    }
}
