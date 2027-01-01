# Lampkey architecture

Rust desktop app that drives keyboard RGB lighting. It lives in the system tray, opens a Slint GUI on demand, and talks to keyboards through vendor SDKs that it installs at runtime.

Status: built (the v3 window and daemon). Facts checked 2026-12-19: Wooting RGB SDK v1.8.0, Slint 1.19.1, nuk and nuk-desktop 2.5.0 (with tray-icon 0.28), libloading 0.9, ureq 3.6, minisign-verify 0.3.

## 1. Decisions at a glance

| Topic | Decision |
|---|---|
| Process model | Two processes from one exe: a tiny **daemon** (tray, lighting engine, devices) that always runs, and a **GUI** process (Slint) started on demand that exits when its window closes. |
| Slint renderer | `renderer-software` on `backend-winit`. No GPU context, smallest binary, partial redraw. |
| Providers | Built-in Rust crates, compiled into the exe, that load the vendor SDK library at runtime with `libloading`, where the brand has one. Only the vendor library is downloaded, never provider code. |
| Provider catalog | Signed JSON (minisign, Ed25519), HTTPS only, pinned SHA-256 per artifact, copy embedded in the exe for offline detection. |
| Reactive input | Windows Raw Input (`RIDEV_INPUTSINK`), registered only while a reactive effect, the Caps Lock light or the window's preview needs keys; on Wooting boards also the keys down as the board reports them on its own HID interface, read only, under the same rule. Not a low-level hook, not the Wooting Analog SDK. |
| Frame pacing | Event-driven. Static lighting means no timer at all. Animated lighting runs at the profile FPS (default 30), capped by the device. |
| Storage | JSON files. Settings and profiles in the roaming config dir, SDKs, catalog cache and logs in the local data dir. |
| Release | Single exe, no hard size target (CI guard at 25 MB). Portable zip from M0, per-user installer from M3. GitHub Actions CI. |
| OpenRGB | Not in v1. Fits later as an optional provider over its SDK server. |

## 2. Constraints

- Minimal resource use first: the app is tray-only most of the time.
- Windows first. Every OS call sits behind the `platform` crate for later Linux and macOS ports.
- Not v1: per-app profiles, audio or screen reactive. Only their extension points exist.
- Accessibility: keyboard-navigable, screen-reader readable (Slint `accessibility` feature). Status is never shown by color alone.
- Security: no native code runs without user consent plus hash and signature checks. The daemon code path never builds the HTTP client (`Http`); it is behind the `catalog` crate's `download` feature, which only the GUI turns on. CI compiles `cargo check -p daemon --all-targets` alone to keep that true. `lampkey.exe` holds both halves, so the claim is about the daemon's code, not the file.

## 3. Process model

### Options

| | A: one process, window created and destroyed | B: daemon + GUI process (chosen) |
|---|---|---|
| Idle RAM, GUI closed | ~20-35 MB. Slint's winit loop, font database and renderer caches stay after the window is dropped, and winit allows one event loop per process, so it cannot be torn down. | ~3-5 MB. The daemon never loads Slint, winit or fonts. |
| Code | No IPC. | IPC protocol (~10 message types), single-instance lock, version handshake. |
| Robustness | A GUI bug can stop the lighting. | GUI crash leaves lighting running. |
| Device ownership | Trivial. | Daemon is the sole owner of the vendor SDKs (they hold HID handles and global state). The GUI never loads them. |

B costs one small IPC layer and saves ~20-30 MB at idle, which is where the app spends its time. Both modes ship in **one exe**, selected by argument, so the two sides are always the same version.

### Launch rules

- `lampkey` (no argument, also the autostart command `lampkey --tray`): if a daemon runs, ask it to open the GUI and exit. Otherwise become the daemon. `--tray` skips opening the GUI.
- `lampkey --gui [--install <provider-id>]`: spawned by the daemon (`std::env::current_exe()`). It connects to the daemon's pipe, and exits if it cannot connect. `--install <provider-id>` opens the GUI on that vendor SDK's consent dialog; the tray's "SDK missing" notification starts it that way (the id is a plain name, anything else is a usage error).
- Single instance: per-session named mutex (`Local\led-setter`) on Windows. A Unix socket lock file later. `LAMPKEY_INSTANCE=<label>` (tests and measurements) gives a daemon its own mutex, pipe and window classes (`led-setter-system-events-<label>`, `lampkey-raw-input-<label>`) and turns its autostart off, so it never touches the owner's real `Run` value. The tray's message-only window has one class for every instance (`nuk-desktop-tray-control`); nothing looks it up.

### Daemon threads (all block, none poll)

- **main**, on Win32 `GetMessageW`: the tray icon and menu (`nuk_desktop::tray`, which runs this loop; `platform::tray` makes the menu lines and turns clicks into commands) and a hidden top-level window for session lock, display-off, USB and end-of-session messages (`platform::system_events`; message-only windows get no `WM_ENDSESSION`). Both feed the engine through its command channel.
- **lampkey-input**, on `GetMessageW`: the Raw Input message-only window (`platform::raw_input`), which also gets session lock and switch notices (`WTSRegisterSessionNotification`), desktop switches and the display state (`RegisterPowerSettingNotification`). Other threads do not post what they want of it: they store it and set an event the loop waits on, so a full message queue loses neither a registration nor the quit. It has a thread of its own, so a tray call that waits for the engine cannot hold up the closing of the key interfaces.
- **engine** (`crates/daemon/src/engine`), on `mpsc` `recv()` or, only while something is due, `recv_timeout(next due time)`: owns providers, profiles, drafts, scenes and effects. All vendor SDK calls run here, because the Wooting SDK is global and not thread-safe. The engine reaches the rest of the process only through the `Host` trait (`input_needs(KeyNeeds)`, `check_held_keys()`, `caps_lock()`, `fine_timer(bool)`, `tray(TrayModel)`, `settings(&Settings)`); `SystemHost` implements it for the real process and tests use a fake, so the engine has no Win32 code.
- **ipc**, on the named pipe: forwards GUI requests to engine, sends state back.

### IPC

- Transport: `interprocess` named pipe with a current-user-only DACL (the default pipe DACL grants Everyone read). Unix later: socket in `$XDG_RUNTIME_DIR`, mode 0700.
- **The pipe gives neither frames nor keys to other programs.** `Subscribe(Topic::Preview)` (frames and keys down) and `GetFrame` (a frame shows what a reactive look was told) are answered only for Lampkey's own window, whatever the look; anyone else gets an error and causes no key reading. Once per connection the daemon takes the client's process id (`GetNamedPipeClientProcessId`) and compares its native image path with its own (`platform::ipc::peer_is_this_program`); a client it cannot identify is refused. Every other request stays open to any program of the user. A new message that carries frames or keys follows the same rule, as `ShowLabels` does: what the keys of a board are set to is for that window only.
  - This is no wall against a program already running as the user: that one can read a keyboard itself, or act inside Lampkey's processes. It only keeps the pipe from handing keys out.
  - The hardware smoke tools (`crates/daemon/examples`) are programs of their own: the cargo feature `smoke-clients`, off by default and never in a release, admits every program, and such a daemon logs a warning at start.
- Framing: `u32` LE length + JSON serde enum, frames over 1 MB rejected. First message `Hello { protocol, app_version }`, answered with the daemon's own. After a `Hello` of another `protocol` the daemon answers everything but `Hello` and `OpenGui` (what a second launch sends) with `Error`, and a window that finds another protocol sends nothing: it shows "Restart Lampkey" and its window buttons alone. Another app version with the same protocol works as usual, under the same notice.
- Messages are `ipc::Request` / `ipc::Response` in `core` (protocol 21; the doc comment on `Request` defines profiles, drafts and how M1 painting maps onto them). Profiles: `ListProfiles`, `GetProfile`, `RenameProfile`, `DeleteProfile`, `SetActiveProfile`, `ImportProfile` (JSON payload, also how a new look is made), `PreviewProfile(draft)` (live, unsaved), `SaveProfile`, `RevertProfile`, `GetSettings`/`SetSettings`. Pushes after `Subscribe(Topic::{Devices, Preview, Profiles})`: `DeviceChanged`, `DeviceRemoved`, `Preview { device, frame, keys_down }`, `ProfilesChanged`, `ActiveProfile`. SDK install (protocol 4): a `DeviceEntry` in status `SdkMissing` carries `sdk_offer` (provider, vendor, version, license and its URL, download host, size, hash, from the catalog); `ReloadProvider{id}` / `UnloadProvider{id}` (the daemon half answers "not supported yet" until the install flow lands); push `ProviderChanged{provider}`. Switch colour correction (protocol 7, `docs/SWITCHES.md`): `DeviceEntry.switch`, `SetSwitch{device, switch}`, `ShowCalibration{device, pattern, plain}`, `EndCalibration{device}`. `Applied(reason)` (protocol 11) answers a `SetSwitch` that holds but was not saved or did not reach the board; `Error` means refused. The light (protocol 20): `SetLight(bool)`, pushed as `Event::Light(bool)` on `Topic::Devices`, also right after the subscription while it is off. `DeviceStatus::Refused` (protocol 21). Planned, not in the protocol yet: `Quit`.
- The daemon is the only writer of profiles and settings. The GUI writes only SDK files during install, then sends `ReloadProvider{id}`.

### Resource targets (acceptance numbers)

| State | Private bytes | CPU | Wakeups/s (our threads, 60 s) |
|---|---|---|---|
| Daemon, static, GUI closed | ≤ 5 MB (stretch 3) | 0.0 % | 0 |
| Daemon, animated 30 FPS | ≤ 6 MB | ≤ 0.5 % of one core | ≈ FPS |
| Daemon, reactive, no keys pressed | ≤ 6 MB | 0.0 % | 0 |
| GUI open, nothing animating | ≤ 50 MB | 0 % | 0 (Slint timer only while a preview animates) |
| GUI closed | process gone | 0 | 0 |

`scripts/measure-idle.ps1` samples `PrivateMemorySize64` and CPU time from `Get-Process`, and the `\Thread(lampkey*)\Context Switches/sec` counter. `-Effect <wave|fade|ripple|...> -Fps <n> [-Tap]` sets that profile through `profile_smoke` first (and removes it after); `-Tap` presses a key before sampling.

`scripts/measure-motion.ps1 -Mode rate|press` (starts its own daemon, instance `motion`, with the debug log) times frame writes on the board: `rate -Effect wave -From 15 -To 60` the time from `SetSettings` to the new cadence, `press -Effect fade|ripple -Fps n` the first frame after a key press and the gaps while it fades. It lines the daemon's `frame write took` log lines up with marks from `profile_smoke motion`. Measured (60HE+): a cap change reaches the board in one new interval (first write 16 to 35 ms after the request); first reactive frame 16 ms after the press (one SDK write); fade gaps equal the cap's interval (68, 34, 18 ms).

Power: animation pauses while the session is locked or the display is off (setting, default on). After a system sleep (`PBT_APMRESUMEAUTOMATIC`) the last frame is sent again, past what the provider remembers it sent (`Provider::forget_sent`, called for nothing else), and so is the pattern of a running layout check or calibration.

## 4. Slint setup

- Features: `default-features = false`, `features = ["std", "compat-1-2", "backend-winit", "renderer-software", "accessibility", "unstable-winit-030"]`.
- UI kit: widgets, window shell, tokens, font, message and frame are `native-ui-kit` (crate `nuk`, a git tag in the root `Cargo.toml`); `crates/gui` keeps what only Lampkey has. It reads the theme and reduced motion itself: the theme is its own setting.
- Window frame (Windows, the kit's): the window is frameless (`no-frame`) and draws its own title bar. `unstable-winit-030` gives access to the winit window: it is created with `undecorated_shadow` and round corners, and a drag on the title bar or on a 5 px border grip calls winit's `drag_window` / `drag_resize_window`, so the OS runs move, resize and Aero Snap. Other OSes keep the native frame.

### Drawing core

`crates/gui/src/draw` draws the keyboard. A `Board` is one picture of a layout with its light on the page around it; a `Cover` is the small picture of a look. `ui/board.slint` shows a board and takes the pointer and the keys. What does not depend on the key colours is worked out once per size and theme.

### Looks session

`crates/gui/src/look` holds what the window shows of a look:

- **Drafts:** unsaved edits, one file per look in `drafts/` of the data folder, written atomically. A damaged file is renamed `<name>.bad`, never deleted. One that cannot be read now, or that a newer Lampkey wrote, stays where it is; a message about unreadable or unwritten drafts stays until it is closed.
- **Saved look and preset in use:** a preset the user has not touched is a profile in `in-use.json`; it is left out of My looks until it is saved or edited.
- **Timing:** an edit is written to its draft 500 ms after the last change. When the window closes, a draft waits and the keyboard shows the saved look; opening the window again shows the draft.
- **Preset files:** the Yours folder and the cached online presets are read on a worker. The old list stays until the new one is there, the app's own changes show at once, and an older reading is dropped. Yours holds at most 500 files: one more is refused, and a message says how many are not listed.
- **Log off:** drafts are written at once when the session ends (`platform::system_events`, then `keep_edits()`). There and when the window closes, the GUI then waits, 1 s at most, until the daemon has answered its last requests (`Client::flush`): a request only in the pipe is lost when either process ends first. Windows asks and ends one program at a time (`WM_QUERYENDSESSION`, then `WM_ENDSESSION`, then the next program), so the daemon lowers its shutdown level (`SetProcessShutdownParameters`, 0x27F under the default 0x280) and is ended after the window. A log off that is cancelled before the GUI's turn costs nothing. Tools that close programs without regard to the level (Restart Manager) are not covered.
- Why software: the UI is flat controls plus a keyboard canvas of ~110 rounded rects. The software renderer needs no OpenGL or D3D context (a GPU context costs tens of MB of driver memory per process), it redraws only dirty regions, and it keeps the exe small (Skia adds ~10 MB).
- Known limits that fit this UI: no rotation or `transform-scale`, no `inner-shadow`, text limited to western scripts. If CJK translations are added later, switching to `renderer-femtovg` is one Cargo feature change.
- License: Slint is used under the Slint Royalty-free Desktop License 2.0. Condition: show the `AboutSlint` widget on the About page.

## 5. Common key model and effects

### Key model (crate `core`)

```rust
pub struct Rgb { pub r: u8, pub g: u8, pub b: u8 }

/// Stable, keyboard-independent key name, based on USB HID usage page 0x07
/// plus extras (Fn, media, vendor keys). Serialized as text ("KeyW", "Space").
pub enum KeyId { /* ... */ }

pub struct KeyDef {
    pub id: KeyId,
    pub rect: [f32; 4],   // x, y, w, h in key units (1u = 19.05 mm)
    pub label: String,
    pub matrix: (u8, u8), // (row, col), provider-specific, opaque to the engine
}

pub struct Layout {
    pub id: String, pub name: String, pub model: String, pub variant: LayoutVariant,
    pub verified: bool, pub keys: Vec<KeyDef>, pub size: [f32; 2],
}
```

Built in M1 (`crates/core`): `key.rs` (`KeyId`, W3C `code` names plus `Grid<n>` for generic grids), `color.rs` (`Rgb`, `Frame`), `layout.rs` (`Layout::validate`, `generic_grid`), `provider.rs` (traits, `DeviceInfo`, `LayoutStatus`), `device.rs` (IPC device payloads, `DeviceStatus`), `devices_file.rs` (`devices.json`), `ipc.rs` (messages, protocol 2).

- Layouts are JSON data files, one per model and physical layout, in the folder of their brand's provider crate (`layouts/wooting/80he-iso.json`). A provider returns the layout id for a device. They are packed into the program (section 6, "Brands and layout files").
- A frame is `Vec<Rgb>` in layout key order. The provider maps it to LEDs.
- Space bar LEDs: on 60 / 80 % boards (non-split) each light under the space bar is a layout key `Space.n` (`KeyId::SpaceLed`, left to right, `KeyId::base()` is `Space`), so effects and paint work per light; a 60HE and an 80HE ANSI / ISO have four (no `Space.3`), the 60HE V2 and 80HE JIS five, and `Layout::space_lights` lists a board's; `Space` stays the physical key (Raw Input, layout check, switch overrides). Full-size, TKL, Wooting One / Two and split-bar layouts keep one `Space`. Reading a per-key map goes through `key::lookup` / `color::lookup_color`: the exact key, else `KeyId::fallback()` (`Space.n` reads `Space`; `Space` on a one-LED board shows the average of the painted `Space.n`); a mask covers the bar when any segment is in it (`key::in_set`). `Layout::slots(key)` is every slot of a physical key and `Layout::covers(key)` says whether a board shows it. A reactive effect lights every slot of the pressed physical key (a Space press starts one ripple ring per light). `KeyDef.extra_leds` is gone: one key, one cell. Reference: `docs/SPACE-LEDS.md`.
- Profiles store colors by `KeyId`, so one profile works on any keyboard. Keys a keyboard lacks are ignored.
- Effects sample at key centers in key units, normalized to the layout bounds, so a wave crosses a 60 % and a full-size board at the same visual speed.

### Effect trait (crate `effects`)

```rust
pub enum Next { Static, At(Duration), OnInput }   // engine clock: time since the daemon epoch

pub struct FrameCtx<'a> {
    pub t: Duration, pub dt: Duration,
    pub keys: &'a [KeyId],         // frame slot -> key
    pub centers: &'a [[f32; 2]],   // key centers, 0..1 of the layout size (KeyGrid::from_layout)
    pub size: [f32; 2],            // layout size in key units, so a ripple is round on any board
    pub input: &'a [KeyEvent],     // presses and releases since the last frame
}

pub struct Rgba { pub rgb: Rgb, pub a: u8 }  // an effect leaves keys it does not draw at CLEAR

pub trait Effect: Send {
    fn render(&mut self, ctx: &FrameCtx, out: &mut [Rgba]) -> Next;
    fn needs_input(&self) -> bool { false }
}
```

v1 effects (`EffectSpec` in `core`: `static`, `paint`, `breathing`, `wave`, `spectrum`, `ripple`, `fade`; `effects::build` makes them): static color, per-key paint, breathing, wave, spectrum cycle, reactive ripple, reactive key fade. `Layer`, `Profile`, `Settings` and their files are in `core` (`effect.rs`, `profile.rs`, `settings.rs`, `profile_file.rs`) because IPC carries them. `effects::Compositor::new(&layers).render(&ctx) -> (Frame, Next)`; `layers[0]` is the top layer.

### Scenes

One more spec, `{ "type": "scene", "scene": "nebula", "colors", "speed", "direction", "settings"? }`: `core::Scene` names the scene and carries its metadata (`core/src/scene.rs`), `effects/src/scene/` draws it (`README.md` there). Scenes are not in `EffectKind::ALL`; the app's picker offers them with the other effects (`effect_list::all`), and they have presets of their own (`docs/PRESETS.md` A1.1).

**Settings of an effect** (the screens' word; code says *dial*): each effect declares its own in `core/src/dial/`, and `EffectSpec` of every effect but paint holds in `settings` the values that differ from their default (`{ "rest_low": 3.0 }`), so they come and go with the effect. `EffectSpec::validate` rejects an unknown id, a value out of range and a crossed pair; only `Dials::set`, which a screen uses, clamps. An effect reads them once, in `new`. "More settings" in Customise shows whatever an effect declares ([EFFECT-SETTINGS.md](EFFECT-SETTINGS.md)).

Versions, because an older build cannot parse a scene:

- A layer with a non-empty `settings`, or a scene added after 1.0.0, makes the file **schema 5**, a setting added after 1.2.0 **schema 6** (see Profile file in section 7).
- A profile or preset with a scene layer, or a layer whose `blend` is not the default, is otherwise **schema 4**. An older build skips the file as `UnknownSchema` (never renamed `.bad`) and lists such a preset as "Needs Lampkey X". With schema 3 it would have failed to parse the file and quarantined it.
- This build lists a file naming a scene it lacks as needing a newer app. A scene added **after a release that shipped scenes** needs a new schema number, or that release quarantines a saved profile that holds it.
- **IPC protocol 10**: messages carry the spec with its `settings`, so an older GUI or daemon is told to restart. (9 brought the scenes.)
- Code: `EffectSpec::Scene` in `crates/core/src/effect.rs`. How to add a scene: [crates/effects/src/scene/README.md](../crates/effects/src/scene/README.md).

### Compositor and scheduling

- A profile is an ordered list of layers. Each layer is an effect, an optional key mask, an opacity and a mix mode (`blend`). Per-key painting is a paint layer, so painted keys can sit on top of a wave.
- **Mix modes** (`core::BlendMode`, maths in `effects/src/compositor.rs`). A layer's light is its colour times its brightness times the effect's alpha. The default `blend` lets what is below show as far as a key is not lit: a dark key shows it, a dim one mixes with it, a fully lit one hides it. `cover` hides it with dark keys too (plain "over"), `add` and `brightest` join the lights, `tint` gives what is below the layer's colour, `reveal` and `cut_out` show or darken it where the layer is lit, `contrast` takes the difference. The lowest active layer is always `blend`; keys outside a mask are untouched in every mode. The flash limiter runs on the result of a stack with a scene, or with a plain effect that has settings changed from their defaults.
- The engine keeps one `Scene` per keyboard that has a layout: the `KeyGrid` of that layout, a compositor built from the profile's layers, the last frame before brightness (`raw`, what the preview shows), the `Next` of the last render and the key events waiting for the next one. A changed layer list rebuilds the scenes (effects hold state), a changed layout rebuilds one.
- The engine shows the *effective* profile: the draft when one is live, else the saved active profile. A draft (`PreviewProfile`, or an M1 paint request) belongs to the connection that made it and ends on `SaveProfile`, `RevertProfile`, a profile switch or when that connection closes.
- Frame interval = `1 / min(settings.fps_cap, profile.fps, device.max_fps)`. While a reactive layer (one that reads keys) animates, and for a key waiting to be shown, the rate is raised to 60 fps (still capped by `device.max_fps`; `scene::REACTIVE_FPS`, `Compositor::reactive_animating`): a fade that stepped at the 15 fps cap looked broken. The scene as a whole runs at that rate, a wave under a ripple included, and is back at its cap with the next render after the last fade or ring ends. A scene is due at:
  - `Next::Static` or `OnInput`, no key waiting: never. If every scene is never due and no USB retry is pending, the engine blocks on `recv()`. No timer exists.
  - `Next::At(t)`: `max(t, last render + interval)`. The effects ask for the next frame a few ms ahead (breathing, wave and spectrum step by one color level, at least 1 ms), so the interval is what sets the real rate: a scene never renders more often than the fps cap.
  - A key event waiting: `last render + reactive interval` (the next 60 fps frame slot).
  - A scene that never rendered, or whose board came back: now.
- A reactive effect returns `At(t + 1 ms)` while a ring or a fade is moving and `OnInput` otherwise, so holding a key is `OnInput`: the picture does not change until the release. After the last fade the engine sleeps again.
- Each render: composite, keep `raw`, multiply by `profile.brightness * settings.brightness`, send only when the result differs from the frame last written, then push `Event::Preview { device, frame: raw, keys_down }` to `Topic::Preview` subscribers. A brightness change re-sends without rendering. A frame write error marks the board disconnected and is retried; the request that caused it gets the error.
- Pause: `Power(SessionLocked | DisplayOff)` with `settings.pause_when_locked` stops all rendering and timers; the unlock or display-on event renders and sends once. Raw events keep updating `keys_down` but no scene is fed.
- `on_exit`: `Restore` calls `release()` on every provider (the board returns to its own lighting); `Keep` drops the providers without it, so the last frame stays. Both run on tray Quit and on Windows end-of-session, which ends the tray loop too.
- A thread that waits with `recv_timeout` wakes on the Windows clock tick, 15.6 ms, so 30 FPS would run at about 21. While `next_wake()` is `Some`, the engine tells the host (`Host::fine_timer(true)`), and `SystemHost` holds a `platform::timer::FineTimer`: `timeBeginPeriod(1)` plus an opt-out of Windows 11's timer-resolution throttling of hidden-window processes. It is dropped when the engine goes back to `recv()`, so a static profile keeps the default tick. The wait is rounded up to a whole millisecond, or the thread wakes early and waits twice per frame.

### Keypress input source

Chosen: **Raw Input**, for every keyboard. It is event-driven on the existing message loop, receives a read-only copy of input, and can filter by device. Windows (UIPI) withholds it while a window with administrator rights has the focus, so Wooting boards are read directly as well (below), which needs no rights.
- Rejected: low-level hook `WH_KEYBOARD_LL`. Every key in the system waits on our callback, it can block and inject keys, and anti-cheat and AV heuristics flag it.
- Rejected: Wooting Analog SDK. It polls (one wake per poll), works only on Wooting boards, and needs a separate SDK and plugin install.

- What is asked of the Raw Input window is a `platform::raw_input::KeyNeeds`, the sum of what needs keys: `every_key` (a reactive effect, the preview, or the sleep mode with the effect "From the key"), `caps_lock` (the Caps Lock light), `activity` (the sleep mode), `locks` (the light for locked keys) and `fn_held` (the light for the `Fn` layer), `profile_of` (the board whose profile a window shows) and `every_profile` (the light for profiles, not while the light is switched off). The keyboard is registered while any of them holds. A reactive effect counts only while a connected keyboard has a scene of the effective profile (draft included) with a layer that reads keys: with no board, or with its vendor SDK missing or unloaded, a reactive look reads nothing, since nothing could show it. A board in a layout check or a calibration shows no effect either, so it does not count until that ends. `caps_lock` holds only while the setting is on, nothing is paused and a connected keyboard with that key is in no layout check or calibration. The preview is a reason of its own for `every_key`. `locks` holds while the light for locked keys is on and a board that can tell of its key lock is plugged in, its vendor SDK neither missing nor failed; it names no key, and `lock_round` counts the times it began to hold. `fn_held` holds while the light for the `Fn` layer is on and such a board is there; it names no key either, and without it a held `Fn` is dropped as it is read, so it asks and wakes nothing. `profile_of` holds while a window shows a board that can tell of its keys and may be asked; it names that board's USB ids, and only a profile key let go on it leaves the window, as `BoardEvent::Profile`: no key, no place. `every_profile` holds while the light for profiles is on and a board can blink (Profile key, below); it says the same of every board. `activity` holds while the sleep mode is on with a time set and a keyboard is connected; for it the window also says, without names, that Windows calls a key held (`Heard::Held`, at the held check) and that all keys are up (`Heard::AllUp`). Without `every_key`, the window passes on the presses and releases of Caps Lock only (and those only for its light), and of any other key just that one was pressed (`Heard::Press`, for the light or `activity`): which key it was does not leave the window's thread, whether Raw Input or a board's interface reported it. When `every_key` or the registration ends, the keys down are released in the effects, and the window gives up every key it has named as down (`Heard::LetGo`), also when `every_key` is wanted again before its thread wakes: a press still on its way to the engine is then followed by its release. Nobody did anything, so it neither wakes the light nor keeps it; for the sleep mode such a key goes on counting as down, without a name. The engine evaluates the rule after every command and every timed wake-up, and calls `Host::input_needs` only when the answer changes; `SystemHost` hands the change to the Raw Input window, whose thread registers (`RIDEV_INPUTSINK | RIDEV_DEVNOTIFY`) or removes (`RIDEV_REMOVE`) the device; the last request wins. A request made before the window exists is applied when it attaches. Events still in flight after a change are dropped by the engine.
- Wooting key interface: the board's HID collection with usage page `FF53` sends input reports by itself while keys move, 4 bytes per moving key (matrix position, key code, packed byte with the actuated bit, travel; format learnt from the Analog SDK, no code of it used, `provider-wooting/src/keys.rs`). A key is down while its entry is actuated; missing from a report is up. The key code names the key: it is the HID usage the key is set to, which is what Raw Input reports (as a scan code) for a remapped key, and it needs no table per layout. The matrix position goes with it (press places, below). `Fn`, advanced keys and gamepad bindings have other key namespaces (of these `Fn 1`, the key lock and the profile keys are used, below) and are left to Raw Input. Older firmware (`FF54`, no actuated flag) is not read.
    A report holds 16 keys: when every slot is used, a key missing from it stays as it was. A report shorter than its 16 slots is dropped whole, as what it lacks would read as released, and nothing past them is read.
  - What a vendor's HID interface is, and how it is asked, is in `core/src/hid.rs` (`VendorHid`, `AppId`, `HidPort`). Finding, opening and describing an interface, for both modules below, is in `platform/src/hid/`, as are the overlapped transfers with a deadline that `vendor_ask` makes and the writing of light (section 6).
  - `platform::vendor_keys` opens the collection to read, shared with other programs, and never writes to it. One thread per board waits on an overlapped read (no polling: nothing wakes while no key moves) and posts only keys that went down or up to the Raw Input window. A new handle's report queue is flushed (`HidD_FlushQueue`, in Windows; nothing goes to the keyboard) before the first read. A new reader then passes on no press until it has read a complete report with no key down (one that says so whatever was down before; a full report does not): the last key of a password may still be down as the desktop comes back, and would show as a new press. Releasing the last key sends such a report, as does a key's travel above the actuation point. Once it has read one, the reader tells the input window that it is ready: the next press is one it passes on. A held `Fn` or key lock does not hold the keys back. Each waits on its own: `Fn` for a complete report that says it is up, a press of the lock for one with no lock key held. Raw Input goes on meanwhile; under an elevated window, the first press after an opening can be lost if no such report came before it. A post that fails (a full message queue) is made again every 20 ms until it works, so a release is not lost, nor a press of the key lock, also when its key is up again by then. Such presses are gathered only while the light for locked keys is wanted, and what waits is kept by place: first that a plain key typed there, then whether the lock has turned it an odd number of times since. If it cannot be opened or read: one log line, and Raw Input alone. It gets one new try each time the interfaces are opened again after having been shut (resume, unlock, the desktop back, keys wanted anew), 5 tries in all; a reader whose read had not failed when it was closed starts the count over, and so does plugging the board in again. A failed read counts even when a notice closes the reader before its message is handled: each reader keeps how its read ended. No timer retries a path.
  - `platform::vendor_ask` asks a board for the colours the user gave its `Fn` layer and what the keys of that layer do (`ProviderFactory::fn_interface`), on another collection: one feature report a question, the answer among the input reports. The questions only read, and the vendor's crate has no others. A board is sent one only when its USB id is on the provider's list of ids in application mode (never one of firmware update mode), it is the only board of its model plugged in, and its one collection has the expected usage page, usage and report lengths; anything else is left alone. One thread asks for the whole process, so one question is on the wire at a time, all on one opened path, overlapped, the emptying of its report queue included (`IOCTL_HID_FLUSH_QUEUE`), with a deadline for each answer (500 ms) and for the exchange (2 s); after a question without an answer it waits for 300 ms without a report. A transfer that does not even end when it is cancelled is kept, its port does nothing more and its path is not opened again until it has ended. An answer counts only with the command asked and the shape of its command, all is dropped when the profile has changed by the end (a read of the key maps and the profile's details is then made once more, within the same exchange), and two answers to different parameters that are the same are asked again. A bound key without a colour of its own gets that of what it does. The colours and the bindings are read each on its own, so what fails of one leaves the other; the map built in is used only when the board gave neither. The lights under a space bar share one switch: each shows the colour told for itself, else what that switch does, and in a user's map `Space` stands for each light it does not name. The engine waits 10 s for an answer (`fn_queries::EXPIRY`), then calls the question off and takes the board as one that did not tell. It happens when `Fn` goes down with `fn_layer` on, at most every 2 s for a board; the answer wakes the engine, which shows the layer it was told before until then, and calls a question off when the setting is turned off, the board is unplugged, its layout changes, it shows a layout check or a calibration, the session is locked, the display off or the engine ends. Only the board whose `Fn` went down is asked, and what it told is forgotten when it is unplugged or its layout changes. `fn-layer.json` beside `settings.json` replaces all of it, 64 KiB at most. It is read each time the light is turned on, so turn it off and on to load a change. A file that is there but cannot be read or parsed, or is too big, is one warning in the log: the map built in is used and no board is asked.
    Limit: an answer names its command but not its parameter, profile or asker, so without the vendor's help an answer to another program's question (Wootility, or the vendor DLL in our own process, whose calls on this page are not held back because that would make the engine wait) that fits ours can be taken for it, and the DLL, which takes the next report for its own answer, can take one of ours.
  - It is open, and its reports are used, only while the user is at their own unlocked desktop at this PC's own screen and keyboard: Raw Input is registered, the session is not locked, the display is on, this process's session is the active console session (`WTSGetActiveConsoleSessionId`, so not after a fast user switch or in a remote session) and the input desktop is `Default` (not a UAC prompt or Ctrl+Alt+Del, which lock nothing). What Windows cannot tell counts against it, the display state included until Windows has said it. All of it is asked again when a report is handled; if the answer is no, the report is dropped, the interfaces close and their keys go up.
  - Asked when read, too: a report may be handled after the user is back from where it was made. The reader thread asks about the session, the console and the input desktop as soon as it has read a report that changes the keys down (not for the many that only change a key's travel). If the answer is no, it drops the report and ends; the input window releases every key and opens a fresh reader where allowed. What is left: a reader that Windows does not run from the moment such a report is made until the user is back would take it for a current one, unless the desktop switch notice closes it first. And Raw Input: a key still held from the secure desktop past the keyboard's repeat delay shows as one press, because the keys are forgotten at the switch and a repeat looks like any make. Windows gives no cheap, reliable way to tell the two apart, so it is left (1.1.0 does the same).
  - The window hears of locks and session switches itself. Each closes the interfaces and opens new ones where allowed, so a report posted before a lock, a switch or a desktop switch is never used after it. The window registers for the display state itself; desktop switches come from a `SetWinEventHook(EVENT_SYSTEM_DESKTOPSWITCH)` on the window's thread. Without the session notices, the hook or the display notices it stays closed. If no notice says that the user is back, the next Raw Input key asks again. Neither may come under an elevated window, so when a refused report, or a session or desktop notice that came too early, leaves the interfaces shut while keys are wanted, the display is on and no notice says locked, the window asks up to 5 more times, after 0.25, 0.5, 1, 2 and 4 s (`WM_TIMER`). It stops when they open, or at a lock, disconnect, display-off or registration notice. No timer runs otherwise. It follows HID arrivals and removals of these boards only.
  - `platform::key_merge` makes one stream of both: a press with its place (below) is one of its own, else a key is down while any source holds it, and Raw Input presses and releases are kept per keyboard. A Raw Input press from a board is dropped while the same physical board holds the key, or when it reported a press whose Raw Input copy has not come, so a quick tap counts once and a key the interface stops naming still works. The same board means the same USB device node above both HID interfaces (`platform::physical_device`; `GetRawInputDeviceInfoW` names the sender; asked once per Raw Input handle, again after any HID arrival or removal), so two boards of one model stay apart. One make of Raw Input is one press of a board at most, so a second key that types the same is a press of its own. What was dropped stays dropped until Raw Input's release, the keyboard's removal, a lock or the held check ends it, also when the interface is closed meanwhile: the repeats of a key still held are no new press. When Windows says that a keyboard's handle is gone (`WM_INPUT_DEVICE_CHANGE`), what it held goes up and what is known of the handle is forgotten, so another keyboard that gets it starts afresh. If that node cannot be found, nothing is dropped. The price: after typing under an elevated window, or a lost release, one press of a key the interface no longer names can be lost. Where no press waits for its report (below), one can count twice if Raw Input delivers both its press and release before the board's report arrives. `check_held` never releases a key the board reports down.
- Profile keys (`P1` to `P4`, the cycle key and `Mode`): each held one is kept by place, as the lock keys are, and a profile is taken as its key comes up. The reader tells of that only while it is wanted (`profile_of` or `every_profile`), and again after a post that failed. A shown board without the interface is found out by the 10 s question (below); the light for profiles does not work on one.
- Press places: a key can be set to type anything, so a board's press carries where it was made (`core::Place`: the reader, the board's USB ids and the matrix cell). Such a press is one of its own, apart from any other that types the same, and is paired with its release by that place, over a change of profile too. A board whose USB device node Windows cannot tell places nothing. While every key is wanted, Raw Input can deliver its copy before the board's report, and the press would light the key it types: a Raw Input press from a board whose reader is ready is held back until the report claims it, or for two ticks of 15 ms. Taps made meanwhile wait one behind the other, and the report claims one at a time. A board that has named no key is waited for four times in vain at most, until it names one. The price: a key the interface does not report (another profile's, an advanced key) is heard 15 to 30 ms late.
- Which key lights (`engine/render.rs`, `Struck`): the place is looked up once, at the press, in the board's own layout (`Layout::switches`). On the board that was pressed, the key that lies there; on every other board, the key the press types, as with a keyboard that tells no place. So an effect never starts on one board at a place pressed on another. A board without the interface, another keyboard and two boards of one model, which cannot be told apart, go by the typed key. A board's effects and preview get a key as down with its first press and as up with its last.
- `KeyEvent { key: KeyId, state: Down | Up, t: Duration }` (engine clock). Raw Input scan codes map to `KeyId` (`key_from_scan`), the board's HID usages with `key_from_usage`; key repeat is filtered by `KeyTracker`, so effects see press, hold (down without up yet) and release. Reactive effects can light on press, stay lit while held, and fade from release.
- Live preview in the GUI: while the Lighting screen is visible and the window is not minimized, the GUI subscribes to `Topic::Preview` and the daemon pushes `Preview { frame, keys_down }` after every render and on every key down or up, and once on every subscribe (ended when the screen hides, the window minimizes or the GUI exits). Such a picture has the Caps Lock light, `GetFrame`'s frame (as authored, what the GUI paints from) has not, so a watching window subscribes again right after each `GetFrame` and the lit picture comes last. The canvas shows the real reactive effect, and each key cap animates its physical state: on Down it sinks (y offset ~2 px, darker top face, smaller bottom edge, ~60 ms ease-out), stays down while held, and on Up rises back (~140 ms ease-out). Translation and color only, so the Slint software renderer can draw it.
- Privacy: events become `KeyId` and are dropped after the frame. Never logged, stored or sent. The effect picker labels reactive effects "listens to key presses system-wide, nothing is stored". The note under the Keys settings says that Lampkey reads key presses in every app for them, hears a profile key being let go and asks the keyboard, and that nothing is saved or sent.
- Caps Lock light (`Settings::caps_light`, off by default): the Caps Lock key has a colour of its own over every look while Caps Lock is on (`engine/signs.rs`). It needs Raw Input while a connected board can show it (see the registration rule). The engine asks for the state (`Host::caps_lock`, `GetKeyState`) before it writes after a command or a timed wake-up, and on every key press. Windows changes the state a moment after the key is heard, so it also asks 30, 120 and 500 ms after Caps Lock, an unlock or a display coming back, and at least 120 ms after the latest press of another key (Caps Lock can be set to end with Shift); typing adds at most one check to those due. A press thus mends a light that missed Caps Lock under an elevated window. The light stays at the Caps Lock position, also on a board whose Caps Lock is set elsewhere: following it would need asking the board while no window is open. No documented call gives the session's state to a thread that reads no key messages, short of a hook or polling: `GetKeyState` is documented for the thread's own state, and that Windows brings it up to date here is observed, not promised. While paused, nothing is asked, armed or written for the light; it is brought up to date when the pause ends.
- `Fn` layer (`Settings::fn_layer`, off by default): while `Fn` is held on a board, the keys of its layer are lit there and the others are dimmed (`engine/signs.rs`). `FF53` reports a held `Fn`; what lies on the layer is asked on `FF55` (`platform::vendor_ask`, above). `Fn` is no key to Windows and belongs to its board: the input window keeps it for each board's reader, so it ends with the reader (a lock, the display off, an unplug, a failed or refused read), and tells the engine all boards that hold it, by USB ids (`BoardEvent::Fn`). Two boards of one model cannot be told apart, so neither shows the picture; nor does a board in a layout check or a calibration. A held `Fn` counts as someone at the keyboard for the sleep mode. The engine drops it on a lock, display off and after a system sleep, and asks the window to tell it anew (`Host::tell_fn_anew`): that answer comes after all the window said before, so a newer press is not lost with the old ones. Should a release be lost all the same, `Fn` stops counting after the 10 minutes the sleep mode gives a key only the board reports. A board that comes back from a layout check or a calibration has its frame made anew, and is asked for its layer if `Fn` is held and nothing is known of it. From the top, a key shows the Caps Lock light, else the colour of a locked key, else the `Fn` picture, else the look.
- Key labels and the profile (`engine/legends.rs`): a board that can be asked (`ProviderFactory::fn_interface`) also tells what its keys are set to in the profile it is on, without `Fn` and with it (`read_keys`, on the same collection and under the same limits as the `Fn` layer). Lampkey's window sends `ShowLabels { device }` while its stage shows that keyboard live, and again when it becomes the active window, and gets `Event::Labels`: the keys that are set to something else than their caps say, those of the `Fn` layer while `Fn` is held, and the active profile (`BoardProfile`: its name, rapid trigger, SOCD, gamepad mapping, Tachyon mode, brightness). Where the other key has the same words as the cap (the other `Shift`, the numpad's `1`), the label tells them apart (`R Shift`, `Num 1`). A screen reader hears "Caps Lock, set to Mute" on the key. A board is then asked for its keys once, then every 10 s only for the number of its active profile (`read_profile`), and for its keys again when that is another one. A part of a read that failed, as opposed to one the board does not have, is tried once more with the next question, and then not again until the profile, the window or the board changes. `BoardEvent::Profile` has the number asked at once; one that comes while a question is under way has it asked once more after that, and what a read of the keys under way then brings is told only once the board has said that it is still on that profile. One question is under way at a time: when the window becomes active while the keys are being read, they are read once more after that. A question that cannot be sent counts as one without an answer. For the window nothing is asked while it is minimised or closed: the question under way is called off as it goes (the light for profiles asks on its own, below). Nothing at all is asked while the session is locked, the display off or the board in a layout check or calibration, and nothing for two boards of one model. What was read is dropped when the board is unplugged, its layout changes, the PC slept or the session was locked, and after two questions in a row without an answer. The name, the settings and the facts after them are read only while a window shows the board: followed for the light for profiles alone, it is asked for the maps and the active profile and no more (`read_maps`). The keys and the profile are read in one exchange but each on its own: what fails of the profile is left out, and a map that is not read neither takes the profile with it nor outlives a second failure. The name and the settings come first and count only while the board is on that profile before and after them; the facts that take more questions follow in what time is left of the exchange, each lost alone, and the profile's light is asked after all of them, so that a board slow to tell it loses nothing else. What these commands tell is what the profile has saved: a change tried in Wootility and not saved there is not seen and no live read is known ([notes](https://github.com/OpenKeyboard-Pr0ject/openkeyboard/blob/main/docs/wooting.md#writing)), so the window says every fact as saved, never as the board's live state. Only commands that read are sent: the active profile (11), the maps (48, 89, 90, 91), the profile's settings (39), gamepad keys (40), advanced keys (52), name (55), the keys with rapid trigger of their own (61) and the profile's light (50, field 1.1: brightness of 255; [notes](https://github.com/eng1n88r/wooting/blob/main/docs/protocol.md)). A Wooting scales whatever a program sends by that brightness, which no program can bring back, and Wootility lowers and locks it with Tachyon mode until the user unlocks it ([Wooting's changelog](https://wooting.io/wootility/changelogs/5.1.0) names that lock). So while it is under 255, a bulb before the keyboard's name says the percent left (never 0 for some light nor 100 for less than all), that it is as saved, and where to raise it, under the pointer, while the keyboard is on the bulb and after a press. That note is no popup: it takes no focus and blocks nothing, and a press elsewhere is heard from the window's own events, since Slint tells no one of a press that nothing takes; with Tachyon on, that it may have to be unlocked first. A light that is not told, or is past 255, is not known, and shows no bulb. The drawn keyboard stays at full light: it shows what Lampkey sends. A fact is shown only when what was read says that it is on; SOCD needs a pair of two different keys with both places told, a gamepad mapping a button with a key, rapid trigger on some keys a group with a key in it, and advanced keys are paged no further than a layer has places (and within the exchange's 2 s). Distances are not read: in millimetres they depend on the switch. The name goes through `core::text`; a profile without one that may be shown is called `P1` to `P4` when it is one of the four with a key, else nothing. A name is fixed by the kind of binding; the text of a text key is not decoded. The window draws the labels over the live picture only: they are never part of the layout, so the layout check, the calibration and the switches show the caps as they are, and nothing saved is ever under another key. It names the profile in the bar and says for 5 s what another one has on; the first one a keyboard tells since it was shown is no news.
- Profile key (`Settings::profile_light`, off by default): when a key of the keyboard takes it to another profile, the key that switches to that profile blinks black and white, 125 ms each for 900 ms, as a 60HE V2 has it by itself (`engine/signs.rs`; 4 flashes a second, over the preset limit, on one key). Which key that is comes from the map of the new profile: the one bound to `P1` to `P4` (`KeyUse::Profile`), one that needs no `Fn` first. So the cycle key and `Mode` blink the key of the profile they lead to, and a profile without such a key (a fifth one, one linked to a program), or a layout without it, blinks nothing. It goes through the same questions as the labels (`engine/legends.rs`): every board that tells of its keys and can be asked is followed, asked for the maps of its keys once as it comes and then only when a profile key is let go. A window that comes to show the board takes over what follows it, and has all it shows read anew. One that goes takes its read and its poll with it: the board is asked for its maps again at once only if a blink is followed, or if it has yet to say what it is on. For each release the engine follows one change (`Change`): none, sought (where the key leads), or found (the profile it led to, waiting for that map). A newer release drops a blink that waits and seeks anew. Only an answer to a question sent after the release can say where the key leads: one sent before it is taken as what the board was on (unless nothing was heard of the board yet), so one that already tells the new profile blinks nothing. A board may still tell the profile it is leaving, so while it tells the same one it is asked 4 more times, 150 ms apart. A blink waits for the map of the profile the key led to and starts from no other. A map that does not come is waited for through one more try, 150 ms later. It is given up when that try fails too, when the board has no map or is on another profile by then, and unplugging ends one that runs. One that would start more than 2 s after its key was let go is dropped, whatever made it late. A board can blink while it is there, alone of its model, in no layout check or calibration, the session unlocked and the display on, and none while the light is switched off (below): only while one can is the input window asked for profile keys, and the key of any other board wakes nothing. With no window, a board that can be asked again is asked which profile it is on, as a key let go meanwhile was not heard. The first answer after the board came, the PC woke, the session was locked or the display was off is never a change. A board that sleeps is woken by the release. There is no poll: a profile switched in Wootility is not heard and does not blink, and until the next question Lampkey takes the board to be where it last said, so a key that then leads back there does not blink either. A poll would blink late and keep asking a board that nobody is using.
- Locked keys (`Settings::lock_light`, off by default): a key that the keyboard's own key lock turned off has a colour of its own, black at first (`engine/signs.rs`). A Wooting reports a held key lock with its matrix position on `FF53` (`Usages::locks`), and each press turns the key at that place. The input window keeps what is off for each board's interface (`platform::key_locks`), as only it sees both the lock and the typing: a key that goes down as a plain key on that same interface was not locked. Raw Input never says so, as it may be another keyboard. The window alone keeps the locks. Whenever they change (a press, a board that comes or goes, the light turned on) it tells the engine all of them (`BoardEvent::Locks`: for each board that is there its USB vendor and product id and the places that are off), and the engine only replaces what it had. Each switch-on is a new round (`KeyNeeds::lock_round`), carried by the readers' presses and by what the window tells: whatever is of an earlier round is dropped, by the window and by the engine. A place is a switch, not a key name: every light under a space bar belongs to the switch at `(5, 6)` (`Layout::switches`), and a change of layout moves no lock. Limits:
  - No keyboard can be asked which keys are locked. A press of the lock while nothing was read (before Lampkey started or the setting was on, display off, session locked, another desktop) is missed, so a key can show the wrong way round. What is known is kept over such gaps and over a failed write. Typing on a key shown as locked puts it right; to start over, unlock every key, then turn the setting off and on.
  - Everything is forgotten when the setting goes off, and a board's locks when it is unplugged, which the window hears from Windows (or, where it gets no such notices, finds when the board's reader fails). It is also forgotten while no board that can tell of them has a working vendor SDK.
  - Boards are matched by USB vendor and product id, as the SDK gives no serial. Two boards of one model cannot be told apart, so neither shows a lock while both are connected; the one left then shows its own again. A model the pinned SDK does not know has no id to match, so it shows none either.
- Sleep mode (`Settings::sleep`, off by default; an idle time in `settings.json` that is no choice is read as its default, with a warning): the keyboards go dim, then dark, some minutes after the last key, and the next key brings the light back (`engine/sleep.rs`). It scales what is sent to the board, so the look and the preview stay as they are. While resting (`pause_when_locked` with the session locked or the display off) nothing fades: the new level goes out as one still write. A fade goes out with the scene's own frames: at most one write per board and frame interval (the reactive rate, never over the board's maximum), also when a changed look makes the scene anew, as the time of the last write is the device's. A step nobody had room for is left out, and the board stays owed a frame until one goes out, so the latest look arrives, the first one after the last step included; once dark, nothing is rendered unless a window shows the preview. A key that is down keeps the light on, for 10 minutes at most with no word of it: each held check in which Windows says a key is held renews that, so only a key the board alone reports (under an elevated window, or stuck) runs out. A daemon that quits with `on_exit` Keep writes the look at full light first, as nothing would wake a board it left dim or dark. A board that does not take it gets three more tries, the provider asked again as after a USB event, within 170 ms of waiting (this also runs at log off), and then a warning in the log. Unlocking the session, the display coming back on (not one that only dimmed) and the mouse can wake it too. With no keyboard connected it times and asks nothing; the first one back finds the light full, and the time starts anew. That holds for a board that only a write found gone too: before a provider is asked again, the engine takes a round with it gone. For the mouse the engine asks Windows how long ago the last input was (`Host::idle`), when the light is due to go down and every 200 ms while it is down; without that option it is never asked.
- The light switch ("Light on" in the tray, "Turn the light on" in the window; `Engine::light`): off, every board is sent dark (`factor()` is 0), effects stand still and no key is read for them. The state is the daemon's and is never saved.
  - Brightness: both settings keep their value; the light comes back as bright as it was, or as they were set meanwhile.
  - Sleep mode: nothing is timed while the light is off and no key wakes it. Switched on, the light is full and the time starts anew.
  - Lock, unlock, display off and on, a system sleep, a replugged board, a key, another look: it stays off.
  - The Caps Lock light, locked keys and the `Fn` layer are off too. The keyboard's key locks are still followed, as each is told only once.
  - The light for profiles is off too: no board is followed or asked for it, a blink under way or waiting ends, and a profile key wakes nothing. Switched on, each board is asked anew what it is on, so only a later change blinks. A window that shows a board goes on reading its profile.
  - Quit and sign-out: `on_exit` Restore gives the board back to its own lighting; Keep writes the look lit, as nothing could switch it on again.
  - Restart: the light is on. A keyboard that is dark for a reason nobody remembers would look broken.
  - A layout check and a calibration light their keys all the same.
- Limit: while a window with administrator rights has the focus, keyboards other than Wooting boards with `FF53` go dark to reactive effects and the preview. So that a release lost there does not leave a key down, Windows is asked once a second while a key is down, at the request of one of two, never both. The engine calls `Host::check_held_keys` while it has a key as down by name. The input window then asks Windows (`GetAsyncKeyState`) about only the keys it saw go down, reports `Up` for those no longer held and, for the sleep mode, says whether one is held or none is down. While the window has named no key as down, it makes the same check on a timer of its own, in every mode: for a key pressed for the Caps Lock light or the sleep mode, or held over a change of what is wanted, so that its next press is not taken for a repeat; and for a Raw Input press dropped as a board's copy, until its release comes or neither the board nor Windows holds the key. The engine asks about no key it was not told by name, so a change of what is wanted cannot leave a key that neither asks about; and when the window takes what is wanted and no key is down, it says so, for the sleep mode. No timer runs while no key is down, no other key is read, and nothing is logged.
- Extension point: `InputSource` trait in `platform`. Later sources (analog pressure, audio, screen colors) feed the same `FrameCtx`.

## 6. Providers

### Trait (crate `core`)

```rust
pub struct UsbMatch { pub vid: u16, pub pid: u16, pub pid_mask: u16 }

pub enum Lighting { PerKey, Zones(u8), Single }

pub struct Capabilities { pub lighting: Lighting, pub max_fps: u16 }

pub struct DeviceInfo {
    pub id: DeviceId, pub name: String, pub usb: (u16, u16),
    pub layout: String, pub caps: Capabilities,
}

pub trait ProviderFactory: Sync {
    fn id(&self) -> &'static str;                      // "wooting-rgb"
    fn name(&self) -> &'static str;                    // "Wooting": its model names begin with it
    // `(rows, columns)` of a model's light matrix, for the contract test and `cargo xtask layouts`. Default `None`.
    fn matrix_size(&self, model: &str) -> Option<(u8, u8)>;
    fn known_oddities(&self) -> &'static [KnownOddity]; // what that check finds and is right as it is. Default none
    fn usb_matches(&self) -> &'static [UsbMatch];      // a plugged-in board of these starts it
    // `None`: nothing installed. A brand with a vendor library answers that with `NotInstalled`; one without reaches
    // its boards through `hid`.
    fn load(&self, lib: Option<&LibraryRef>, hid: &'static dyn HidBus) -> Result<Box<dyn Provider>, ProviderError>;
}

pub trait Provider: Send {
    fn devices(&mut self) -> Result<Vec<DeviceInfo>, ProviderError>;
    fn refused(&self) -> Vec<RefusedBoard>;             // there, never written, with why. Default none
    fn matrix(&self, dev: &DeviceId) -> Option<(u8, u8)>; // the plain grid when no file has its layout. Default none
    fn write_frame(&mut self, dev: DeviceId, layout: &Layout, frame: &[Rgb])
        -> Result<(), ProviderError>;                   // Err(Disconnected) on unplug
    fn forget_sent(&mut self);                          // the PC woke from sleep. Default: nothing
    fn rescan(&mut self) -> Result<(), ProviderError>;  // after hotplug
    fn restore(&mut self, dev: &DeviceId) -> Result<(), ProviderError>; // one board back to vendor lighting
    fn release(&mut self);                              // every board back to vendor lighting, quit only
}
```

#### Brands and layout files

`crates/brands` is the one list of keyboard brands: a line per brand in `brands! { "wooting" => provider_wooting, }` (the folder of its layout files and its crate) and the crate's dependency line. `core` defines `Brand { id, factory, layouts }`. The app passes `brands::BRANDS` to the daemon; the daemon, the window, `xtask` and the site ask it, so none of them names a brand crate. The catalog maps USB ids to a factory id.

A board that nobody has tried on real hardware is in no release. The cargo feature `untested-boards` of its provider crate, which `brands/untested-boards` turns on, adds its model and USB ids; its layout files are in `layouts-untested/<brand>/` and are packed with that feature only. A brand with no tried board stands below `untested:` in `brands!`, which leaves it out of `BRANDS` without the feature. CI builds and tests with the feature and without; `scripts/untested-boards.ps1` fails a release program that has a layout id of `layouts-untested`.

The build script of `crates/brands` finds `crates/provider-*/layouts/<brand>/*.json` and deflates the files of each brand as one, so adding a layout is adding a file. The files of a brand are unpacked and parsed when one of its layouts is first asked for. A file that cannot be parsed, is not valid or has another id than its path is left out; the contract test finds it.

`crates/brands/tests/contract.rs` holds every brand of the list to the same rules and names none: each `crates/provider-*` folder is registered; ids are valid and unique; no USB id starts two brands; each layout file sits in its brand's folder, parses, has its path as id, begins its model with the brand's name and fits the matrix `matrix_size` gives; a brand in the catalog has the same USB ids there; one that is not loads without a library and, over the HID bus, opens exactly the ids of its `usb_matches`; a brand this build leaves out has no USB id and no packed layout. What a HID brand does with a keyboard is for its own tests (`hid_rules`, below).

A board's layout is the one its provider detected, and `Brand` answers the rest: `layout(id)` is a file of the brand or the grid a `generic-RxC` id names, and `layout_choices(detected)` is every file of the detected layout's model, in the order ANSI, ISO, JIS, ANSI split, ISO split, named `<model> <variant>`. A grid is offered alone.

The names a user reads come from the list too, or from the keyboard concerned, so a new brand changes no text of the window or the site. `ProviderFactory::name` is the brand in a sentence: with no keyboard there the window names every brand ("No Wooting keyboard found", with two "No Wooting or Acme keyboard found"), and under the switches of Settings, Keys those with a key or `Fn` interface. `ProviderFactory::software` is the brand's own program ("Wootility"), named with what a profile of the shown keyboard has saved; without one the window says "on the keyboard". The tray names a waiting board's vendor from the catalog, and a left-alone board by its own name ("Left alone", while no other works and none waits for a library). `cargo xtask site` writes `site/gen/brands.json`, `{ "brands": [{ "id", "name" }] }` in the order of the list (`id` is the folder of the layout ids): "Which keyboards work?" and the groups of the layout list read it. The catalog is not asked for names: a brand without a vendor library has no entry there. Tachyon mode and what it says of it are Wooting's and stay worded so.

A vendor library is optional. The daemon starts a factory when one of its boards is plugged in, with the library it has for it or with none, and only the factory knows whether that will do. A brand with a library answers none with `NotInstalled`: its boards are `SdkMissing` and the install flow below runs. A brand without one (a keyboard written to directly) ignores the argument. It has no catalog entry and no `installed.json` entry, so nothing offers to install, update or remove anything, and keyboard setup says its driver is built in.

### Light over HID (no vendor library)

For keyboards with no vendor DLL. `load` gets the bus (`platform::hid::bus()`, which the app hands the daemon). Akko uses it (untried, so in no release, below); Wooting keeps its SDK.

A brand writes only its ids, its packets and its layouts (`core::HidBrand`): `hid` (the ids, the interface and how the board is sent reports and answers), `greet` (ask what the board is: `Known(Model)`, `InOurMode` or `Refused(why)`), `start` (what has to be set once before frames, such as a mode of light; does nothing unless written), `show` (one frame) and `restore` (the board's own light, as `greet` read it). `core::HidProvider` is the `Provider` over it, and keeps these for every brand:

- A board is only asked until `greet` knows it. A refused one is listed as `DeviceStatus::Refused` with why, is never sent light, and is asked again only after a replug.
- A frame goes to the brand only with one colour for each key of the layout. A board whose layout id no file has gets the plain grid of its `Model::matrix` and shows as `UnknownModel` (the engine does that).
- Ids are `<brand>:<slug>:<n>`. A board keeps its `n` while it is plugged in, and after a replug as far as `BoardId` allows; a new one takes the lowest free. One that `boards` leaves out while its interface is still there (`still_there`: another of its USB id is arriving) is not unplugged.
- A failed turn closes the board: `Disconnected`, and it is opened and greeted anew. One that missed a deadline is not opened before a replug, so nothing is put back on it. A system sleep does not lift that: it is part of `platform`'s third rule, and a miss by the frame that follows a wake comes after the notice of the wake.
- Its own light goes back on restore, quit and drop, only to a board that was started or sent light. What `greet` read is kept for one plug-in (`HidBoard::arrived`), also over a failed turn, so a later greeting does not take our colours for its own. After a crash, a quit that left the light on or an unplug while lit, the next greeting cannot know: `greet` should read what the board has saved, where that is not what it shows. A board that saves what `start` sets has nothing else to read: a `greet` that reads exactly that keeps the board's default for `restore` and says `Greeting::InOurMode`. Then, and only then, what was read before a replug counts, for the same `BoardId` and model: the brand's `own_light_from` takes the own light from it into the new `Board`, so nothing of the old link comes over, and a board that was owed its light when it left is owed it still, also with no frame after. It is kept in memory only: after a crash, a kill, a power cut, a quit that left the light on or a quit while the board was unplugged, the board gets its default, and what the user had is lost. Two boards of one model without serial numbers that swap ports while unplugged may swap their lights.
- `start` runs before the first frame on a link and before the first one after a restore or a system sleep, in a turn of its own, and never before there is a frame to show. So a mode is set once, not with every frame, which would wear a board that saves it; a system sleep costs one more, as the board may have lost what it was sent. A lock, a display that goes off, the sleep mode and the light switched off cost none. `Board` outlives a link, so what holds for one link only (what was last sent) is forgotten there.
- `show` is called when what the keys show has changed, and with the same frame again after a failed write, a USB event of the brand, a system sleep or a look coming to rest. A look that stands still brings no call, so a brand cannot send anything again after a time. While the look is changed in the window, calls can come faster than `max_fps`.
- A brand may wait in `show`, `start` and `restore` (`std::thread::sleep`, for a gap between reports): it is the engine's thread that waits, within the turn's 500 ms, and every other board's frame and every request wait with it.
- A question that a board may leave unanswered is `HidPort::try_ask`: 200 ms, `None`, and the link goes on. Any other unanswered question ends it.

Nothing runs on its own: the provider looks at the boards when the engine lists them (USB events and the bounded retries after them), so a brand that needs a report now and then to keep its light (keep-alive) does not fit yet: it would need a time of its own in the engine.

`led_core::testing` (feature `testing`, for a brand's dev-dependencies only) has a stand-in bus and `hid_rules`: the brand gives a function that takes a report as its board does and one that tells which report sets a mode of light, and the rules above are checked on it, but for those about time. Where the board answers by feature report, the stand-in gives the question and the answer before ahead of the new one, so a brand that takes either fails. `cargo run -p brands --example hw -- <provider id>` tries a brand on a real board: it asks before it lights anything, goes through colours and single keys, and restores.

The bus underneath:

- A brand describes its interface as data (`core::LightHid`: a `VendorHid`, whether reports go as feature or output reports, and whether the board answers with an input report or, after a time the brand gives, with a feature report, which is read again while it still holds an earlier answer). On the `HidBus`, `boards` lists what is there, `open` gives a board that can only be asked (`HidAsking`) until the caller says it is known (`known()`, giving a `HidLight`). Each turn lends it as a `HidPort` or, once known, a `HidLink` (`send` and `ask`). A question is a report too: that a brand's questions only read is for review.
- `platform` keeps four rules, whatever a brand does. Only the listed USB ids, each exactly. Only an interface with the whole shape (usage page, usage, report lengths), and for each id only with as many such interfaces as boards, one to a board. 200 ms a report, 500 ms a turn, 500 ms to cancel (an answer read as a feature report is `IOCTL_HID_GET_FEATURE`, overlapped like the rest, never `HidD_GetFeature`); after a miss the link sends and reads nothing more, and the board is not opened again before it has been plugged in again (told by its USB device leaving, or by a later time of arrival). One writer in this process: an interface open for light is not opened twice, nor asked by `vendor_ask`. Other programs cannot be kept out.
- A turn runs on the caller's thread and blocks it, about 1 s at worst, once. A brand's frame has to fit in 500 ms. There is no thread, handle or timer while no listed board is open.
- `BoardId` tells two boards of one model apart and stays while a board is plugged in. It comes from the interface path, which Windows makes from the serial number, else from the port: after a replug it is expected to stay with a serial number or in the same port, and to change, or swap between two equal boards, otherwise. It is never shown or stored.
- Tested against a stand-in bus. Only a board can show that it has the interface described, takes the reports, keeps the deadlines (also after a system sleep) and that a replug is seen.

### Packaging choice

- **v1: built-in provider crate + vendor library loaded with `libloading`.** Typed, one exe. A new vendor is one PR: provider crate, layouts and, if it has a library, a catalog entry.
- Rejected: Rust dylib plugins (no stable ABI). C-ABI or WASM plugins we download (we would ship and sign third-party code, a larger trust surface).
- Later, if a vendor library proves crash-prone: an out-of-process provider host over the same IPC, so a crash cannot kill the daemon.

### Wooting provider (crate `provider-wooting`)

Verified against `src/wooting-rgb-sdk.h` and `src/wooting-usb.h`, tag v1.8.0:

- Library: `wooting-rgb-sdk64.dll` (62 KB, hidapi linked in, valid Authenticode signature). Zip `wooting-rgb-sdk-v1.8.0-win-x64.zip`, SHA-256 `0cba843f1d4e58762d51b8d9371c28e31962b5484bea3cf07345444c306f08a2`. Linux and macOS builds exist.
- Discovery: `wooting_rgb_kbd_connected`, `wooting_usb_device_count`, `wooting_usb_get_device_meta(i)` (`WOOTING_USB_META`: model, max_rows, max_columns, device_type, layout). Layout id = `device_type` + `WOOTING_DEVICE_LAYOUT` (ANSI, ISO, JIS, ANSI_SPLIT, ISO_SPLIT).
- Write per device and frame: `wooting_usb_select_device(i)`, `wooting_rgb_array_set_full(buf)` (6 × 21 × 3 = 378 bytes, row-major), `wooting_rgb_array_update_keyboard()`.
- USB match: VID `0x31E3` and `0x03EB` (old One and Two). PIDs from `wooting-usb.c`, `pid_mask: 0xFFF0` covers the gamepad-mode alternative PIDs.
- `wooting_rgb_set_disconnected_cb` takes a bare function pointer (no user data) and fires only after a failed write: it sets a static flag. Arrival comes from Windows (`platform::system_events`). The re-enumerate sequence (likely `wooting_rgb_close`, then `wooting_rgb_kbd_connected`) is confirmed in the M1 spike.
- `max_fps`: measured in M1, assume 60 until then.
- On quit and `WM_ENDSESSION`, `release()` calls `wooting_rgb_reset`, so the board returns to its own lighting (setting: restore, default, or keep last colors).
- Wootility and other RGB apps fight over the same LEDs. No detection in v1.

#### Model and layout coverage

v1 supports every Wooting model and physical layout the pinned SDK knows, not only the boards the maintainer owns.

- Source of truth: the PID table in `wooting-usb.c` and the `WOOTING_DEVICE_TYPE` / `WOOTING_DEVICE_LAYOUT` enums at the pinned tag. `provider-wooting` mirrors them in one table: PID → model name, device type, matrix size.
- One layout file per (model, physical layout) pair the model ships in: `layouts/wooting/<model>-<ansi|iso|jis|ansi-split|iso-split>.json`. Each file maps every key to its matrix `(row, col)` and its physical position.
- CI test: every PID in the table has a layout file for each layout variant listed for it, every matrix cell used is inside `max_rows × max_columns`, and no two keys share a cell. A new SDK tag that adds a PID fails this test until its layouts exist.
- Layouts for boards nobody on the team owns are marked `"verified": false` until a user confirms them with the layout check below. The UI shows a small "unverified layout" note on such boards.

#### Detection flow

1. Windows reports that VID `0x31E3` / `0x03EB` arrived → the daemon routes it to `provider-wooting` (SDK install flow first if the DLL is missing).
2. The provider enumerates through the SDK and reads `WOOTING_USB_META` for each board: model, device type, layout, matrix size.
3. Resolve the layout id:
   - Known PID and known layout → exact layout file. Status "Ready".
   - Known PID, layout reported as unknown → the model's most common variant, status "Layout guessed".
   - Unknown PID (newer board than the pinned SDK) → a generic grid built from `max_rows × max_columns`, status "Unknown model". Per-key painting still works on the grid; effects sample grid positions.
4. A guessed or unverified layout prompts once (keyboard setup and tray notification): "Check layout". The layout check lights a few telltale keys (ISO extra key left of Z, ISO Enter, JIS keys, split space bar) one at a time and asks the user to press the key that is lit. Raw Input reads that one keypress. The answers pick the variant. A key counts as present when the layout has a slot for it (`Layout::slots`), so a bar of slots is a `Space`; the check asks about physical keys, lights every slot of one, and keeps asking for `Space` before a half, so a split bar is still told from a whole one (several slots and one key are not told apart by a press, and need not be).
5. The user can override the layout in keyboard setup at any time.
6. The result is stored in `devices.json`, keyed by USB vendor and product id plus the SDK device serial when present (else plus the enumeration index), so the check runs once per board. A Wooting's vendor id is not written, and a key without one is a Wooting (`UNWRITTEN_VID` in `devices_file.rs`), so files from before the vendor id stay as they were. A save that fails keeps the choice for this run; the next request that touches the file writes it again, even when it changes nothing, and says so if that fails too.

### Provider catalog (registry)

One signed file `catalog.json` plus `catalog.json.minisig`, hosted in this GitHub repo (raw URL, or a GitHub Pages copy of the same file).

```json
{ "schema": 1, "serial": 7,
  "providers": [{
    "id": "wooting-rgb", "name": "Wooting RGB SDK", "vendor": "Wooting",
    "license": "MPL-2.0", "license_url": "…", "source_url": "…/tree/v1.8.0",
    "match": [{ "vid": "0x31E3", "pid": "0x1400", "pid_mask": "0xFFF0" }],
    "requires": null,
    "artifacts": [{
      "os": "windows", "arch": "x86_64", "version": "1.8.0", "kind": "download",
      "url": "https://github.com/WootingKb/wooting-rgb-sdk/releases/download/v1.8.0/wooting-rgb-sdk-v1.8.0-win-x64.zip",
      "sha256": "0cba843f…", "size": 0, "entry": "wooting-rgb-sdk64.dll",
      "entry_sha256": "…", "authenticode_subject": "…", "min_app_version": "0.3.0"
    }] }] }
```

- `kind: "system"` covers vendors whose library comes with their own software (Razer Synapse, iCUE, G HUB). Such an entry lists known install paths and the expected signer instead of a URL. `requires` names a vendor service that must be running, shown in the UI.
- `serial` only increases. A catalog with a lower serial than the cached one is rejected (rollback protection).
- The minisign public key is compiled into the exe. Catalog signing runs in GitHub Actions: the secret key lives in a repository secret scoped to a `catalog-signing` environment that needs the owner's manual approval. The workflow runs on a change to `catalog/catalog.json` on `main` (or manual dispatch), checks every artifact URL and hash by downloading it, bumps `serial`, signs, and commits `catalog.json.minisig`. So a changed catalog is unsigned on `main` for a while: tests do not ask for the signature, `ci` warns, apps refuse what they fetch and keep their list, and `release` fails (`cargo xtask catalog-verify`). The owner keeps an offline backup of the key in a password manager. Key rotation: ship the next public key in an app release before switching.
- A copy of the catalog is embedded at build time (`include_str!`, trusted without a signature), so detection works offline and on first start. A cached or fetched catalog must verify against the compiled-in key and have a `serial` at least that of both the embedded and the cached copy. The `catalog` crate implements this; `catalog/README.md` has the signing workflow and the key ceremony.

### Install flow

For brands with a vendor library.

1. Detect: the daemon matches the USB VID/PID (at start and on hotplug) against the catalog (cached if valid, else embedded).
2. No SDK installed: device state `SdkMissing`, one tray notification per device: "Wooting keyboard found. Install support?" A click opens the install dialog.
3. Consent: the dialog shows vendor, SDK, version, license, download host, size and hash. Nothing downloads before Install.
4. Download, in the GUI process so the daemon code path never builds `Http`: fresh catalog, verify signature, then the artifact. A fresh catalog that cannot be had (server down, signature or schema not accepted, serial too low) is logged and the cached or embedded list stands; the artifact is still checked against its hashes. The catalog request and the download both stop on Cancel and have timeouts (resolve 15 s, connect 15 s, first response byte 30 s, body 120 s, whole request 180 s). A catalog with the serial already known must have the same content, and the cache is one file holding catalog and signature. Non-`https://` URLs are rejected before any request. Size limit = `size` + 10 %.
5. Verify: SHA-256 of archive and extracted entry. On Windows also `WinVerifyTrust` and the expected signer. Any mismatch deletes the files and shows the reason.
6. Store in `%LOCALAPPDATA%\lampkey\providers\<id>\<version>\`, record in `providers\installed.json`.
7. Load: the GUI sends `ReloadProvider{id}`. The daemon re-checks the entry hash on every load (the dir is user-writable), and loads by absolute path with `LOAD_LIBRARY_SEARCH_SYSTEM32`, holding the hashed file open (share-read only) until the load returns. At start it calls `SetDefaultDllDirectories` against DLL hijacking.

Updates: the GUI checks the catalog at most daily while open (setting, default on). The user confirms. The new version installs beside the old one, which is deleted only after the new one loads. The daemon never checks.

Uninstall: keyboard setup → Driver → Remove. The daemon calls `release()` and unloads (`UnloadProvider{id}`), then the files and the `installed.json` entry are deleted. Windows does not stop a folder rename while a DLL in it is loaded, so the order is: move the provider folder to a unique `.trash-<id>-<pid>-<n>` name, delete it, and only then drop the entry. When the delete fails (a file still in use) the folder is moved back, the entry stays and the user sees the error. Commit (delete the replaced version) clears `previous` only after its delete worked. `Installs::sweep` deletes what runs left behind (`.tmp-*`, `.trash-*` of other processes, version folders no entry lists, and an emptied provider folder); it runs when the GUI starts and before each install and uninstall, and leaves whatever it cannot delete for the next run. Scratch folders are unique per job (`.tmp-<id>-<pid>-<n>`). After Cancel the GUI treats the provider as busy ("Still stopping the last download") until the worker has reported, and undoes a late successful install before any new job starts. A same-version reinstall moves the old folder aside and puts it back if `installed.json` cannot be written.

`installed.json` (schema 1, next to the SDK folders): `{ "schema": 1, "providers": [{ "id", "version", "path" (relative: `<id>/<version>/<entry>`), "sha256" (of the entry), "previous"?: { "version", "path", "sha256" } }] }`. The daemon loads the path in this entry and checks the file against this hash (no hash is compiled in). `previous` exists between an update and its `commit` (or `rollback`). A schema newer than the build is left untouched and counts as nothing installed. An SDK found at `<id>/<version>/<entry>` with the catalog's `entry_sha256` and no entry (an install from before `installed.json`) is adopted on first lookup.

`LAMPKEY_SDK_DIR=<dir>` (test aid) moves `providers\` and `catalog\` to `<dir>\providers` and `<dir>\catalog`, so a run can act as a user with no SDK installed. `LAMPKEY_WOOTING_DLL` still loads one DLL by path, hashing it as found.

### OpenRGB

The OpenRGB SDK server (TCP 6742, `openrgb2` crate) covers many keyboards. It fits later as an optional "Connect to OpenRGB" provider with no download. Not in v1: the user must run OpenRGB itself (heavier than this app), it adds a socket and a second owner of the devices, and it does not exercise the install flow. It is a good M4+ candidate.

## 7. Storage, logging, errors

### Locations (Windows; `dirs` gives the XDG and macOS equivalents)

- `%APPDATA%\lampkey\`: `settings.json` (the Settings fields plus the active profile), `profiles\<uuid>.json`.
- `%LOCALAPPDATA%\lampkey\`: `providers\` (SDKs, `installed.json`), `catalog\` (cache + `.minisig`), `logs\` (`daemon.log`, `gui.log`), `updates\` (section 10, "Self-update").
- The app was led-setter up to 1.1.0, whose releases look under that name only. Each of the two places keeps a `led-setter` folder while it is the only one there: nothing is renamed, so the user can go back to such a release. With both there `lampkey` is used and the other left alone, which the daemon's log says at its start.

### Profile file

The screens say *look*. Files, protocol and code still say *profile* for the same thing.

```json
{ "schema": 2, "name": "Gaming", "fps": 30, "brightness": 0.8,
  "layers": [
    { "effect": { "type": "wave", "speed": 1.0, "direction": "right",
                  "colors": ["#ff0000", "#0000ff"] }, "opacity": 1.0 },
    { "effect": { "type": "paint", "keys": { "KeyW": "#00ff00", "KeyA": "#00ff00" } } },
    { "effect": { "type": "ripple", "colors": ["#ffffff"], "speed": 2.0 }, "opacity": 0.8 }
  ] }
```

- The file holds no id: the file name is the id (`ProfileId`: 1 to 64 of `A-Za-z0-9-_`). `settings.json` is `{ schema, active_profile, settings: {...} }`. Profile list order: by name, case-insensitive. Limits: 16 layers, 256 keys per paint layer or mask, 1 to 16 colors per effect (`MIN_COLORS`/`MAX_COLORS`; every effect but paint), file at most 256 KiB (`core::profile`, `core::effect`).
- Writes are atomic: write `<file>.<pid>-<n>.tmp` (unique per write), then rename.
- `schema` gates migrations. An unknown or newer schema is skipped with a log entry and a GUI warning, never overwritten. Profile schema 2 turned the single `color` and the wave `palette` into `colors`; schema-1 files migrate on load (`color` becomes `[color]`, `palette` becomes `colors`) and are written as schema 2 on the next save. Profile schema 3 only adds the keys `Space.n` to paint keys and masks: a file is written as 3 when it names one, else as 2 (`profile_file::schema_for`), so older builds keep reading every file that does not. Profile schema 4 marks a scene layer (see Scenes in section 5) or a mix mode: a file with no `blend` reads as `blend`, and the field is written only when it is something else. So a look saved before the mix modes can look different now: its black or dim painted keys let the layer below show. Mix > Cover on that layer brings the old result back. Profile schema 5 marks a layer with `settings`, or a scene added after 1.0.0 (`profile_file::SCENES_OF_5`): 1.0.0 would drop the settings silently under a 4, and instead skips the file and lists such a preset as "Needs Lampkey X". Profile schema 6 marks a setting added after 1.2.0 (`profile_file::DIALS_OF_6`), which 1.2.0 would refuse as a broken file under a 5. A value back at its default is not written, so the file goes back down. A build reads 1 to 6; `presets check` requires exactly the schema the file would be written with.
- A corrupt file is renamed `<file>.bad`. The other profiles still load.
- A file that cannot be read now (another program holds it) is skipped like a newer one: never written over, never treated as deleted, and a choice that names it is kept. `settings.json` is read again before it is written; only the changed settings go on top of what it holds.
- Files edited by hand take effect at the next start. No file watcher.

### Logging

`log` facade with `simplelog`'s `WriteLogger`. Level `info`, changed by the setting or `LAMPKEY_LOG=debug`. At start a log over 1 MB is renamed `.old` (one generation). A panic hook writes the panic to the log. Key events are never logged.

### Errors and hotplug

- Libraries: `thiserror` enums (`ProviderError::{NotInstalled, LoadFailed, Disconnected, Io}`). Binary: `Box<dyn Error>` at the top level.
- Device states: `SdkMissing`, `Ready`, `Disconnected`, `Error(msg)`, `Refused(why)` (a board without a vendor library that is not known: the window says `why`, then that it is left alone). Shown in the tray's status line and in keyboard setup.
- SDK missing: the device stays `SdkMissing`. The engine runs without output.
- Unplug: a `write_frame` error or a hotplug removal → `Disconnected`, writes stop. Replug: `rescan()`, then the current frame is sent again. Target ≤ 2 s, no restart.
- Load failure (bad hash, missing export): provider `Error`, others keep working, the user can re-install.
- A native crash inside a vendor library kills the daemon. Accepted for v1. The out-of-process host in section 6 is the fix if it happens.

## 8. Platform layer (crate `platform`)

Traits with a `windows` module now. `linux` and `macos` modules return `Unsupported` until ported. Later port notes in brackets.

- `Autostart`: `nuk_desktop::autostart` (HKCU Run key) [.desktop, LaunchAgent].
- `Tray`: `nuk_desktop::tray` (`tray-icon` + Win32 message loop) [Linux `ksni` feature, macOS main thread].
- `InputSource`: Raw Input [evdev with `input` group, macOS `CGEventTap` with Input Monitoring permission].
- `SessionEvents`: WTS and power notifications [logind D-Bus, NSWorkspace].
- `SingleInstance`, `IpcTransport`: `nuk_desktop::single_instance` (named mutex; a second launch then talks over the pipe), user-only named pipe [lock file, Unix socket].
- Raising the GUI's window from the daemon: `nuk_desktop::window`.
- `LibLoader`: `libloading` + safe search flags + `WinVerifyTrust` [codesign check on macOS].
- Paths via `dirs`: already cross-platform.
- USB arrival, removal and the list of what is plugged in: `platform::system_events` (`RegisterDeviceNotification`, the Configuration Manager) [udev, IOKit].

## 9. Workspace

```
Cargo.toml                 workspace, shared release profile
app/                       bin "lampkey": arg dispatch, wires daemon (with the brands) or gui
crates/core/               key model, layouts, profile types, Provider and Brand, IPC messages   deps: serde, serde_json, thiserror, log
crates/effects/            Effect trait, built-in effects, compositor                         deps: core
crates/provider-wooting/   Wooting FFI + Provider impl, layout JSON                           deps: core, libloading
crates/brands/             the list of brands, their layout files packed                        deps: core, provider-*, flate2
crates/catalog/            catalog types, minisign verify, download, unzip, install state    deps: core, minisign-verify, sha2, ureq, zip
crates/platform/           traits + per-OS impls                                              deps: core, windows-sys, widestring, nuk-desktop, dirs, interprocess, log
crates/daemon/             engine thread, provider manager, profile store, IPC server         deps: core, effects, platform, catalog, log
crates/gui/                .slint files, IPC client, install dialog                           deps: core, brands, effects, catalog, platform, window, slint, nuk
crates/window/             the code generated from the .slint files of crates/gui, only that  deps: slint, nuk
installer/                 bin "lampkey-setup": the installer's window and its Inno Setup scripts     deps: nuk, nuk-desktop, slint
xtask/                     sign-catalog, size check, release packaging
scripts/measure-idle.ps1
```

### Dependencies

- `nuk-desktop` 2.5.0 (git tag `v2.5.0` of `native-ui-kit`, made from this app's code): tray icon and menu, start with Windows (per user, no admin), single instance, window raising. Windows only; needs Rust 1.95. It brings `tray-icon` 0.28 (Tauri, all three OSes, `ksni` backend avoids GTK on Linux).
- `ureq` 3 with `rustls` (`aws-lc-rs` for the cryptography) and the root certificates of `webpki-roots`: blocking, no async runtime. It does not read the certificate store of Windows. GUI process only.
- `minisign-verify` (no deps), `sha2`, `zip` with only `deflate`.
- `serde` + `serde_json`: one format for config, catalog and IPC.
- `interprocess`: named pipe and Unix socket behind one API.
- `windows-sys`: Raw Input, WTS, power notifications, mutex, `WinVerifyTrust`.
- `log` + `simplelog` (`tracing` is more than needed). `std::env::args` instead of `clap` for two flags.
- No async runtime anywhere.

## 10. Build and release

- Release profile: `opt-level = "s"`, `lto = "fat"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`. `gui` and `i-slint-core` are at 3, for the drawing of every frame. The generated code of the window is in `crates/window`, so that it stays at `"s"` (2026-12-30: exe 23.2 MB instead of 27.3 MB, the same time per frame).
- `#![windows_subsystem = "windows"]`. The app manifest declares PerMonitorV2 DPI awareness and common controls v6 (needed by `muda` menus). Icon and manifest are embedded with `winresource`.
- Size: no hard target (owner decision 2026-12-20); keep it reasonable. CI fails above 25 MB only to catch egregious growth. Runtime RAM/CPU targets still apply.
- CI (GitHub Actions):
  - `windows-latest`: `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace`, release build of the app, size check, upload artifact.
  - `ubuntu-latest`: `cargo test -p core -p effects -p catalog -p brands -p 'provider-*' -p xtask`, the preset, layout and switch checks, plus `cargo check --workspace` without the installer's window (Windows only), which keeps the code cross-ready. It warns when the catalog is not signed.
  - Both jobs start together.
  - The windows job also builds the installer (`scripts/installer.ps1`), so a broken script fails CI.
- Release (`.github/workflows/release.yml`): tag `v*` (the tag must equal the workspace version) builds on `windows-latest` and creates a draft GitHub Release with `lampkey-<ver>-windows-x64.zip` (portable), `lampkey-<ver>-windows-x64-setup.exe`, `SHA256SUMS` and, once there is a key, `SHA256SUMS.minisig` ("Self-update" below). "Run workflow" is a dry run that keeps the files as a workflow artifact only. It fails for an unsigned catalog before it builds. It runs no tests, CI does: publish the draft only when `ci` is green for the tagged code. Not code signed yet (SignPath later), so SmartScreen warns.
- Installer (`installer/`, the installer of `native-ui-kit` in a copy of its own): a small window in place of a wizard, with a package of Inno Setup 6 in it that does the work silently. Per user, no admin, into `%LOCALAPPDATA%\Programs\Lampkey`. `scripts/installer.ps1` builds it. `app.iss` holds what it knows about Lampkey and `setup.iss` what is installed and what happens to a running Lampkey; the other files stay close to the kit's, with a `Lampkey:` comment where they differ.
  - The window's icon is loaded with `LoadIconWithScaleDown`: a size the `.ico` has no frame of is scaled down from a larger one. It is in the common controls of version 6, which `setup.manifest` asks for and Windows takes from its own `WinSxS`.
  - At the end of an installation and of a removal Windows is told to read icons again (`ChangesAssociations`, which sends `SHCNE_ASSOCCHANGED`): after an update with a new icon it may otherwise go on to show the old one at 64 px and more.
  - A warning of Inno Setup ends the build. An AppId has at most 57 characters (`build.rs` checks it). The shortcut has no AppUserModelID, as ours is a GUID in braces and the app sets none.
  - Its AppId is the one of 1.0.0 and 1.1.0, so it updates them. It takes `/SILENT` or `/VERYSILENT`, `/TASKS=`, `/LOG=`, `/REMOVE`, `/DELETEDATA`; an argument it does not know ends it with 2.
  - Exit codes: 0 done, 1 failed, 2 unknown argument or `/DIR=`, 3 another of these windows is open, 4 removed but some data stayed, 5 started as administrator. A silent run of the installed `uninstall.exe` returns when the removal has ended. To get out of the way of the folder it first takes the lock of these windows, makes a copy of itself under a random name in the temporary folder (beside the folder of the app where that one is on another disk), gives its own file a second, also random, name beside the copy (a hard link; on a disk without them it is renamed there), and renames the copy over its own path. So the path Windows lists holds a working uninstaller that does not run, even if the run is ended at any moment, and nothing has to be put back; only the second name is deleted afterwards, and a run that is ended leaves nothing in the folder of the app. It writes to and deletes only files it made: no fixed name, `create_new` for each copy. Should the path be empty and nothing come back to it, at a second try neither, it removes nothing, ends with 1 and says on stderr and in the log where a whole exe is: it deletes neither the copy nor the renamed file then. The copy that deletes the second name gets a handle to it (`/CLEAN=<handle>`), never a path.
  - The folder cannot be chosen: a first installation goes to `%LOCALAPPDATA%\Programs\Lampkey`. 1.2.0 keeps the folder an earlier installer was told to use, but no longer takes that installer's `/DIR=`: it ends with 2 and says so.
  - Not as administrator: with an elevated token that has a normal one beside it, the window, its setup and its uninstaller do nothing and say "Start it again without 'Run as administrator'" (exit code 5, the sentence on stderr only: with those rights neither writes a file that its command line names, so the window no `/LOG=` file, while Inno Setup opens its own `/LOG=` before any of our code; `unins000.exe` itself can only end with Inno Setup's code). They run files from folders the user can write to. With UAC off, in the built-in Administrator account and in Windows Sandbox they run as usual.
  - Start menu shortcut; one switch, "Start Lampkey when I sign in" (off at the first installation; silent: `/TASKS=autostart`). It writes the same Run value as the app's own toggle (`"<exe>" --tray`). On an update the switch shows what Windows will do: a `Lampkey` entry, on or off, wins over an old `led-setter` one, which counts only while there is none. The window passes `/TASKS=` only for a choice (`/TASKS=` on its command line, or a moved switch) and on a first installation; an update without it, silent or not, leaves the entry alone. Off removes only an entry that starts this installation.
  - Install over a running daemon, also a portable copy: it posts `WM_ENDSESSION` to the daemon's hidden window (the end-of-session path: `release()`, then exit) and waits for the `Local\led-setter` mutex to go. The window of the app exits when the daemon's pipe closes. No force kill: if the daemon stays up, setup stops before it changes anything, and says why. From then until the files are in place (or removed) setup holds that mutex itself, so an app started meanwhile ends: a shortcut gets a short error after 5 s. An exe that can't be deleted fails the update or removal. Only the files setup replaces or removes are checked for being in use. If it closed a daemon, it starts the installed `lampkey.exe --tray` again when it is done. A fresh install starts nothing. After an installation that failed or was cancelled, or a removal that failed before it deleted a file, the daemon that was asked to quit is started again from its own exe, `--tray`, never elevated. In a removal the window starts it (a line `start <exe>` in its file, taken only from a removal that failed and only for the absolute path of an exe that is there), as it waits for every process the uninstaller started to end. The uninstaller starts it itself when no window waits: run as `unins000.exe`, or with a window that was ended meanwhile, which it tells by the process id the window gives it (`/WINDOWPID=`). A window ended in the last moment, after the uninstaller has looked, leaves the daemon stopped. A removal that succeeded starts nothing.
  - A launch of the app that does not hold the lock writes no log and makes no data folder, so one that comes during a removal brings nothing back; its errors go to stderr and the message box. The GUI opens `gui.log` only once its daemon has answered `Hello`, on the one connection it uses.
  - Uninstall (Windows' list of apps opens the window): stops the daemon the same way, removes files, shortcut and the Run value (only when it starts this install's exe). Settings, profiles, SDKs and logs (`%APPDATA%\lampkey`, `%LOCALAPPDATA%\lampkey`) stay unless "Delete my data" is chosen, or `/DELETEDATA`. That deletes of each place the folder the app uses (section 7), both looked up before either goes, as Windows may redirect both to one directory; an unused folder of the old name stays. It follows no link or junction: one inside a data folder is removed and what is behind it stays, and a data folder that is itself a link stays whole and counts as no space freed. Exit code 4: some of it could not be deleted.
  - An update from 1.0.0 or 1.1.0, which had the old name `led-setter`, happens in place: the folder the uninstall entry names stays (`Programs\led-setter`), and there is one entry in Windows' list of apps. Once the new files are in, `led-setter.exe` is deleted, `led-setter.lnk` is removed if it leads to it, and an autostart entry that starts it becomes `Lampkey`, still off if Task Manager had turned it off. The data folders keep the old name and stay in use (section 7); setup never makes a data folder. The uninstall log is written anew (`UninstallLogMode=overwrite`), as the old one would delete `led-setter.lnk` wherever it leads: a later version that drops a file needs an `[InstallDelete]` for it.
  - `installer/test.ps1` installs, updates (also from the released 1.1.0) and removes it for real. It is for a test PC with a signed-in desktop session, and stops at the start without one; CI does not run it.
- The portable zip stays available. Autostart points at wherever the exe lives.
- Third-party notices: `scripts/third-party.ps1` writes `THIRD-PARTY.md` with `cargo-about`, and CI checks it. The installer ships it as `THIRD-PARTY.txt`; the app's Licences page shows it.

### Self-update

The window updates the app from the releases on GitHub (`crates/gui/src/update`, shown by `app/update.rs`). The daemon still makes no network connections.

- Once a day, if "Look for updates" is on, the window reads `releases/latest/download/SHA256SUMS` and `SHA256SUMS.minisig`. The signature must fit `RELEASE_PUBLIC_KEY` (`crates/catalog/src/signature.rs`), a key of its own. The list names the installer, and with it the version. Only a newer version is news: a dot on the gear until Settings was open. A release without a signature (up to 1.2.0) is none.
- "Update" asks first. Then the installer of that version is downloaded into `%LOCALAPPDATA%\lampkey\updates`, checked against the signed hash, the folder with the looks, presets and settings is copied to `updates\settings-before` (no copy, no installation), and the installer runs with `/SILENT /LOG=`. It closes the daemon and with it the window, and starts the new daemon with `--tray`. The file `updates\reopen` tells that one to open the window.
- Nothing puts `settings-before` back: the installer does not touch the data folders, and a version leaves files of a newer format alone.
- `updates\state.json` outlives the version that wrote it: the version that ran last, the one before it, the one the user went back from. Fields may be added, never changed. An installer started by hand counts too, as each start compares the versions.
- "Go back" leads to the version before, never further. The dialog asks what broke, sends the report (below), and then installs that version in the same way, from the installer that was kept or from its release. The version left is not offered again until a newer one is out; "Try again" installs it.
- A report goes to a relay (`reports/`, a Cloudflare Worker) that posts it as an issue, so that nobody needs an account. `updates\report.json` keeps it until it is sent, 7 days at most: the next start tries again. When the relay is gone or refuses it, and while `OWNERS_RELAY` (`update/report.rs`) is `None`, the browser opens the form `bug.yml`, filled in.
- `OLDEST_WAY_BACK` (`crates/gui/src/update/mod.rs`) is the oldest version one may go back to. Raise it to the version about to be released when going back past it would do harm. The button is then "Report a bug", as it is when no version came before.
- A portable copy (no `unins000.exe` beside it) hears of a new version and opens its page.

The key, once: `$env:RELEASE_SIGNING_PASSWORD = '<a long passphrase>'; cargo xtask release-keygen <empty dir>`. Put the printed public key into `OWNERS_RELEASE_KEY`, keep `release.key` and the passphrase as described in `catalog/README.md`, and store both as `RELEASE_SIGNING_KEY` and `RELEASE_SIGNING_PASSWORD` in a GitHub environment `release-signing` with the owner as required reviewer. The `sign` job of `release.yml` does the rest. Until there is a key the app looks for no new version, and releases are made as before.

To try it without a release, compile with `LAMPKEY_RELEASES=<folder>` (laid out like the releases: `latest/download`, `download/v1.3.0`) and `LAMPKEY_RELEASE_KEY=<public key>`.

### Licensing

- Our code: MIT OR Apache-2.0.
- Wooting SDK, MPL-2.0 (file-level copyleft): not redistributed, the user downloads it from Wooting's GitHub release. FFI declarations derived from its headers live only in `crates/provider-wooting/src/ffi.rs` under an MPL-2.0 header; that crate's license is `(MIT OR Apache-2.0) AND MPL-2.0`. Bundling the DLL later is allowed with the MPL-2.0 text and a link to the source of that tag.
- Slint: royalty-free license 2.0, which needs the `AboutSlint` widget in About.
- Hanken Grotesk (the font in the exe, from the kit): SIL OFL 1.1, `crates/gui/ui/fonts/OFL.txt`. The installer and the zip ship that text as `LICENSE-HankenGrotesk-OFL.txt`.

## 11. UI screens

The window is specified in [DESIGN.md](DESIGN.md): the screens in §5, the parts in §4, tokens and motion in §2, keys and focus in §7. Colour tokens for the mockup are in `mockup/COLORS.md`.

Tray menu: a status line, an install item per missing SDK (with "Don't ask again"), Looks (a submenu with one check item per profile), "Light on" (a check item, below), Open, an autostart item, Quit. Left click opens the window.

## 12. Roadmap

Each milestone ends with its checks passing in CI, plus the listed manual checks on Windows 11.

### M0: skeleton
Workspace, CI, single-exe arg dispatch, daemon with tray (Open, Quit), single instance, IPC `Hello`, empty GUI window with About, autostart toggle, logging, paths, `measure-idle.ps1`.
- CI green on both runners. Exe under the CI size guard.
- Tray-only daemon: ≤ 5 MB private bytes, 0 context switches per second from our threads over 60 s.
- A second launch opens the GUI instead of a second daemon. Closing the GUI ends its process.
- Autostart toggle adds and removes the Run key. The app starts tray-only after login.

### M1: Wooting static and per-key
Key model, layout files for every Wooting model and layout variant in the pinned SDK, detection flow with layout check and manual override, `provider-wooting` loading the DLL from a dev path, static color, per-key painting with live apply, hotplug, reset on quit.
- Layout coverage test passes: every SDK PID has its layout files, no matrix cell collisions.
- An owned board is detected with the exact layout and no prompt. A board with a forced "unknown" layout goes through the layout check and ends on the right variant.
- Painted keys appear on the keyboard ≤ 100 ms after the click.
- Unplug and replug restores the frame ≤ 2 s, no restart. Two Wooting boards both light.
- Quit restores Wooting's own lighting.
- Missing or broken DLL shows a clear status, no crash.
- Static idle still meets the M0 numbers.

### M2: effects and profiles
Effect trait, compositor, the v1 effects, Raw Input source, profile CRUD, tray profile switching, settings, GUI preview.
- Wave at 30 FPS: ≤ 0.5 % of one core, engine-thread wakeups ≈ 30 per second. Back to static: 0 wakeups.
- Reactive profile with no keys pressed: 0 wakeups. Raw Input is registered only while the active profile has a reactive layer and a keyboard is connected, the Caps Lock light can show, or a GUI shows the Lighting screen (`Topic::Preview` has a subscriber); the GUI unsubscribes when it leaves Lighting or is minimized.

Measured on a Wooting 60HE+ (release build, 60 s, `scripts/measure-idle.ps1 -Fresh`):

| Case | Private | CPU of one core | Engine thread cs/s | All threads cs/s |
|---|---|---|---|---|
| Static | 2.6 MB | 0.000 % | 0 | 0 |
| Wave 30 FPS | 2.7 MB | 0.23 % | 25.7 | 75 |
| Wave 60 FPS | 2.8 MB | 0.16 % | 50.3 | 148 |
| Fade or Ripple, after a key press | 2.7 MB | 0.000 % | 0 | 0 |

The rest of the all-threads number is the Wooting SDK's own thread, which blocks on its 16 ms USB write. Reactive: a key lights about 16 ms after the press, a held key stays lit, and the board is dark about 1.1 s after the release. Pause was checked by sending `WM_WTSSESSION_CHANGE` lock and unlock to the daemon window (`scripts/send-session-event.ps1`): the frame stops and the engine thread has 0 wakeups, then the wave moves again. `on_exit` was checked by `WM_ENDSESSION` and the log line (`released` for Restore, `left as it is` for Keep); how the board looks afterwards is for a person to check.
- Profiles survive a restart. A corrupt file is quarantined and the rest load.
- Effects have deterministic unit tests (render at fixed times, compare frames).

### M3: provider install flow
Catalog, catalog-signing workflow, embedded catalog, detection prompt, consent dialog, download, verify, install, load, update, uninstall, per-user installer.
- Fresh Windows user plus a Wooting board: tray prompt → Install → lighting works, no manual file steps.
- Tests reject each of these: flipped byte in the archive, flipped byte in the installed DLL at load, bad catalog signature, lower catalog serial, `http://` URL, oversize download.
- Offline: detection still works from the embedded catalog, install shows a network error.
- Uninstall removes files and state. The daemon makes no network connections (checked in Resource Monitor during an idle hour); its code path never builds `Http`.

### M4: second vendor
Provider #2 (vendor to be chosen, decided later, see owner decisions) with its layouts, and a catalog entry if it has a vendor library. How: [ADDING-A-BRAND.md](ADDING-A-BRAND.md).
- Added without changing `core`, `effects` or `daemon`, but for a key name `KeyId` lacks: its crate and its two lines in `crates/brands`.
- Both keyboards connected at once show the same profile, and the wave stays aligned across their different layouts.

## 13. Risks

- **Vendor library crash or hang** kills or blocks the daemon. Mitigation: hashes pinned, and an out-of-process host if it happens.
- **Wooting re-enumeration** after hotplug may need a full close and reconnect, which flickers. Confirmed in the M1 spike.
- **Second-vendor SDKs** (Corsair iCUE, Logitech G HUB, Razer Chroma) mostly need the vendor's own service running and ship as `kind: "system"` libraries. The catalog supports this, but such a provider is only as light as that vendor service.
- **SmartScreen** warns on an unsigned exe and unsigned downloads.
- **Raw Input** misses keys while an elevated window has focus; only Wooting boards with the `FF53` interface are also read directly.
- **Slint software renderer** limits text to western scripts.

## 14. Owner decisions (2026-12-19)

1. M4 vendor: decided later. OpenRGB stays the generic candidate.
2. Code signing: apply to the SignPath Foundation OSS program once the repo has a first release. Until then releases ship unsigned and the README explains the SmartScreen warning.
3. Catalog signing key: GitHub Actions secret behind an approval-gated environment, offline backup held by the owner (see Provider catalog).
4. Wooting DLL: download flow, not bundled.
5. Wooting coverage: every model and layout in the pinned SDK, plus the detection flow and layout check (see Wooting provider).
