# Lampkey

Lampkey sets the colour of each key on your RGB keyboard. It runs in the system tray, opens its window when you ask, and can start with Windows.

## What it does

- Paints keys by hand, or runs effects that move colour across the keyboard.
- Saves looks. Unsaved edits are kept as a draft until you save or discard them.
- Offers presets: ready-made looks you can use as they are or change.
- Corrects the colour for switch housings that tint the light (see [SWITCHES.md](docs/SWITCHES.md)).

## Keyboards

Wooting keyboards, through the Wooting RGB SDK.

The app does not include the Wooting SDK. When it finds a Wooting keyboard without the SDK, it asks you to install it. Nothing is downloaded until you confirm.

## Help us support your keyboard

Today Lampkey works with Wooting keyboards only. If you have another one, there are two ways to help:

- **Test:** [tell us about your keyboard](https://github.com/NoxLoveYa/lampkey/issues/new?template=test-my-keyboard.yml) and whether you can try test builds. The form takes about a minute and needs a GitHub account.
- **Build:** if you write Rust, [the contributing guide](CONTRIBUTING.md) shows how to add a brand.

## Install

Windows only. Get it from the [latest release](https://github.com/NoxLoveYa/lampkey/releases/latest):

- **Installer:** per user, no administrator rights (start it without "Run as administrator"), installed to `%LOCALAPPDATA%\Programs\Lampkey`. Not code signed yet.
- **Portable zip:** `lampkey-<version>-windows-x64.zip`, with the program, the licence files and this README.

Both are built by the release workflow ([release.yml](.github/workflows/release.yml)).

## Privacy

The app goes online for these requests only:

- **Switch list:** when you open the switch picker, the list is fetched at most once per run, and only if the saved copy is more than a day old.
- **Shared presets:** only after you say yes to it, once. Then the list is fetched when you open Presets and the saved copy is more than an hour old, and a preset when you open or use it. You can change the answer in Settings.
- **SDK catalog:** the window checks it on GitHub at most once a day while it is open.
- **SDK download:** from the vendor's download host, only after you press Install.
All of them go to GitHub, except the SDK download when the vendor hosts it elsewhere. **Share** opens a form of GitHub in your browser; the app itself sends nothing.

Reactive effects, the lights for Caps Lock and locked keys, the sleep mode and the live picture in Lampkey's window read key presses while they are on. The keys are processed on this PC. They are not logged, saved or sent anywhere.

The light for the Fn layer reads that Fn is held, and asks the keyboard what its Fn layer holds. Nothing of it is saved or sent anywhere. It needs a Wooting whose firmware reports keys, and only one of its model connected.

The light for profile changes reads that a key which switches the keyboard's profile was let go, not which key it was, and then asks the keyboard about its active profile. It also asks when the keyboard is plugged in or the PC comes back, and it does all this with no window open too. Nothing of it is saved or sent anywhere. It needs a Wooting whose firmware reports keys, and only one of its model connected. A profile switched in Wootility does not blink. While the light is switched off ("Light on" in the tray), no key blinks and nothing is read or asked for it.

While Lampkey's window shows the picture of a Wooting, it reads from the keyboard what its keys are set to in the active profile, to label them. The labels are shown in that window only and are not saved or sent anywhere. The text of a key that types text is never shown.

The active profile's name and settings are read while the window shows the keyboard. They are shown in that window only and are not saved or sent anywhere. A Wooting dims whatever a program sends by the brightness saved in its profile (Wootility turns it down with Tachyon mode). While the light is on, a bulb next to the keyboard's name says when that leaves less than the full light, and how much; raise it in Wootility. The keyboard drawn in the window stays at full light.

## Build from source

You need Windows, and Rust 1.95 or newer.

```
cargo build --release -p lampkey
```

The program is `target\release\lampkey.exe`. The installer also needs Inno Setup 6 (`scripts\installer.ps1`).

The design and the code layout are in [docs/DESIGN.md](docs/DESIGN.md) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Licence

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT) at your option. Third-party licences are listed in [THIRD-PARTY.md](THIRD-PARTY.md), and the app shows them on its Licences page. The embedded font Hanken Grotesk is under the [SIL Open Font License 1.1](crates/gui/ui/fonts/OFL.txt).
