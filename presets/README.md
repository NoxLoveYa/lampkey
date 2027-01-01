# Lampkey presets

Ready-made lighting for [Lampkey](../README.md). The app lists the files in this folder under
**Presets**. Lampkey's own come with the app; the shared ones are listed after the user agreed to go
online. Anyone can share one, with the form or with a pull request.

![The Presets page: a grid of small keyboards, each with its own lighting](../docs/images/presets.webp)

## 1. What a preset is

| Kind | Holds | Folder | Added to the app as |
|---|---|---|---|
| **Profile preset** | A whole layer stack (1 to 16 layers). | `profile/` | A new profile. |
| **Effect preset** | One layer: an effect with its colours, speed and direction. | `effect/` | A layer in the profile you are editing. |

A preset is data only: no code, no links, no file paths. Effects work on every keyboard. Only
**Paint** keys and layer masks name keys, so a preset that uses them also names the keyboard layout
it was made on, and the app helps the user fit it to theirs.

The presets that come with the app (author `Lampkey`) stand on a **base layer**: the lowest layer
covers the whole board and colours the keys that the layers above leave dark. A shared preset need not
have one, but a base usually looks better.

## 2. Make one

1. Build the lighting in Lampkey.
2. For a whole look, open the menu beside its name and pick **Save as a preset**. For one layer, use the
   menu of that layer under **Layers**. Give it a name.
3. Open the preset under **Presets**, **Yours**, pick **Export** in its menu and save the `.json` file.
4. Optional: open the file in a text editor and add a `description` and `tags` (see the limits below).

The file name is the preset's id. Rename it to a *slug*: 1 to 48 characters of `a-z`, `0-9` and
`-` (`tactical-wasd.json`). Change nothing else in the JSON by hand unless you know the limits below.

## 3. Share it

### From the app

Open the menu of your look and pick **Share**. Lampkey shows what will be public, then opens the form below in your browser, filled in.

### With the form

1. Open [Share a preset](https://github.com/NoxLoveYa/lampkey/issues/new?template=share-preset.yml).
   You need a GitHub account; your GitHub name is public.
2. Paste the text of the `.json` file into **Preset**, tick the licence box and submit.
3. A bot checks it and says what to fix. Its answer usually comes within a few minutes; at busy times it can take some
   hours. Edit the issue's text and it is checked again, just as fast.
4. A person looks at it, which can take days. Once approved, the issue is closed and the app shows
   the preset within an hour. The file is named after the preset.

The bot checks up to 3 waiting presets at a time, one an account, the longest waiting first.

The form, and CI for a pull request, also refuse a layer that gives no light or has a mask of no key (the app leaves
those out), a preset at brightness 0, characters that cannot be seen, and a name that only looks like the name of
another preset. They check for flashing on every keyboard, with WCAG 2.3.1's general and red flashes besides the rule
below. Those two count by area: more than 3 a second are allowed only on a few keys at once
([the rules](../docs/PRESETS.md#92-the-bot)).

- **Refused:** a preset that flashes with nobody typing, or from one press or one held key on a board at rest, also one
  that goes on flashing by itself after that press, and one with a layer that flashes on its own, with its mask or
  without it.
- **Warned, not refused:** a preset that flashes only while someone types (keys one after another, fast, one key tapped
  3 times a second, or eight keys held at once). The review says how much, and the person who looks at it decides.
  Slower or dimmer changes would take the warning away, if you want to make them.

### With a pull request

1. Fork the repository.
2. Put the file in `presets/profile/` (a profile preset) or `presets/effect/` (an effect preset).
3. Open a pull request with **one preset** and nothing else. Do not touch `index.json`.
4. CI checks the file and tells you what to fix. A maintainer reads it and merges. CI runs the checker of your pull
   request, so the maintainer merges a preset only from one that changes files in `presets/` alone: then it is the
   checker of `main`.
5. After the merge, a bot refreshes `index.json`. The app shows the preset within an hour.

Check it yourself before you push, from the repository root, with your file committed or not:

```
cargo xtask presets check --base origin/main
```

Without `--base` it does not check for flashing.

## 4. Rules

- **Licence.** Everything in this folder is released under
  [CC0 1.0](LICENSE), public domain: everyone may use and change it. By sending the form or opening
  a pull request you agree that your preset is released under CC0 and that you have the right to do
  so. Do not submit work of others. `author` is shown in the app; leave it out to show none.
- **Author.** `Lampkey`, however it is written, is for the presets that come with the app.
- **No copies.** The same lighting under another name is refused.
- **Flashing.** No key may flash more than 3 times a second (it can trigger seizures).
- **Size.** A file is at most 64 KiB (a typical preset is 0.5 to 3 KiB).
- **Names.** `name` is 1 to 64 characters, unique in this folder (ignoring case).
- **Meta.** `author` up to 64 characters. `description` up to 280 characters of plain text. At most
  8 `tags`, each `a-z`, `0-9` or `-`, 1 to 24 characters (`gaming`, `calm`, `reactive`). `app` is the
  Lampkey version that wrote the file.
- **Layers.** At most 16 layers; 1 to 16 colours per effect; speed 0.1 to 4.0; at most 256 painted
  keys per layer. An effect preset has exactly one layer.
- **Base layer** (required for Lampkey's own presets). The last layer in the file is the lowest. A base lights
  the whole board: Still, Wave, Breathing, Colour cycle or a scene such as Nebula, visible and with no mask. A
  still or slow base at a low brightness lets the layers above stand out.
- **Mixing.** The first layer lies on top. By default what is below shows wherever a layer's keys are
  dark or dim. `"blend": "cover"` on a layer hides it completely. The other values are `add`,
  `brightest`, `tint`, `reveal`, `cut_out` and `contrast`.
- **Layout.** `layout.id` is required when a layer paints keys or has a mask, and absent
  otherwise. It is the id of a brand's layout (`wooting/60he-ansi`) or a generic grid (`generic-6x21`). Every
  painted key must exist on that layout.
- **Format.** `"schema"` is `6` for a file with `While held` of Sparks changed, else `5` with any other setting
  or a scene newer than 1.0.0, else `4` with a scene or a `blend` other than the default, `3` when a
  painted or masked key is a `Space.n`, else `2`, as the app writes it. `"kind"` matches the folder. Files
  use LF line endings (`.gitattributes` does this for you).
- **One preset per pull request**, so a problem with one does not block the others.

## 5. Fix a failing check

With the form, the bot writes the reason in the issue. For a pull request, CI prints one line per problem:
`presets/<folder>/<file>: <what is wrong>`.

| Message | Fix |
|---|---|
| `a preset goes in profile/<slug>.json or effect/<slug>.json` | Move the file straight into one of the two folders. |
| `the slug "…" must be 1 to 48 characters of a-z, 0-9 and '-'` | Rename the file: lower case, no spaces or underscores. |
| `` `kind` is "effect" but the file is in `profile/` `` | Move the file to the folder named by `kind`. |
| `` `kind` is missing `` / `` `schema` must be N `` | Export again from a current Lampkey. |
| `the file is N bytes, over the 65536 byte limit` | Remove layers, or paint fewer keys. |
| `not a valid preset file: …` | The JSON is broken or a value is wrong: a colour is not `#rrggbb`, a key name is unknown, a number is missing. The message gives the line and column. |
| `the lowest layer (…) …: a preset stands on a base layer that lights the whole board` | Lampkey's own presets only: add a base as the last layer, such as Still in dim colours. An effect preset that needs one becomes a profile preset. |
| `the author "Lampkey" is kept for the presets that come with the app` | Put your own name in `meta.author`, or remove it. |
| `It flashes a key more than 3 times a second` | Lower the speed, or use colours closer to each other in brightness. |
| `It flashes, which can trigger seizures` | (Refused.) The message says what flashes, when and about how often. Slow it down, bring its colours closer in brightness (saturated red counts on its own), or take out the layer that flickers. |
| `Layer N on its own, at full brightness and strength, does not pass` | Change that layer the same way: its strength and brightness in your preset do not count for this. |
| `… without its mask, does not pass` | The layer's effect flashes on all keys, where anyone who takes it can have it: change the effect, not the mask. |
| `Flashes while typing.` | (A warning.) Nothing to fix: the preset passed and a person decides. The same changes would take it away. |
| `Layer N gives no light`, `The brightness of the preset is 0` | Switch the layer on, raise its strength or brightness, give its mask a key, or delete it; raise `brightness` of the preset. |
| `Another preset is called that, or what reads like it` | Choose another `name`. |
| `The same lighting is already in Presets` | Change the look itself, not only its name. |
| `an effect preset has exactly one layer, got N` | Make it a profile preset (`profile/`, `"kind": "profile"`), or keep one layer. |
| `this preset paints or masks keys, so it must name the layout it was made on` | Add `"layout": { "id": "wooting/60he-ansi" }` with the layout you made it on. |
| `this preset paints and masks no keys, so it must not name a layout` | Remove `layout`. |
| `keys not in the layout wooting/…: Numpad7, …` | Paint only keys the layout has, or pick the layout you made it on. |
| `` `layout.id` "…" is not a known layout `` | Use an id from the app's layout list, e.g. `wooting/80he-ansi`. |
| `the name "…" is already used by …` | Choose another `name`. |
| `the tag "…" must be 1 to 24 characters of a-z, 0-9 and '-'` | Lower case, no spaces; split `fps shooter` into `fps` and `shooter`. |
| `this preset needs a newer Lampkey` | Update Lampkey and export again. |
| `presets/index.json: …` | You edited `index.json`. Undo it: the bot writes that file. |
