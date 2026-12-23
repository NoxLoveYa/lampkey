# Presets

Ready-made lighting that users browse, apply, save and share. Mockup: `mockup/presets.html`
(`?state=library|offline|effect|gallery|save|map-down|map-up|detail-v2`, `&theme=light`;
`detail-v2` takes `&sel=fits|mapping|effect|reactive`); renders in
`mockup/shots/presets-*.png`. Builds on `ARCHITECTURE.md` (§5 keys and layouts, §6 catalog,
§7 profile files) and [DESIGN.md](DESIGN.md) (screens and tokens).

## 1. Decisions

| Topic | Rule |
|---|---|
| Kinds | **Profile preset**: a whole layer stack. **Effect preset**: one layer. |
| Base layer | Every file of `presets/` stands on a base: its lowest layer has the role Base (`EffectKind::role()`), is visible and has no mask. It gives the keys their colour where the layers above are dark. On it lie none, one or two layers that move, react or are painted. `cargo xtask presets check` enforces the base. What users save is free: `Preset::validate` does not ask for one. |
| Format | A preset is a profile file (schema 5 when a layer has `settings`, else 4 with a scene or a `blend` other than the default, 3 when a painted or masked key is a `Space.n`, else 2) plus `kind`, `meta`, `layout`. One parser for both. |
| Built-ins | The 217 files the project ships (48 effect presets, 169 profile presets) are embedded with `include_str!` in `core` (`crates/core/src/preset_builtin.rs`), ≤ 128 KiB in total (`BUILTIN_LIMIT`). A contributed file does not have to be one of them. |
| Online | Files in the repo's `presets/` folder. The app reads an index from raw GitHub, then only the files the user opens. |
| Sharing | Export a file, then open a pull request. No upload, no login. |
| Trust | Data only: no code, no URLs, no paths. Value validation plus size limits. No signatures. |
| Network | GUI only, through the `catalog` crate transport. The daemon stays socket-free. |
| IPC | No new message. The GUI uses `ImportProfile`, `GetProfile`, `PreviewProfile`, `SaveProfile`, `GetLayout`. |
| Layouts | Effects are layout-independent. Only Paint keys and masks name keys, so only they need mapping. |

### 1.1 Built-in presets

Author `led-setter`. The app lists them in the order of `preset_builtin.rs`: the looks, then the effect presets; in each,
those of the plain effects first, then those of the scenes in the order of `Scene::ALL`, by the scene of the top layer.

The tables list the plain-effect presets (34). The 183 with a scene (26 effect, 157 profile) are not listed here: read
the files. Every scene has at least one that draws no other scene.

One layer, in `presets/effect/`:

| Effect | id: name — colours — speed, direction |
|---|---|
| Wave (8) | `rainbow`: Rainbow — `rainbow_palette()` — 1.0, right · ★`ocean-wave`: Ocean wave — 0.8, right · `synthwave`: Synthwave — #ff2fb3 #7a2cff #00e5ff — 0.8, right · `aurora`: Aurora — #00ffa3 #00b3ff #7a5cff — 0.5, up · `wildfire`: Wildfire — #ff2a00 #ff7a00 #ffd000 — 1.6, up · `glacier`: Glacier — #ffffff #7fdbff #1e6bff — 0.6, left · `forest`: Forest — #0b6623 #3cb043 #b2ff59 — 0.7, right · `candy`: Candy — #ff6fb5 #ffd1f0 #8fd3ff — 1.2, right |
| Static (6) | ★`sunset`: Sunset gradient · `warm-white`: Warm white — #ffd8a8 · `cool-white`: Cool white — #dfe9ff · `dusk`: Dusk — #1a1446 #5b2a86 #c2185b, right · `lagoon`: Lagoon — #00c9a7 #c4fcef, down · `cyber`: Cyber — #00e5ff #ff2fb3, right |
| Breathing (4) | `calm-blue`: Calm blue — #2f6bff — 0.6 · `heartbeat`: Heartbeat — #ff1744 — 1.8 · `pastel-breath`: Pastel breath — #ffb3c7 #b3e5ff #c8f7c5 — 0.8 · `glowing-coal`: Glowing coal — #ff5a00 #ff9e00 — 0.5 |
| Spectrum (4) | `spectrum`: Spectrum — `spectrum_palette()` — 1.0 · `pastel-cycle`: Pastel cycle — #ffb3ba #ffdfba #ffffba #baffc9 #bae1ff — 0.6 · `neon-cycle`: Neon cycle — #ff00ff #00ffff #ffff00 — 1.5 · `deep-sea`: Deep sea — #00505a #00c8a0 #40f070 #008050 — 0.4 |

Whole looks, in `presets/profile/`. The ground is dim (brightness 0.32 to 0.38, `quiet-desk` 0.12; only `ice-ripple` is bright, 0.85, under dark rings) and still or slow, so what lies on it stands out:

| id: name | On top | Base |
|---|---|---|
| `aurora`: Aurora | none | Wave #1de9b6 #2f6bff #9b5cff |
| `wasd-focus`: WASD focus | Painted keys, 8 | Still #0000ff #0063df |
| `movement-keys`: Movement keys | Painted keys, 8 | Still #00c2c2 #004dff |
| `ember-ripple`: Ember ripple | Ripple #ffd23f #ff8a3d #ff3b1f, 0.7 | Wave #5b00e5 #ff0030 |
| `ice-ripple`: Ice ripple | Ripple #006a98 #00b0b8, 0.8 | Wave #c0fff0 #e8fbff #a0f4e8 |
| `toxic-ripple`: Toxic ripple | Ripple #ccff00 #00ff6a #003b1f, 0.7 | Still #5300ff #0085ca |
| `plasma-ripple`: Plasma ripple | Ripple #ff2fb3 #7a2cff #00e5ff, 1.0 | Still #0000ff #0048df |
| `afterglow`: Afterglow | Key fade #ffffff #ff8a3d, 1.0 | Still #1e02ea #ff334f |
| `neon-trail`: Neon trail | Key fade #00e5ff #7a2cff, 0.8 | Still #ff00b0 #7100f5 |
| `embers`: Embers | Key fade #ff70d0 #ff0090, 0.6 | Wave #c80070 #400040 #e00048 |
| `frost`: Frost | Key fade #ffffff #1e6bff, 1.2 | Still #003eff #33bdff |
| `quiet-desk`: Quiet desk | Key fade #ffe0b0 #ff8a2a, 0.5 | Still #ff8a30 |

The two ripples at 0.7 are slower on purpose: faster rings over a lit base flash a key more than 3 times a second.

## 2. File format

A preset file is a `ProfileFile` (`crates/core/src/profile_file.rs`) with three extra fields.
Old builds ignore unknown fields, so they import any preset as a plain profile. A file without
`kind` is a plain profile file; it imports as a profile preset with no metadata.

```json
{
  "schema": 2,
  "kind": "profile",
  "name": "Tactical WASD",
  "meta": { "author": "rr", "description": "Escape in red, 1 to 5 in yellow, movement in white.",
            "tags": ["gaming"], "app": "0.4.0" },
  "layout": { "id": "wooting/60he-ansi", "name": "Wooting 60HE (ANSI)" },
  "brightness": 1.0,
  "layers": [
    { "name": "Per-key paint", "effect": { "type": "paint", "keys": { "Escape": "#ff3b3b", "KeyW": "#ffffff" } } },
    { "name": "Static color", "effect": { "type": "static", "colors": ["#0b1430"] } }
  ]
}
```

| Field | Rule |
|---|---|
| `kind` | `"profile"` or `"effect"`. An effect preset has exactly one layer. |
| `name` | 1–64 characters, `valid_text` (as profile names): not blank, no control characters, no text-direction marks or zero-width characters (U+200B-200F, U+202A-202E, U+2066-2069, U+FEFF). Same for `layout.name`. |
| `meta.author` | Optional; when present, `valid_text` (1–64 characters, not blank). |
| `meta.description` | Optional, ≤ 280 characters, plain text, no markup; line breaks allowed, no other control or text-direction characters. |
| `meta.tags` | ≤ 8 tags, each `[a-z0-9-]{1,24}`. |
| `meta.app` | The led-setter version that wrote the file. An older app shows it in "Needs led-setter X", so a built-in preset with schema 5 says 1.1.0. |
| `layout` | Required when any layer has Paint keys or a mask; absent otherwise. `id` is a layout id (§5 of ARCHITECTURE), `name` is for display when the id is unknown. |
| `fps` | Dropped on import of an effect preset, before validation: any value is accepted there. |
| `layers[].blend` | Optional: how the layer mixes with those below. `blend` (default, left out), `cover`, `add`, `brightest`, `tint`, `reveal`, `cut_out`, `contrast` (`ARCHITECTURE.md`, "Mix modes"). Any other value is a broken file. A file that names one is `"schema": 4` or higher. |
| `layers[].effect.settings` | Optional: the effect's own settings that differ from their default, `{ "rest_low": 3.0 }` (ids and ranges: `crates/core/src/dial/`, `EFFECT-SETTINGS.md` 5). An unknown id or a value out of range is a broken file. A file with any is `"schema": 5`. |

- No key list or layout hash in the file: the app gets the geometry from the layout id.
  Generic grid ids (`generic-6x21`) carry their own size.
- **Validation** (`core::preset::Preset::validate`): `ProfileFile` validation (every
  `Layer::validate` and `Profile::validate` limit, including 16 layers, 256 paint keys, 1–16
  colours, speed 0.1–4.0), then the table above. A preset that fails is rejected whole, with
  the first error in plain words.
- **Size limits:** a local file ≤ `PROFILE_JSON_LIMIT` (256 KiB); an online file ≤ 64 KiB; the
  index ≤ 1 MiB. Limits are checked before parsing.
- **Newer files:** a `schema` above `PROFILE_SCHEMA`, an unknown effect `type` or scene, or a Paint or
  mask key name this build lacks marks the preset "Needs led-setter X" (X from `meta.app`). It
  is listed, greyed, and cannot be used.

## 3. Hosting and the index

Repo layout:

```
presets/
  README.md              how to make and share a preset
  index.json             generated by CI, never edited by hand
  profile/<slug>.json    profile presets
  effect/<slug>.json     effect presets
```

`slug` is `[a-z0-9-]{1,48}` and equals the file name. The preset `id` is `<kind>/<slug>`.
Every file of the repo is a built-in today (§1.1); the gui embeds them and knows their ids, so the
online list hides a built-in id.

`index.json`:

```json
{
  "schema": 1,
  "generated": "2026-12-20T10:12:00Z",
  "commit": "9f3c…40 hex",
  "presets": [
    { "id": "profile/tactical-wasd", "kind": "profile", "name": "Tactical WASD", "author": "rr",
      "description": "…", "tags": ["gaming"], "layers": 2, "layout": "wooting/60he-ansi",
      "keys": ["Digit1", "Escape", "KeyA"], "schema": 2, "app": "0.4.0", "size": 1288,
      "sha256": "…64 hex", "colors": ["#ff3b3b", "#ffd23f", "#0b1430"], "frame": "0b1430ff3b3b…" }
  ]
}
```

- `effect` replaces `layers` for an effect preset (the effect `type`). `keys` lists the
  Paint and mask keys and is absent when there are none: the list can show "N keys to map"
  without downloading the file. `app` is the file's `meta.app` (absent when it has none), for
  "Needs led-setter X" without a download.
- **Size:** the file is compact JSON (one line), ≤ 1 MiB (`INDEX_LIMIT`), at most 2048 entries.
  One entry is ≤ 16 KiB of compact JSON (`MAX_ENTRY_JSON`). `xtask presets check` and `index`
  build the index in memory and fail on any of these, so CI never publishes an index the app refuses.
- **Reading:** a bad header, more than 2048 entries or a repeated id refuse the whole index. An
  entry the app cannot read (a key or kind from a newer build, a broken field) is left out and
  counted in the log; the others show.
- `frame` is one `rrggbb` per key of the source layout (or of `wooting/two-he-iso` when there
  is no layout), in layout key order, rendered by CI with the `effects` crate at t = 1.1 s.
  Reactive effects get one simulated press of the centre key at t = 0.5 s. The thumbnail is
  drawn from it, so the list needs no download.
- **Fetch:** the index from `https://raw.githubusercontent.com/NoxLoveYa/led-setter/main/presets/index.json`;
  a file from `…/led-setter/<commit>/presets/<id>.json`. The commit pin makes files immutable
  and avoids CDN races between index and file.
- **Download check:** limit = min(entry `size`, 64 KiB); then sha256 must match; then
  `validate`. Any failure shows "This preset is damaged. Try again later." and keeps nothing.
- **Cache:** `%LOCALAPPDATA%\led-setter\presets\index.json` and `files\<sha256>.json`. Files
  not in the current index are deleted after a successful refresh.
- **Refresh:** only after the user presses "Show online presets". The cached list shows at once;
  the index is fetched when there is none or it is older than 1 h. Consent lasts for one run of
  the app, so the next run asks again. No background polling, no request at app start.
- **Yours:** the GUI writes user presets to `%APPDATA%\led-setter\presets\<slug>.json`,
  atomically (temp file + rename), as the daemon writes profiles.

### CI

- **PR check** (`cargo xtask presets check`, a step in `ci.yml`): size; schema; `kind` matches
  the folder; slug matches the file name; `validate`; the base layer (§1); meta limits; layout id is known
  (`provider_wooting::load_layout` or a generic id); every key exists in that layout; names
  are unique; built-ins ≤ 128 KiB. Errors name the file and the field.
  `check` also builds the index in memory and fails when it breaks a limit of §3 (the 1 MiB
  size, the entry cap). `ci.yml` fails a pull request that changes `presets/index.json`: only
  the bot writes it. The symlinks of `presets/` are refused.
- **Index** (`index-bot.yml`, shared with `switches/`, on push to `main` when `presets/**`,
  `switches/**`, the effects crate, the layout JSONs, the index code of `core` or `xtask`
  changed, or by hand): two jobs.
  `build` has the read-only token, runs `cargo xtask presets|switches check` and `index`
  (`--locked`) and uploads both `index.json` files. `commit` has `contents: write` and runs no cargo and no repo script: it
  downloads the file, commits it only if it changed and pushes, retrying up to 3 times after a
  rebase on a racing push. Every other job keeps the read-only token.

### `presets/README.md` outline

1. What a preset is (profile vs effect), with one screenshot.
2. Make one: build it in led-setter, Save as preset, Export file.
3. Share it: fork, add the file to `profile/` or `effect/`, open a PR. CI checks it; a
   maintainer merges; the app shows it within an hour.
4. Rules: limits, slug, tags, one preset per PR, licence of contributions.
5. Fix a failing check: the common errors and what they mean.

## 4. Screens

The screens are in [DESIGN.md](DESIGN.md): the Presets page (§5.7), one preset with Choose keys (§5.8) and My looks (§5.9). The rules under them are here.

- **Use** puts the preset on the keyboard at once. It stays there, also after the window closes, until another card is used. It joins My looks when the user saves it or first edits it.
- **Extra keys:** a key the keyboard lacks goes on a suggested key (§5.2) when one fits. **Choose keys** changes those places.

### 4.1 Import and export

- **Import** (Presets, My looks): a preset or profile file goes into Yours. A profile file becomes a look. An effect preset stays a preset and is not a look.
- **Export** writes the preset file as it is (built-in, yours or downloaded), for a PR.
- Sharing fields, as §2: name 1–64 characters, author 1–64 characters (optional), description ≤ 280 characters, tags ≤ 8.

### 4.2 Online failures

- **No connection:** the cached list stays, with its age. "Can't reach GitHub. Online presets are the list from 2 days ago. Downloaded ones still work."
- **Never fetched and offline:** the Online list shows "Online presets need a connection" and Retry.
- **Index damaged or too large:** the cached index stays. "The online list could not be read. Showing the last good one."
- **Not downloaded:** an online preset can't be used until it is downloaded.
## 5. Key mapping

### 5.1 When

- A preset with no `layout` never maps.
- When the preset is shown, the GUI compares `used_keys` (Paint keys and mask keys of all layers) with the
  target layout. Keys present by name need nothing.
- **Choose keys** is offered when `Resolution::unmapped()` is not empty: used keys missing on the
  target that no fill covers (plain → split `Space` needs no place). Use does not wait for it.
- **Target keyboard:** the keyboard on the stage. The preset still applies to every keyboard;
  keys match by name, so keys kept for one board are harmless on another.
- **Geometry:** target from the device's layout; source from `GetLayout { device, layout_id:
  Some(src) }` with a device of the same provider, else from the embedded
  `wooting/two-he-iso` reference (name match only works then, spatial suggestions are less
  precise).

### 5.2 Algorithm (`core::preset::resolve`, pure, unit-tested)

The map is target ← source: one source key can feed several targets, each target has at most
one source. Positions are key centres in key units; no scaling.

1. **Same name:** every used key the target shows maps to itself. Shows = `Layout::covers(key)`: the
   key has a slot, or its `KeyId::fallback()` has one (`Space` on a 60 % bar of slots `Space.n`,
   `Space.n` on a board with one `Space`). No window opens for them, and the target slot that serves
   a used key is taken, so no suggestion lands on it. On a one-LED board `Space` shows the average of
   the painted `Space.n` (`docs/SPACE-LEDS.md`).
2. **Offset:** dx, dy = median of (target centre − source centre) over keys present on both.
   With fewer than 3 common keys, align the layout bounds' top-left instead.
3. **Suggestions:** for each used key missing on the target, project its centre by (dx, dy);
   the free target key whose rect contains it (0.1u tolerance) becomes a suggestion. Free =
   not already painted. Where several sources compete for a target, or a source fits several
   targets, the nearest centre wins; an exact tie goes to the lower `KeyId`. Suggestions are
   applied and labelled "same spot".
4. **Fill new keys** (switch, on): each target key the source layout does not cover (`covers`; `Space.n` from a plain `Space` are not new, but a light the source bar lacks, `Space.3` from a bar of four, is) takes the
   used source key whose rect contains its back-projected centre. Examples: IntlBackslash ←
   ShiftLeft, SpaceLeft and SpaceRight ← Space, Backquote ← Escape on 60 % → full.
5. **The rest** stay unmapped and are **kept**: harmless on this board and useful on another.
   The user may drop them.

`apply_map(layers, map, dropped)`: each layer keeps its own keys minus `dropped`, then each
pair target ← source copies the source's colour (Paint) or membership (mask) to the target.
After applying, `Layer::validate` runs; going over 256 paint keys shows "Too many painted keys.
Drop some." and blocks Use.

### 5.3 Screen

The screen is Choose keys in [DESIGN.md](DESIGN.md) §5.8. It shows the result on the keyboard in use, and the painted keys that have no place on it. The rules of §5.1 and §5.2 apply.


## 6. Keyboard and focus

Keys for the Presets page and for Choose keys are in [DESIGN.md](DESIGN.md) §7.

## 7. Code

New in core: `preset.rs` (Preset type over `ProfileFile`, `Kind`, `Meta`, `LayoutRef`,
`validate`, `used_keys`, `resolve`, `apply_map`) and `preset_index.rs` (index types, entry
check). Network in the gui with `catalog::{Transport, fetch_bytes, Http}` (feature
`download`). The daemon and IPC do not change.

## 8. Owner answers (2026-12-20)

1. Licence of `presets/`: CC0.
2. Index publishing: bot commit of `index.json` to `main`.
3. An online preset downloads once it stays selected for 300 ms.
4. "Fill new keys" is on by default (copy the colour of the key in the same spot).
5. An effect preset may be a single Paint layer (it then carries a layout).
