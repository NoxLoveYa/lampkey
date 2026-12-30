//! Keeps the keyboards showing the effective profile (the draft when one is live, else the saved active profile):
//! builds one scene per keyboard, renders when a scene is due, applies brightness and the board's switch correction,
//! sends, feeds the preview, and
//! decides what is needed of the keys. The only timer the engine owns besides the USB retry is the earliest due
//! time of a scene that moves, by its effect or by the sleep mode's fade; a static profile has none.

use std::time::{Duration, Instant};

use led_core::{
    BoardEvent, DeviceId, KeyEvent, KeyId, KeyState, Profile, device::Event, settings::SleepEffect,
};
use platform::raw_input::KeyNeeds;

use super::{
    Engine, Sleep,
    devices::send_frame,
    scene::{REACTIVE_FPS, Scene, interval},
    sleep,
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
        (self.sleep.dark() && self.preview.clients.is_empty()) || self.resting()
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
        // Before anything is rendered: a keyboard that comes back after none was there gets the full light.
        self.sleep.attend(self.board_there(), Instant::now());
        if self.resting() {
            self.sleep.settle();
        }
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
        let devices = &self.devices;
        // A board that lost its power has all its keys on again.
        self.signs
            .keep_locks(|id| devices.iter().any(|d| &d.id == id && d.connected()));
        self.relight_unscheduled();
        self.resend_unsent();
        self.update_input();
        if relit {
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
    /// out once at full light.
    pub(super) fn leave_lit(&mut self) {
        self.sleep.full_at_once();
        // Also a board still waiting for room to take the end of a fade.
        let revision = self.sleep.revision();
        let behind = self.scenes.iter().filter(|(_, s)| s.lit != revision);
        let ids: Vec<DeviceId> = behind.map(|(id, _)| id.clone()).collect();
        for id in ids {
            self.put_scene(&id, true);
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
        let woke = woke.map(|key| self.legends.pressed_at(id, key));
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
        // which carries what it had.
        let moving = fading || scene.lit != revision;
        if moving && !stays && scene.connected && scene.wrote_at.is_some_and(|at| now < at + fast) {
            return;
        }
        (scene.lit, scene.lit_at) = (revision, Some(now));
        let mut frame = self.signs.over(id, &scene.raw, &scene.keys);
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
        // A fade moves too, so the provider may smooth its steps.
        let still = (scene.still() || stays) && !fading;
        if live.frame.as_ref() == Some(&frame) && !live.unsent && !(still && scene.sent_moving) {
            log::debug!("{id}: frame unchanged, not written");
            return;
        }
        live.frame = Some(frame);
        scene.wrote_at = Some(now);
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

    /// When a connected scene is next to be rendered, unless nothing moves, and when the sleep mode's light is next
    /// to be put on the frame it has.
    fn dues(&self, id: &DeviceId, scene: &Scene) -> (Option<Duration>, Option<Duration>) {
        let Some((normal, fast)) = self.intervals_of(id) else {
            return (None, None);
        };
        let effect = (!self.paused()).then(|| scene.due(normal, fast)).flatten();
        (effect, self.light_due(scene, fast))
    }

    /// Every step while the light moves, and once after. No sooner than the board takes another frame.
    fn light_due(&self, scene: &Scene, fast: Duration) -> Option<Duration> {
        if self.resting() || !self.sleep.fading() && scene.lit == self.sleep.revision() {
            return None;
        }
        let step = scene.lit_at.map(|at| at + sleep::STEP);
        let room = scene.wrote_at.map(|at| at + fast);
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
    pub(super) fn on_key(&mut self, key: KeyId, state: KeyState) {
        if !self.input.needs.any() {
            return; // an event that was already on its way when the registration ended
        }
        // For the Caps Lock light alone the window names no other key; one may still be on its way from before.
        if !self.input.needs.every_key && key != KeyId::CapsLock {
            if state == KeyState::Down {
                self.on_press();
            }
            return;
        }
        if state == KeyState::Down {
            self.legends.key_down(key, self.signs.fn_held);
        }
        self.someone_there(Some(key));
        if key == KeyId::Fn {
            // Only the engine wants it: where `Fn` lies on the board is not known here, so no effect lights it.
            self.signs.fn_held = state == KeyState::Down;
            if self.signs.fn_held && self.profiles.settings().fn_layer {
                self.read_fn_layers();
            }
            self.update_signs();
            // The window labels the keys with what they do now.
            self.publish_changes();
            return;
        }
        if key == KeyId::CapsLock {
            if self.caps_shown() {
                self.signs.caps_moved();
            }
            self.update_signs();
        } else if state == KeyState::Down {
            self.recheck_caps();
        }
        let legends = &self.legends;
        if state == KeyState::Down && self.signs.works(|board| legends.pressed_at(board, key)) {
            self.show_signs();
        }
        match state {
            KeyState::Down => {
                self.arm_held_check();
                self.input.down.insert(key)
            }
            KeyState::Up => self.input.down.remove(&key),
        };
        self.show_key(key, state);
    }

    /// The window gives up a key it had named: it is up for the effects and the preview. Nobody did anything, so it
    /// says nothing of someone being there.
    pub(super) fn on_let_go(&mut self, key: KeyId) {
        if !self.input.down.contains(&key) {
            return;
        }
        // It may well be down still: the sleep mode goes on counting it, with no name.
        self.input.unnamed |= self.input.needs.activity;
        self.input.down.remove(&key);
        self.show_key(key, KeyState::Up);
    }

    /// A key that went down or up, for the scenes and the preview.
    fn show_key(&mut self, key: KeyId, state: KeyState) {
        // A release always reaches the scenes, so a key held when the pause began does not stay lit.
        if !self.paused() || state == KeyState::Up {
            let t = self.now();
            for (id, scene) in &mut self.scenes {
                let key = self.legends.pressed_at(id, key);
                scene.push_input(KeyEvent { key, state, t });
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
        if self.input.needs.activity {
            self.arm_held_check();
            self.input.unnamed = true;
        }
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
    fn someone_there(&mut self, key: Option<KeyId>) {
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
        !self.input.down.is_empty() || self.input.unnamed
    }

    /// Before a key counts as down: the first one starts the checks.
    fn arm_held_check(&mut self) {
        if !self.holding() {
            self.input.check_at = Some(Instant::now() + self.held_check);
        }
    }

    /// When the keys down are next asked about. `None` while no key is down: nothing is armed for it.
    pub(super) fn next_held_check(&self) -> Option<Instant> {
        self.input.check_at.filter(|_| self.holding())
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
        self.input.unnamed = false;
        let down = std::mem::take(&mut self.input.down);
        if down.is_empty() {
            return;
        }
        let t = self.now();
        for (id, scene) in &mut self.scenes {
            for &key in &down {
                scene.push_input(KeyEvent {
                    key: self.legends.pressed_at(id, key),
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
            keys_down: self.keys_down(id),
        })
    }

    /// The keys of the board that are held.
    fn keys_down(&self, id: &DeviceId) -> Vec<KeyId> {
        let down = self.input.down.iter();
        down.map(|&key| self.legends.pressed_at(id, key)).collect()
    }

    pub(super) fn preview_ids(&self) -> Vec<DeviceId> {
        self.scenes.keys().cloned().collect()
    }

    /// Every key is needed while an effect on a connected keyboard reads keys, someone watches the preview, the sleep
    /// mode brings the light back from the key or a light for the `Fn` layer, locked keys or profiles is on; Caps Lock
    /// while a board can show its light; and that some key was pressed while the sleep mode is on. Raw Input is registered only
    /// while any of these holds.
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
        let own_needs = (settings.fn_layer || settings.lock_light || settings.profile_light)
            && self.devices.iter().any(|d| {
                let live = d.live.as_ref().filter(|_| d.connected());
                live.is_some_and(|l| self.has_key_interface(l.slot))
            });
        let sleep_needs = Sleep::wanted(settings) && self.board_there();
        let needs = KeyNeeds {
            every_key: effect_needs
                || own_needs
                || self.preview.has_clients()
                || sleep_needs && settings.sleep_effect == SleepEffect::Key,
            caps_lock: caps_needs,
            activity: sleep_needs,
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
        self.host.input_needs(needs);
    }

    /// Whether a keyboard is there that the engine can light.
    fn board_there(&self) -> bool {
        self.devices.iter().any(|d| d.connected())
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
            // But for a held `Fn` that was let go: its dimmed picture is not to stay until the pause ends.
            return !self.signs.fn_held && self.signs.hide_fn();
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
    pub(super) fn show_signs(&mut self) {
        self.rescale_all();
        self.push_previews();
    }

    /// A key was turned off or on, or another profile taken. Which board said so is not told, so it counts for all of
    /// those that can.
    pub(super) fn on_board_event(&mut self, event: BoardEvent) {
        if !self.input.needs.any() {
            return;
        }
        let (BoardEvent::Lock(row, col) | BoardEvent::Profile(row, col)) = event;
        let mut keys = Vec::new();
        // Of these it is asked whether the profile is another one.
        let mut can_tell = Vec::new();
        for dev in self.devices.iter().filter(|d| d.connected()) {
            let live = dev.live.as_ref();
            let Some(live) = live.filter(|l| self.has_key_interface(l.slot)) else {
                continue;
            };
            let key = live.layout.keys.iter().find(|k| k.matrix == (row, col));
            keys.extend(key.map(|k| (dev.id.clone(), k.id)));
            if self.slots[live.slot].factory.fn_interface().is_some() {
                can_tell.push(dev.id.clone());
            }
        }
        self.someone_there(keys.first().map(|k| k.1));
        match event {
            BoardEvent::Lock(..) => {
                for (board, key) in &keys {
                    self.signs.lock_turned(board, *key);
                }
                self.show_signs();
            }
            BoardEvent::Profile(..) => {
                // Another profile has another layer, and `Fn` may well still be held.
                self.signs.outdate_layers();
                self.legends.outdate();
                let settings = self.profiles.settings();
                let (blinks, layers) = (settings.profile_light, settings.fn_layer);
                if layers && self.signs.fn_held {
                    self.read_fn_layers();
                }
                if !blinks {
                    return;
                }
                let (ask, rest): (Vec<_>, Vec<_>) = keys
                    .into_iter()
                    .partition(|(board, _)| can_tell.contains(board));
                for (board, key) in ask {
                    self.legends.profile_key(board, key);
                }
                if !rest.is_empty() {
                    self.signs.blink(rest, Instant::now());
                    self.show_signs();
                }
            }
        }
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

    /// Asks Windows for Caps Lock again when that is due, has the key of a profile blink, and takes the `Fn` layers that
    /// boards have answered with.
    pub(super) fn check_signs(&mut self) {
        let now = Instant::now();
        if self.signs.take_check(now) {
            self.update_signs();
        }
        if self.signs.take_blink(now) {
            self.show_signs();
        }
        if self.signs.take_layers(now) {
            self.show_signs();
        }
    }

    /// A board may have lost its frame in a system sleep with USB saying nothing: every frame goes out once more.
    fn send_again(&mut self) {
        for slot in &mut self.slots {
            if let Some(provider) = slot.provider() {
                provider.forget_sent();
            }
        }
        for live in self.devices.iter_mut().filter_map(|d| d.live.as_mut()) {
            live.unsent |= live.frame.is_some();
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
            Resumed => self.send_again(),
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
