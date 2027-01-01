# Presets

Ready-made lighting that users browse, apply, save and share. Mockup: `mockup/presets.html`
(`?state=library|offline|effect|gallery|save|map-down|map-up|detail-v2`, `&theme=light`;
`detail-v2` takes `&sel=fits|mapping|effect|reactive`). Builds on `ARCHITECTURE.md` (§5 keys and layouts, §6 catalog,
§7 profile files) and [DESIGN.md](DESIGN.md) (screens and tokens).

## 1. Decisions

| Topic | Rule |
|---|---|
| Kinds | **Profile preset**: a whole layer stack. **Effect preset**: one layer. |
| Base layer | Every built-in preset (Lampkey's own) stands on a base: its lowest layer has the role Base (`EffectKind::role()`), is visible and has no mask. It gives the keys their colour where the layers above are dark. On it lie none, one or two layers that move, react or are painted. `cargo xtask presets check` enforces the base. Shared and saved presets are free: neither the check nor `Preset::validate` asks them for one. |
| Format | A preset is a profile file (schema 6 when a layer has a setting added after 1.2.0, else 5 when one has any `settings`, else 4 with a scene or a `blend` other than the default, 3 when a painted or masked key is a `Space.n`, else 2) plus `kind`, `meta`, `layout`. One parser for both. |
| Built-ins | The 217 files the project ships (48 effect presets, 169 profile presets) are embedded with `include_str!` in `core` (`crates/core/src/preset_builtin.rs`), each with the day it was added, ≤ 128 KiB in total (`BUILTIN_LIMIT`). Shared files are not embedded. |
| Online | Files in the repo's `presets/` folder. The app reads an index from raw GitHub, then only the files the user opens. |
| Sharing | The app opens a filled GitHub issue form, a bot checks it, the owner approves it (§9). A pull request works too. No server, no login in the app. The sharer needs a GitHub account and their GitHub name is public. |
| Licence | Everything shared is CC0. |
| Author | `Lampkey`, in any case, spacing or lookalike letters (`is_reserved_author`), is for built-ins only. |
| Trust | Data only: no code, no URLs, no paths. Value validation plus size limits. No signatures. |
| Network | GUI only, through the `catalog` crate transport. The daemon stays socket-free. |
| IPC | No new message. The GUI uses `ImportProfile`, `GetProfile`, `PreviewProfile`, `SaveProfile`, `GetLayout`. |
| Layouts | Effects are layout-independent. Only Paint keys and masks name keys, so only they need mapping. |

### 1.1 Built-in presets

Author `Lampkey`. The app lists them in the order of `preset_builtin.rs`: the looks, then the effect presets; in each,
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
Their Key glow of 95 % is on purpose too: the limiter watches a plain effect only once it has a setting, and in fast
typing their rings need it.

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
| `meta.app` | The Lampkey version that wrote the file. An older app shows it in "Needs Lampkey X", so a built-in preset with schema 5 says 1.1.0, one with schema 6 says 1.3.0. |
| `layout` | Required when any layer has Paint keys or a mask; absent otherwise. `id` is a layout id (§5 of ARCHITECTURE), `name` is for display when the id is unknown. |
| `fps` | Dropped on import of an effect preset, before validation: any value is accepted there. |
| `layers[].blend` | Optional: how the layer mixes with those below. `blend` (default, left out), `cover`, `add`, `brightest`, `tint`, `reveal`, `cut_out`, `contrast` (`ARCHITECTURE.md`, "Mix modes"). Any other value is a broken file. A file that names one is `"schema": 4` or higher. |
| `layers[].effect.settings` | Optional: the effect's own settings that differ from their default, `{ "rest_low": 3.0 }` (ids and ranges: `crates/core/src/dial/`, `EFFECT-SETTINGS.md` 5). An unknown id or a value out of range is a broken file. A file with any is `"schema": 5`, with one added after 1.2.0 (`held` of Sparks) `"schema": 6`. |

- No key list or layout hash in the file: the app gets the geometry from the layout id.
  Generic grid ids (`generic-6x21`) carry their own size.
- **Validation** (`core::preset::Preset::validate`): `ProfileFile` validation (every
  `Layer::validate` and `Profile::validate` limit, including 16 layers, 256 paint keys, 1–16
  colours, speed 0.1–4.0), then the table above. A preset that fails is rejected whole, with
  the first error in plain words.
- **Size limits:** a local file ≤ `PROFILE_JSON_LIMIT` (256 KiB); an online file ≤ 64 KiB; the
  index ≤ 1 MiB. Limits are checked before parsing.
- **Newer files:** a `schema` above `PROFILE_SCHEMA`, an unknown effect `type` or scene, or a Paint or
  mask key name this build lacks marks the preset "Needs Lampkey X" (X from `meta.app`). It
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
The folder holds the built-ins (§1.1) and what users shared. The gui embeds the built-ins and knows
their ids, so the online list hides an entry with a built-in id.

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
      "sha256": "…64 hex", "colors": ["#ff3b3b", "#ffd23f", "#0b1430"], "frame": "0b1430ff3b3b…",
      "added": "2026-12-20", "motion": "still" }
  ]
}
```

- `effect` replaces `layers` for an effect preset (the effect `type`). `keys` lists the
  Paint and mask keys and is absent when there are none: the list can show "N keys to map"
  without downloading the file. `app` is the file's `meta.app` (absent when it has none), for
  "Needs Lampkey X" without a download.
- `added` is the day the preset was added (UTC), for "New first". The index run takes it from the
  list of built-ins, else from the old index, else it is the day of the run. So it needs no git
  history (CI checks out one commit), and a preset keeps its date as long as the old index does.
- `motion` is `still` (plain colours and paint), `moves`, or `reacts` (some visible layer answers
  typing, whatever else moves). In the app: `Preset::motion()`, and `builtin_added(id)` for the date
  of a built-in.
- Both are optional fields. Lampkey 1.2.0 ignores them (`crates/core/tests/index_1_2_0.rs`).
- **Size:** the file is compact JSON (one line), ≤ 1 MiB (`INDEX_LIMIT`), at most 2048 entries.
  Today it is about 1.1 KiB per preset, so the 1 MiB is reached near 950 presets; the check then
  refuses new ones.
  One entry is ≤ 16 KiB of compact JSON (`MAX_ENTRY_JSON`). `xtask presets check` and `index`
  build the index in memory and fail on any of these, so CI never publishes an index the app refuses.
- **Reading:** a bad header, more than 2048 entries or a repeated id refuse the whole index. An
  entry the app cannot read (a key or kind from a newer build, a broken field) is left out and
  counted in the log; the others show.
- `frame` is one `rrggbb` per key of the source layout (or of `wooting/two-he-iso` when there
  is no layout), in layout key order, rendered by CI with the `effects` crate at t = 1.1 s.
  Reactive effects get one simulated press of the centre key at t = 0.5 s. The thumbnail is
  drawn from it, so the list needs no download.
- **Fetch:** the index from `https://raw.githubusercontent.com/NoxLoveYa/lampkey/main/presets/index.json`;
  a file from `…/lampkey/<commit>/presets/<id>.json`. The commit pin makes files immutable
  and avoids CDN races between index and file. A redirect to another host is not followed, for the index and for a file.
- **Download check:** limit = min(entry `size`, 64 KiB); then exactly `size` bytes; then sha256 must match; then
  `validate`; then every field of the entry that the file says itself (name, author, description, tags, layers, effect, layout,
  keys, `schema`, `app`, `colors`, `motion` when the entry has it) must be as in the file. `frame` and `added` are not
  compared. A cached file is checked the same way. Any failure shows "This preset is damaged. Try again later." and keeps
  nothing. A preset that was read is checked anew when a refresh changes its entry.
- **Cache:** `%LOCALAPPDATA%\lampkey\presets\index.json` and `files\<sha256>.json`. Files
  not in the current index are deleted after a successful refresh. A file is read when it is needed: for a card in view, an
  opened preset, the effect picker and Share.
- **Consent:** asked once, on the Presets page. The answer is one word, `yes` or `no`, in `%APPDATA%\lampkey\shared-presets.txt`;
  no file or any other text means it is asked again. Settings, Online changes it. Without a yes the app makes no request for
  presets, and nothing in the cache is shown, offered or fetched again. When the answer can't be written, it holds until the
  app closes, the file of the old one is deleted so that it is asked again, and the app says so. When a no can't be written
  and the old file can't be deleted either, it says to turn Shared presets off again the next time.
- **What GitHub sees:** the internet address of the user and which files are asked for, as every website does. The app sends
  no name, no keyboard and no look.
- **Refresh:** after a yes, when the Presets page opens and there is no list or it is older than 1 h; at once on the yes itself,
  Try again and F5. The cached list shows meanwhile, and nothing is said while a newer one comes. No request at app start, on other
  screens, from the page of one preset or in the background. Leaving the presets stops what runs.
- **Files:** a preset is downloaded when it stays open for 300 ms, or by Use and Save. One that needs a newer Lampkey is not
  downloaded.
- **Yours:** the GUI writes user presets to `%APPDATA%\lampkey\presets\<slug>.json`,
  atomically (temp file + rename), as the daemon writes profiles.

### CI

- **PR check** (`cargo xtask presets check`, a step in `ci.yml`): size; schema; `kind` matches
  the folder; slug matches the file name; `validate`; for a built-in the base layer (§1), for any
  other file not the author `Lampkey`; meta limits; layout id is known
  (`brands::layout`); every key exists in that layout; names
  are unique; built-ins ≤ 128 KiB. Errors name the file and the field.
  `check` also builds the index in memory and fails when it breaks a limit of §3 (the 1 MiB
  size, the entry cap). `ci.yml` fails a pull request that changes `presets/index.json`: only
  the bot writes it. The symlinks of `presets/` are refused.
- **Index** (`index-bot.yml`, shared with `switches/`, on push to `main` when `presets/**`,
  `switches/**`, the effects crate, the layout JSONs, the index code of `core` or `xtask`
  changed, by hand, or called by `preset-release.yml`): one try is `index-once.yml`, two jobs.
  `build` has the read-only token, runs `cargo xtask presets|switches check` and `index`
  (`--locked`) on one commit and uploads both `index.json` files. `commit` has `contents: write` and runs no cargo and
  no repo script: it checks out that commit and pushes the files that changed onto it. When `main` moved, the next try
  builds again from the new `main` (three tries, then the run fails). Every other job keeps the read-only token.

### `presets/README.md` outline

1. What a preset is (profile vs effect), with one screenshot.
2. Make one: build it in Lampkey, Save as preset, Export file.
3. Share it: from the app (§9), or fork, add the file to `profile/` or `effect/`, open a PR.
   The app shows it within an hour of the approval or merge.
4. Rules: limits, slug, tags, one preset per PR, licence of contributions.
5. Fix a failing check: the common errors and what they mean.

## 4. Screens

The screens are in [DESIGN.md](DESIGN.md): the Presets page (§5.7), one preset with Choose keys (§5.8) and My looks (§5.9). The rules under them are here.

- **Use** puts the preset on the keyboard at once. It stays there, also after the window closes, until another card is used. It joins My looks when the user saves it or first edits it.
- **Extra keys:** a key the keyboard lacks goes on a suggested key (§5.2) when one fits. **Choose keys** changes those places.

### 4.1 Import and export

- **Import** (Presets, My looks): a preset or profile file goes into Yours. A profile file becomes a look. An effect preset stays a preset and is not a look.
- **Export** writes the preset file as it is (built-in, yours or downloaded), for a PR or to keep. Sharing (9) is the easier way.
- Sharing fields, as §2: name 1–64 characters, author 1–64 characters (optional), description ≤ 280 characters, tags ≤ 8.

### 4.2 Online failures

- **No connection:** the cached list stays, with its age, and what was downloaded works.
- **Never fetched and offline:** the wall has the presets of this computer, and a band says that the shared ones are missing.
- **Index damaged or too large:** the cached index stays, and the band says that the new one can't be read.
- **Not downloaded:** a shared preset can't be used until it is downloaded: "Needs a connection".
- **A file that fails its check:** "Damaged. Try again later" on its card, Try again on its page. Nothing of it is kept.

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
3. An online preset downloads once it stays open for 300 ms.
4. "Fill new keys" is on by default (copy the colour of the key in the same spot).
5. An effect preset may be a single Paint layer (it then carries a layout).

## 9. Sharing from the app

The screen is Share in [DESIGN.md](DESIGN.md) 5.12 (`crates/gui/src/app/share.rs`). It checks with `share_link` and
`same_look`, rules of the bot, and with the names of the built-ins and of the cached index. Only the bot checks for
flashing and for names that only look like another.

```
app: share_link(preset) → issue form, filled → the person presses Submit
preset-nudge.yml:   shared or edited: a pause, then preset-check.yml
preset-check.yml:   also every 30 minutes: who waits → check → comment with the approval line, label `checked` or `needs-fix`
owner:              comment `/approve <code>`
preset-publish.yml: may this account approve? → preset-release.yml:
                    check again → commit presets/<kind>/<slug>.json → index → site → close
```

### 9.1 The link

`led_core::preset::share_link(&Preset)` returns:

- `ShareLink::Filled { url }`: open it. The form holds the title and the preset.
- `ShareLink::Paste { url, text }`: the preset is too long for a link. Put `text` on the clipboard,
  open `url` (the form with the title only) and ask the person to paste into the field "Preset".
- `Err`: the bot would refuse it (no layout for painted keys, no layer that gives light, a brightness of 0, a character that cannot be seen,
  the author `Lampkey`, over 64 KiB).

Layers that give no light (off, or at zero strength or brightness) are left out (`for_sharing`). The text is compact
JSON with every default left out. A link is `Filled` when the sign-in link
GitHub builds from it (the whole link encoded again) is at most 6,800 bytes (`LOGIN_LINK_LIMIT`).

- Measured on 2026-12-30, signed out: that sign-in page answered at 6,997 bytes and failed at
  7,079; longer still, GitHub dropped the whole prefilled form.
- Assumed: it stays so; a signed-in visitor, reported to get 8,191 bytes of the link itself, is
  never worse off; Windows and the browser open a link of that length.

### 9.2 The bot

The form is `.github/ISSUE_TEMPLATE/share-preset.yml`; the bot finds its issues by the label `preset` it sets.
Name, author, description and tags come from the preset JSON only.

**The check** (`cargo xtask share`) refuses:

- a CC0 box that is not ticked beside the whole sentence of the form (what stands in an HTML comment counts for no
  field);
- a preset `Preset::parse` or `validate_for_sharing` refuses, an unknown layout or key, an index over its limits;
- a layer that gives no light (off, its strength or brightness 0, or a mask of no key), a preset at brightness 0, and
  a character that cannot be seen (`text::is_unseen`);
- the author `Lampkey` or what reads like it; the lighting of a preset there is (names and words aside); a name that
  is, or reads like, one there is (Unicode's confusables, spaces and case aside);
- flashing with nobody typing, or from one press or one held key, and a layer that does so on its own (below). A check
  that is not over after 5 minutes refuses too. The answer says what flashes, when, about how many times a second, and
  that slower or dimmer changes help.

**What is played** (`effects::flash`). The preset is played at 60 frames a second on every layout the app ships and on
its own, painted keys and masks placed as the app places them. A long run is 12 minutes, a lap of the slowest cycle a
preset can set, and a minute more at each of an hour, a day and a week on the clock. A preset that does not answer keys
has only the first.

| Run | What the hands do | A rule broken |
|---|---|---|
| Nobody typing | Nothing, for a long run. | Refuses. |
| One key on a board at rest | Each key, tapped and held for 5 seconds, each time on a fresh board and at another moment of the clock, followed until the board is at rest again, at most a minute. | Refuses. |
| Keys one after another | One press and a minute of nothing, then each key in turn, the largest first, held for 5 seconds, one every 6 seconds, for a long run. | Warns. |
| Typing | For a long run: 10 presses a second (along a row, across the board, on four keys), one key tapped 3 times a second, a held key, eight keys held at once. | Warns. |

The line between the two: what one press or one held key causes refuses, what takes several presses is typing. The
last two runs are played only for a preset that passed the others on every layout. **A warning** stands near the top of
the bot's review, before the approval line, and the owner decides: it says what was done, the worst found on any
layout (how many flashes a second, the area in cm² and about how many keys, general or red) and that nothing flashes
without typing. It also tells the author that slower or dimmer changes would take it away, which is optional.

**Each layer on its own** is played too, with nobody typing, at full brightness and strength, on the preset's layout
and four that stand for all (full size, 60 %, split space bar, small pad): it can be taken out of the preset. A layer
with a mask is played with it and without it, as whoever takes only its effect has it on all keys. A failure
refuses.

**The flashing rules.** [WCAG 2.3.1](https://www.w3.org/TR/WCAG22/#dfn-general-flash-and-red-flash-thresholds) allows
3 general and 3 red flashes within any second, and more only while the area that flashes at the same time is at most
0.006 steradian within any 10 degree circle of sight. It leaves out a general flash whose darker state is above 0.8;
here it counts, as the app dims and a dimmed board has it below. On a keyboard:

- The viewer is near, 50 cm from the keys and straight on: the circle has a radius of 4.4 cm, the area is 15 cm².
- A key takes its whole place in the layout (19.05 mm a unit, 3.6 cm²), so the area is 4.1 units. A lit key's light
  spills past its place, so **3.5 units** are taken: three keys of one unit may flash at once, four side by side may
  not. A large key counts by its size: a space bar of 6.25 units is over the area alone, one of 2 units is not.
- "At the same time" is not timed by WCAG, so two readings are held and either breaks the rule. Keys that each flash
  more than 3 times within the same second add up, in step or not (so a checkerboard of keys fails, which is as bright
  overall in every frame: its squares are far over WCAG's 0.1 degree for a fine pattern). And in each circle, the
  area of the keys that got brighter within the last 100 ms, less the area of those that got darker, may not go over
  the area up and then down more than 3 times a second, also when areas take turns and no key alone does. The light
  in the circle has to go the same way, by at least what that area gains from 0.1 of luminance (or that much red).
  Light that moves across the board, rain or stars brighten about as much as they darken and do not count. Keys that
  darken a little would hold that difference down at full light and drop out on a dimmed board, so this is also counted
  on the colours dimmed as the app dims them, to 90, 80, 70, 60, 50 and 40 % and to the preset's own brightness, each
  on its own.
- Beside WCAG: no one key may go from dark to bright more than 3 times a second by its brightest channel (0.4 of
  full), and the board as a whole may not jump from dark to bright within 100 ms.

**What the check cannot bound.** It cannot promise that a preset is safe for a person with photosensitive epilepsy:

- It looks at the colours the app computes, not at what a keyboard's LEDs and keycaps make of them, for the viewer and
  the typing above and no other.
- It plays at 60 frames a second from the times on the clock above. The daemon runs on its own clock and renders at the
  frame rate of the user's settings, the profile and the keyboard: other moments of the same lighting are shown.
- It plays the preset as the whole look. A layer added to another look mixes with that look's layers, and what the
  keyboard draws over a look (its signs) is not played.
- Of the brightness a user sets, the steps above are counted for areas in turns, not those between them nor theirs
  times the preset's own; the switch correction of a keyboard scales the three colour channels unequally, which is
  not played.
- An effect taken out of the preset is played on all keys and on its own mask, not on a mask of the user's.

This is stricter than what the built-ins are held to: the brightest channel alone with typing (`no_preset_flashes`), and
all of these rules only with nobody typing and from the space bar and H pressed and held, on three keyboards and 70
seconds of the clock (`no_shipped_preset_flashes_with_nobody_typing_or_from_one_key`). Many that react to typing would
be warned of (`bass-cut` is one).

The published file is written anew from the parsed preset. The slug comes from the name; a taken one gets `-2`, `-3`.

**The answer** lists every text of that file, escaped, in one block; names the GitHub account that submitted it apart
from the author name written in the preset; points out names that mix writing systems; shows the file; links the run's
`preview.svg` (a picture of the keys) and `preset.json` (import it in Lampkey to try it); and gives the approval line.

**Approval** is a new comment that is `/approve <code>` and nothing else, by someone with write access. The code is
the SHA-256 of the reviewed file, so it names one version. It publishes only if, right before the push, the comment is
unedited and still there, its author may write, the issue is this one of this repository, open, unlocked, not
published and not closed, locked or moved since the comment, and its text is unchanged and still gives that file. The
comment has to be the one that started the run, by the same person, not through an app. To take an approval back before
the push, delete the comment, or close or lock the issue. The commit is made first; then the issue's history is read,
and last the comment, the approver's permission and the issue, one request each, and the push follows. What is done
after its request comes too late.
Labels only show the state.

**One commit.** The preset is checked and committed against one commit of `main`, and pushed with that commit as the
one `main` must still be (`--force-with-lease`), so a `main` that moved, forward or back, is not written to: the preset
is checked again on the new one (three tries, then the run fails). The index files are built from the head of `main`
and pushed the same way, never rebased. The preset's commit records the issue, the approval comment, the file and its
digest in trailers. Only a commit on the first-parent line of `main`, written and committed by the bot, with one of
each trailer, that added that very file is such a record; two for one issue stop the run, as any failure of git or
GitHub does. A run that died after its push goes on from that record, without the comment: use "Re-run failed
jobs". A preset that was removed or changed since is neither put back nor called live. The site is always built from
`main`; after "Re-run failed jobs" on an old build it is not deployed once `main` went on ("Re-run all jobs").

**When.** `preset-check.yml` looks at what waits soon after a preset is shared or edited, and on a timer, at 13 and 43
minutes past the hour. The timer alone is not enough: GitHub started it only every 5 to 8 hours (4 runs in 19 hours).
The form and the bot say the answer "usually comes within a few minutes, at busy times it can take some hours", after an
edit too.

- **An event** is an issue with the label `preset`, open, that is opened, reopened, unlocked or edited. It
  starts `preset-nudge.yml`, which waits 7 minutes and then calls `preset-check.yml`. The event only says "look now":
  nothing of it is handed on, and the check picks as the timer's does. Another issue or a label starts nothing. A new
  title does start a look, which finds nothing new.
- **One run at a time and one waiting.** A newer waiting run takes the place of the older, which then runs no job and
  makes no request. An event that starts nothing is put in a group of its own, as GitHub would otherwise let it take that
  place.
- **Never two checks at once:** the job of `preset-nudge` that calls the check, the timer's run and a run by hand share
  one lock, and up to 100 of them wait in turn. A run of `preset-nudge` started by hand can be replaced like any other;
  one of `preset-check` is not.

A run takes at most **3 presets, one an author, the one waiting longest first**. A preset waits when its issue is open,
labelled `preset`, neither `published` nor locked, and the bot never answered on it, or its text was edited since the
bot's last comment (a new title, a label or another person's comment does not count). When more wait than a run took,
the run asks for the next one, once all of its answers are posted. `checked` or `needs-fix` stays on an edited issue
until its check; publishing compares the text itself. By hand, someone with write access has any issue checked at once:
Actions, preset-check, "Run workflow", with its number; without one it does what the timer does. An answer is taken away
again when the text was edited as it was posted, so that the next run checks the new one.

**Many open issues.** A run reads two lists in one request: the 100 oldest that have neither `checked` nor `needs-fix`
(a search), and the 100 touched last (the repository's own list of issues, as the search may not have a new one yet). An
answered one leaves the first list, so every new preset is reached in the end, however many are open. A new one has to
wait for that only while more than 100 older ones are unanswered **and** more than 100 others were touched after it;
the owner then closes the junk, or runs the check by hand with its number.

**Not reached.** An edited preset that was answered is not seen once 100 others were touched after it, nor on a very
long thread, where the bot's answer is not among the last 100 comments and the edit is older than all of them. The owner
runs the check for it by its number.

**Requests.** GitHub gives the workflows of the repository 1,000 an hour. A run with nothing to do makes one. A full one
makes under 40, however long the threads are: it reads the lists, each of its 3 issues three times and at most the last
200 comments of each, writes a comment and two label changes on each, and may ask for the next run.

**The worst hour** is planned at 440 requests, rounded up: a full run was counted at 22 REST requests. The list of
what waits and the label changes also use GraphQL, which has a limit of its own. Every run that an event or another
run asks for goes through `preset-nudge`, which has one at a time and pauses 7 minutes before it asks anything: 9 at
most ask in any hour. The timer adds about 2. That is 11 runs of 40, whatever the number of issues, edits and
accounts. Runs by hand come on top.

**The worst hour in runners:** one check at a time, and 4 jobs at once at most (the pause of one run beside the 3 answer
jobs of a timer's run). A nudged run is 7 jobs at most and holds one runner through its pause. An event that starts
nothing costs a run with every job skipped: no runner, no request.

**When a check fails.** One that ends with an error or takes over 6 minutes is answered "could not be checked", which
counts as answered: an edit of the text tries it again. The others go on. When xtask does not build, the presets folder
of `main` does not pass or GitHub does not give the issue, nothing is said and the next run tries. A run can therefore ask
for the next one without having answered anything: the 7 minutes bound what that costs, and the owner closes the issue
that keeps coming back.

A comment starts a runner only if it begins with `/approve` and comes from an owner, member or collaborator; the
account's write access is asked before anything is checked out.

**Security:** issue and comment texts are never put into a command. Jobs that run code of the repository on them have
a read-only token and save no cache; jobs that write run none of it, and take from the others only the expected files,
by artifact id, with a path built from a checked kind and slug or a checked number. The shell steps are in
`.github/scripts/preset`, tested in `xtask` against a fake `gh`.

**A pull request** does not go round the check. `presets check` holds every file that is not Lampkey's own to the same
rules as the form: layers and preset that give light, no copy of another's lighting, no name that reads like another's,
no hidden characters, not the author `Lampkey`. With `--base REF`, as CI runs it on a pull request, it also plays the
new and changed files for flashing: a refusal fails, a warning is printed and passes. Files that were there before are
not played again, so CI stays quick however many there are.

**The owner, before merging one that adds a preset:** CI runs the pull request's own checker. Look at "Files changed":
only when everything there is in `presets/` was the preset checked by the checker of `main`. A pull request that also
changes anything else gets no merge for its preset on the word of its CI (CI leaves a notice when that is `xtask/`,
`crates/` or `.github/`, which the pull request can take out too).

Never bring a contributor's commits onto `main` by a local fast-forward: use GitHub's merge or a merge commit, as the
bot's record is known by the name on a commit of `main`'s own line.

### 9.3 Owner: once, before the merge to `main`

The bot is open to everyone with a GitHub account from the merge on. All commands are for PowerShell and change
nothing that is already so.

1. Make the labels, before anyone uses the form: it puts `preset` on an issue only if the label is there, and the bot
   finds presets by it.

   ```powershell
   $repo = 'NoxLoveYa/lampkey'
   gh label create preset    -R $repo --force --color 1d76db --description 'A shared preset'
   gh label create checked   -R $repo --force --color 0e8a16 --description 'Passed the check, waits for the owner'
   gh label create needs-fix -R $repo --force --color d93f0b --description 'Did not pass the check'
   gh label create approved  -R $repo --force --color 5319e7 --description 'Approved, being published'
   gh label create published -R $repo --force --color 0052cc --description 'In Lampkey'
   ```

2. Settings, Actions, General, Workflow permissions: "Read repository contents and packages permissions", and leave
   "Allow GitHub Actions to create and approve pull requests" off. The workflows ask for what they need.

   ```powershell
   gh api -X PUT repos/$repo/actions/permissions/workflow -f default_workflow_permissions=read -F can_approve_pull_request_reviews=false
   ```

3. Everyone with write access can approve a preset. Look at who that is:

   ```powershell
   gh api repos/$repo/collaborators --jq '.[] | select(.permissions.push) | .login'
   ```

4. If `main` gets branch protection, the workflows' bot must be allowed to push. It pushes with
   `--force-with-lease`, only ever one commit onto the head it names, which a rule against force pushes lets through.
5. Watch the repository's issues (Watch, Custom, Issues) to hear of new presets.
6. The timer and `preset-nudge` run from `main` once the workflows are there; to stop the checks, disable both. GitHub
   switches the timer off after 60 days without activity in the repository (it mails first): turn it on again.

   ```powershell
   gh workflow enable preset-check -R $repo
   ```

### 9.4 Owner: try the whole flow

1. Open `https://github.com/NoxLoveYa/lampkey/issues/new?template=share-preset.yml&title=Preset%3A%20Trial`,
   paste the text below into "Preset", tick the box, submit.

   ```json
   {"schema":2,"kind":"effect","name":"Zz trial","brightness":1.0,"layers":[{"effect":{"type":"static","colors":["#10203f","#3f1020"]}}]}
   ```

2. A run of `preset-nudge` starts at once; the bot answers after about 10 minutes and labels it `checked`. Not to
   wait, start the check by hand (`gh workflow run preset-check -R $repo`). Open the files of the run, look at
   `preview.svg` in the folder named after the issue's number.
3. Wrong code: comment `/approve 0000000000000000000000000000000000000000000000000000000000000000`. The bot says it
   is not the code of this preset and gives the line again. Nothing is committed.
4. Edit after the review: copy the line, then change a colour in the issue and wait for the new answer. Post the old
   line: not published.
5. Post the line of the latest answer. The preset appears as `presets/effect/zz-trial.json`, the index and the site
   are built, and the issue closes with "It is live".
6. Rerun: in that run of `preset-publish`, "Re-run all jobs". It finds its commit, commits nothing and says nothing
   twice.
7. Remove it. `index-bot` then rebuilds the index; run `pages` by hand if the site should drop it at once.

   ```powershell
   git switch main
   git pull
   if (Test-Path presets/effect/zz-trial.json) {
       git rm presets/effect/zz-trial.json
       git commit -m 'chore: remove the trial preset'
       git push
   }
   ```
