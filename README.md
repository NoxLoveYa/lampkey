# Lampkey

Lampkey is a free Windows app that sets the light of your RGB keyboard, key by key. It works with Wooting keyboards for now, and is written in Rust and Slint. You can try the effects in your browser on [the website](https://noxloveya.github.io/lampkey/).

![The Lampkey window: a Wooting 60HE in rainbow colours, with saved looks and presets below it](https://raw.githubusercontent.com/NoxLoveYa/lampkey/main/docs/images/lighting.png)

## What it does

- Paint keys by hand, or add effects that move by themselves or answer your typing.
- Stack up to 16 layers into a look, and save as many looks as you like.
- Start from one of 217 presets, and [share your own](https://github.com/NoxLoveYa/lampkey/blob/main/presets/README.md) (sharing comes with the next version).
- See your keys as you set them up: on a Wooting with recent firmware, the labels come from the keyboard's active profile (from the next version).
- Correct the colours when the [housing of your switches](https://github.com/NoxLoveYa/lampkey/blob/main/docs/SWITCHES.md) tints the light.
- Close the window: Lampkey stays in the system tray and the light stays on. It can start with Windows.

![The Presets page: a grid of small keyboards, each with its own lighting](https://raw.githubusercontent.com/NoxLoveYa/lampkey/main/docs/images/presets.webp)

## Flashing light

Many effects move or flash, some of them when you type. This can trigger seizures in people with photosensitive epilepsy. Shared presets are checked for flashing, but the check cannot promise that a preset is safe for you. To switch the light off, untick **Light on** in the tray menu.

## Install

Windows only. Get one of these from the [latest release](https://github.com/NoxLoveYa/lampkey/releases/latest):

- **Installer:** for your Windows user only, without administrator rights (do not use "Run as administrator"). It installs to `%LOCALAPPDATA%\Programs\Lampkey`.
- **Portable zip:** `lampkey-<version>-windows-x64.zip`, with the program, the licence files and this README. Unpack it and run `lampkey.exe`.

Neither is code signed yet, so Windows may warn you. Choose **More info**, then **Run anyway**. Both are built on GitHub by [release.yml](https://github.com/NoxLoveYa/lampkey/blob/main/.github/workflows/release.yml).

Lampkey needs the Wooting RGB SDK and does not include it. If it is missing, the app asks to install it, and downloads nothing until you agree.

## Keyboards

Lampkey works with Wooting keyboards only. To get another one in:

- **Without code:** fill in [Test my keyboard](https://github.com/NoxLoveYa/lampkey/issues/new?template=test-my-keyboard.yml). It takes about a minute and needs a GitHub account.
- **With code:** [Add a keyboard brand](https://github.com/NoxLoveYa/lampkey/blob/main/docs/ADDING-A-BRAND.md) has a full example in Rust.

For bugs, ideas and everything else, start with [CONTRIBUTING.md](https://github.com/NoxLoveYa/lampkey/blob/main/CONTRIBUTING.md).

## Privacy

- Key presses are processed on this PC. They are never logged, saved or sent.
- The app goes online to fetch the switch list when you pick a switch, and to check for a new SDK at most once a day while its window is open. It fetches shared presets only after you say yes, and the SDK only after you press Install.
- When you share a preset, a GitHub form opens in your browser. The app itself sends nothing.
- The window also looks for a new version of Lampkey on GitHub, at most once a day; "Look for updates" in Settings turns it off. It installs one only after you confirm.
- "Report a bug" and "Go back" send your words, your versions and the keyboard's model, and only when you press the button. They become a public issue, without your name.

[Privacy in detail](https://github.com/NoxLoveYa/lampkey/blob/main/docs/PRIVACY.md) says when each request is made and what is read from the keyboard.

## Build from source

You need Windows, and Rust 1.95 or newer.

```
cargo build --release -p lampkey
```

The program is `target\release\lampkey.exe`. The installer also needs Inno Setup 6 (`scripts\installer.ps1`). To find your way in the code, read [ARCHITECTURE.md](https://github.com/NoxLoveYa/lampkey/blob/main/docs/ARCHITECTURE.md) and [DESIGN.md](https://github.com/NoxLoveYa/lampkey/blob/main/docs/DESIGN.md).

## Licence

[Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), as you prefer. Third-party licences are in [THIRD-PARTY.md](https://github.com/NoxLoveYa/lampkey/blob/main/THIRD-PARTY.md) and on the app's Licences page. The font Hanken Grotesk is under the [SIL Open Font License 1.1](https://github.com/NoxLoveYa/lampkey/blob/main/crates/gui/ui/fonts/OFL.txt).
