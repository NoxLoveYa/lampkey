# Design of the desktop app (v3)

The binding design of led-setter's window: what it looks like, how it behaves, and how to build it. The reference is
`mockup/v3/app.html` (open it in a browser, everything works; `?screen=`, `?state=`, `?theme=`, `?board=` jump to a place) and its
shots `mockup/v3/shots/app-*.png`. Where this file and the mockup differ, this file wins.

Sizes are logical px. The smallest window becomes 900x600 (today 860x600). "Narrow" is a window up to 1000 wide, "low" one up to
640 high; both apply at 900x600. Renderer limits: `V3-SLINT-BUDGET.md` (branch of the spike). The drawn keyboard, its light and
the pictures of cards are `crates/gui/src/draw/` and `ui/board.slint`; they are used here, not specified.

## 1. Principles

1. **The keyboard is the colour.** Everything else is warm neutral: no accent colour, no borders, no glow on controls.
2. **One stage, one dock.** The keyboard has the same place and size on every screen that shows it. Only the dock below changes.
   Editing never shrinks it.
3. **A click never loses work and never asks first.** Trying is using. Unsaved edits wait in their look.
4. **The common thing is on the surface, the rare thing is one step away** (a menu or its own dock), and nothing is removed.
5. **State is said in words**, next to the name. Colour never says it alone.

## 2. Tokens

| Token | Dark | Light | Use |
|---|---|---|---|
| `page` | `#171614` | `#f1eee9` | window; the light fades into it |
| `sheet` | `#201e1c` | `#faf8f5` | dock with settings, ground of a picture |
| `tone` / `tone-2` | `#2b2926` / `#3a3733` | `#e9e5de` / `#d8d3ca` | control at rest / under the pointer |
| `ink` / `on-ink` | `#f6f3ee` / `#171614` | `#1d1b19` / `#faf8f5` | text, main button, chosen state / text on it |
| `soft` | `#bdb7af` | `#534d46` | second-level text |
| `pop` / `pop-tone` | `#2b2926` / `#3a3733` | `#ffffff` / `#f0ede8` | menus and dialogs / control on them |
| `veil` | `#0a0908` 62 % | `#28221a` 38 % | behind a dialog |

| Type | Size / line | Weight | Tracking | Use |
|---|---|---|---|---|
| h1 | 44 (narrow 38, low 36) / 1.1 | 600 | -3.5 % | name of the look or page |
| h2 | 24 / 1.15 (19 for groups on a page) | 600 | -2 % | dialog, empty state |
| h3 | 17 / 1.3 (18 for facts in a dock) | 600 | -1 % | dock title, large card |
| sub-line | 16 / 24 | 400 | 0 | state under the h1 |
| body | 15 / 1.4 (14 in small buttons and card names) | 400, 500 on controls | 0 | |
| label | 13 | 400 | 0 | names of groups; nothing smaller except 12 px tool and block labels |

Font: Hanken Grotesk (SIL OFL 1.1), embedded. Numbers that change are tabular or have a fixed width. Radii: 8 small control, 12
button and card, 18 large picture and dialog, 14 menu and toast. Space: gutter 40 (narrow 32); 8 between controls, 14 between
small cards, 20 between large ones. Shadow: only menus, dialogs and a dragged layer: 0 18 50 black 50 % (light: `#3c3224` 20 %).
Focus: 2 px `ink` ring, 3 px off the control (inside by 2 px in menus and lists), only after a key was used.

**Motion.** `cubic-bezier(0.22, 1, 0.36, 1)`: 120 ms hover and press, 200 ms a page or dialog fades in, 280 ms a new dock rises 16
px. A dock may not fade as a group (Slint fades per item): it rises only. Nothing scales. With "reduce motion" all durations are
0, pictures and stage stand still, and the strip jumps instead of scrolling.

`ui/tokens.slint` exists. The foundation adds `veil`, changes light `soft` to `#534d46` (and in `draw/material.rs`), and replaces
the text sizes by the ones above, with the narrow and low values as properties that follow the window.

## 3. Frame

| Part | 1100x700 | 900x600 | Content |
|---|---|---|---|
| Bar | 52 | 52 | word mark, nav (Lighting, Presets, My looks), right: keyboard name with menu, settings, window buttons 44 wide |
| Head | 80 (96 on pages) | 64 (80) | h1 + sub-line left, actions right |
| Stage | what is left: 372 high | 312 high | keyboard, centred |
| Dock | 196, padding 20 | 172, padding 14 | the only part that differs per screen |

- **Stage screens**: Lighting, Customise, Layers, Keys, opened preset, Choose keys, Keyboard setup and its tools. **Pages** (head,
  optional filter row, scrolling content): effect picker, Presets, My looks, Settings, About.
- **Size of the keyboard**: `unit = floor(min(cap, (w - 2 side) / (cols + 0.68), (stage height - 20) / (rows + 0.86)))`, `side` 28
  (narrow 24), `cap` 60 (84 above 760 high). This gives px per key: 60HE+ 60 / 49, 80HE 47 / 39, Two HE 45 / 36. A large board
  uses the full width; it is not cut, scrolled or drawn differently.
- **Light on the page** is zero 24 px below the head, at the dock, and at the side edges (ramp 70 px). No visible edge, and all
  text keeps its contrast.
- Dock kinds: plain (`page`, for the strip and preset facts) and sheet (`sheet`, for settings).
- A bar item that has the current page gets a `tone` fill, weight 600. Keyboard trouble shows as a small icon plus words in the
  keyboard button.

## 4. Shared components

`app.html` shows every state. The only line around a thing is a faint inner edge on swatches (`#80786e` 30 %). Disabled is 45 %
opacity on single items, and the reason is in the tooltip.

| Component | Size | States and rules |
|---|---|---|
| Button | 40 high, pad 18, r 12; small 32, pad 13, r 8, text 14 | `tone`, hover `tone-2`. **Main** = `ink` fill, one per head at most. **Quiet** = no fill, `soft` text, hover `tone` |
| Icon button | 40 or 32 square | always a tooltip and an accessible name |
| Segments | track `tone` r 12 pad 3; items 34 high (28 in a dock) | chosen = `ink` fill, 600. For 2 to 4 short choices |
| Chip | 32 high, r 8 | chosen = `ink` fill. For filters and sets of keys |
| Switch | 38x22, knob 16 | on = `ink` fill and knob right |
| Slider | track 4, knob 16, row 36, hit area 28 | name left (80), value right (44); arrows step, Page steps 10x; two-sided variant without fill |
| Text field | 40 high (44 in dialogs), r 12, `tone` | hint text in `soft`; error text below, never only a colour |
| Search | 200 wide (narrow 150) | filters while typing; Esc empties it |
| Small card | strip 164x84 (narrow 144, low 74); picker 5 columns, 92 high (78); name row 26 | hover: 7 % `ink` over the picture and name in `ink`. **Chosen: 2 px `ink` ring, 3 px off, check icon, name 600** |
| Large card | 3 columns, 172 high (142), r 18; name 17, line 13, one button | the picture opens it, the button uses it |
| Menu | 224 to 330 wide, rows 38, r 14, pad 6 | icon, text, optional second line 13; check on the chosen row; 6 px gap instead of a line |
| Dialog | 400 or 500 wide, pad 24, r 18, on `veil` | h2, text, content, buttons right: Cancel then main. Enter = main, Esc = cancel, focus returns to the opener |
| Toast | 42 high, r 14, `ink` fill, 10 above the dock (24 from the bottom on pages) | one at a time; 5 s, 8 s with a button. Clicks pass through except on its button |
| Band | 48 high, r 12, `tone`, above page content | icon, sentence, one action. For offline, loading, a file that could not be read |
| Empty state | centred h2, sentence, one or two buttons | |

**Pictures.** A small card always shows the whole board. Only large cards may come close to a corner, and only for Still,
Breathing, Colour cycle and Key fade. A still picture of a pulsing effect uses the brightest of a few sampled moments, so no card
is black. A picture is made when it scrolls into view; until then the card is `sheet`.

**Legends** on lit keys are pure black or white, whichever has more contrast on the cap (at least 4.5:1 on any colour).

## 5. Screens

### 5.1 Lighting (`app-lighting*`)
Head: name of the look with a menu (Rename, Duplicate, Save as a preset, Export, Delete). Right: pause, and **Customise** as the
main button. Sub-line, first match wins: trouble with its one action; "Preset. Not in My looks yet."; "Changed, not saved yet";
the description; else the names of the first three layers.

| State | Head actions |
|---|---|
| saved look | pause, **Customise** |
| edited look | pause, Undo changes, **Save**, Customise |
| preset in use | pause, Save to My looks, **Customise** |

Dock: the strip. "My looks", then "Presets" (the preset in use if it is not listed, 12 chosen ones, and a card "All N presets").
It scrolls sideways: wheel, two arrow buttons at the right, arrow keys. My looks are in the order of the daemon (by name). The
scroll position is kept; the chosen card is brought into view. A look with edits says "Not saved" beside its name.

First run: the same screen with h1 "Pick a look", "Click a picture below. Your keyboard changes right away.", and only presets in
the strip. No wizard. With no keyboard, a device error or no driver, the stage is unlit, the sub-line says it and offers the one
action. Everything else keeps working; edits apply when a keyboard is back.

### 5.2 What a click does to work (binding)
- **Look**: the keyboard, the head and the stage change at once. Edits of the look you leave stay with it as its draft. Coming
  back shows them again. Nothing asks "save changes?".
- **Preset**: it is used, and stays on the keyboard, also after the window closes, until another card is used. It is not in My
  looks yet. "Save to My looks" (or Ctrl+S) keeps it.
- **First edit of a preset in use** adds it to My looks by itself, under its name (or "Name 2"), and a toast says so.
- **Save** writes the draft; **Undo changes** drops it, and its toast can bring it back.
- Drafts are written to disk 500 ms after the last edit and before the window closes. While the window is closed the keyboard
  shows the saved look; opening it again shows the draft with "Changed, not saved yet".
- "Show changes on the keyboard" off (Customise, "..."): edits show on the stage only, until Save.
- Deleting a look asks once, and its toast can undo it. After the last look, the preset "Warm white" is in use.

### 5.3 Customise (`app-customise*`)
Head: name with its menu; sub-line "Candy wave, layer 2 of 3" (opens Layers), plus ". Not saved yet" with edits. Right: pause,
"..." (Show changes on the keyboard, Save this layer as a preset, Rename layer), Undo changes and Save with edits, Done. It opens
on the layer the look is mostly made of: the first visible one that is neither painted nor reacts to typing.

Dock, sheet, three columns 164 / rest / 316, gap 36 (narrow 136 / rest / 268, gap 20). No scrolling at either size.

| Column | Content |
|---|---|
| Effect | its moving picture 82 high (72), a row with the effect's name (opens the picker), a row "Layers 3" |
| Colours | swatches 52 high (46) sharing the width, "+" to add one between; above 8 colours two rows of 8; at most 16. Below: "Ready-made colours", six blends and "More" (12, by name) that change the colours only |
| Motion | Speed 0.1x to 4.0x, Direction (four arrows), Brightness, "Keys: All keys" (opens Keys). Only rows the effect has |

- **A swatch opens the colour editor in the same column**: swatches shrink to 32 with a bar under the open one; below a shade
  field, hue slider, code field, remove and Close. It replaces the ready-made row, so nothing moves elsewhere.
- An effect without colours says "This effect has no colours to choose."
- **Painted keys**: the colour editor is always open, and Motion becomes five labelled tools (Brush, Select, Pick, Fill, Erase, 54
  high) with the count of painted keys, "Clear all" and Brightness. A hint line says what the tool does. Pick returns to Brush
  after one use. Clear all can be undone from its toast.

### 5.4 Layers (`app-layers*`)
Dock, sheet. Row: "Layers", "The first one lies on top", then for the chosen layer Strength, its keys, "..." (Rename, Duplicate,
Save as a preset, Delete), and Add. Below: one card per layer, 6 columns, 112 high (102), picture, name, eye. From 7 layers on,
two rows of 8, 52 high (48): all 16 fit without scrolling. Chosen = `ink` fill. Hidden = picture at 30 %, crossed eye.

- Click chooses; a click on the chosen one, or "Edit layer", opens it in Customise.
- Drag: after 5 px the card follows the pointer, the others make room, the empty place shows a 2 px outline. The keyboard shows
  the new order while dragging.
- Add opens the picker. The new layer goes where `stack::insert_index` says: painted keys and typing effects on top, others on the
  first layer that lights every key. At 16 layers Add is disabled with the reason. The last layer can't be deleted.
- A layer hidden under a full one keeps today's hint (`stack::covered_by`), as its tooltip and accessible name: "Hidden under
  Candy wave".

### 5.5 Keys of a layer (`app-keys*`)
With all keys there is no ring. With a choice, chosen keys have a ring and the others dim. Click or drag on the stage; the first
key of a drag decides whether it adds or removes. Dock: "12 of 61 keys", one sentence, chips for All keys, Letters, Numbers, WASD,
Arrows, F keys, Modifiers (only sets the board has), Swap, None. Several lights under a space bar count as one key.

### 5.6 Effect picker (`app-picker*`)
Page. Head: back, "Choose an effect" or "Add a layer", "For Candy wave in Candy", segments Effects / Presets / Yours, search.
Filter row: chips by kind (All, Basics, Sky, Fire, Water, Shapes, Reacts to typing) and "In my colours", which draws every card in
the layer's colours; in the preset tabs, moods and "Take the colours only".

Cards in 5 columns under a heading per kind; an effect that reacts to typing appears in its kind and in the last group. Search
looks at name, description and kind. Choosing returns to Customise, with a toast to undo it. Keys, strength, brightness and
visibility of the layer stay. The layer takes the name of the preset, or loses the name an effect gave it; a name the user typed
stays (as `LIGHTING.md` 4.2). It holds 20 or 60 effects without a change: kinds with no effects have no chip and no heading.

### 5.7 Presets (`app-presets*`)
Page. Head: segments Built in / Yours / Online, search, filter menu (Everything, Whole looks, Single effects; Only what fits my
keyboard), import. Filter row: mood chips (All, Calm, Warm, Cool, Colourful, Reacts to typing) and the count. Large cards: name,
one line, **Use**. The line says, first match: "Needs led-setter 0.4 or newer" (Use disabled), "On your keyboard" (button becomes
Customise), "7 keys need a place", description or author. Badge "In My looks" when saved. Online: nothing is loaded before "Show
online presets" is pressed. Then loading cards with Stop, or the last list with a band "Can't reach GitHub. ..." and Try again.
Consent, cache and download rules stay as in `PRESETS.md`.

### 5.8 One preset (`app-preset-*`) and Choose keys (`app-match*`)
The stage shows the preset; **the real keyboard changes only with Use**. Head: back, name, description; "..." (Add as a layer,
Choose keys, Export, and for own ones Rename, Delete), Save to My looks, **Use**. Dock, plain: four facts (effect or layers,
colours, your keyboard, made by), then tags that lead to the list, and previous / next.

A preset with painted keys the keyboard lacks has **Choose keys** as its main button: the stage shows the result on your board;
the dock a small picture "As it was made", the missing keys as chips with their colour and where they went. Choose a chip, click a
key. "Place them for me", "Leave out F6", "Leave out the rest", "Start over". Use is always possible; keys without a place are
left out. Rules and limits of the mapping stay as in `PRESETS.md`.

### 5.9 My looks (`app-looks*`)
Page of large cards. Line: "On your keyboard", "Changes not saved", or the number of layers. Button Use or Customise, "..." as in
Lighting. Head: Import, **New look** (asks a name, starts as one warm colour, opens Customise). A file that can't be read shows a
band with its name and what may be wrong.

### 5.10 Keyboard setup (`app-keyboard*`, `app-check*`, `app-switch-keys*`, `app-calibrate*`)
Opened from the keyboard name in the bar, whose menu also switches between keyboards. Dock, sheet, three columns:

| Column | Shows | Actions |
|---|---|---|
| Layout | ANSI / ISO / split; "Reported by the keyboard" or "Checked by you" | Check it, Change |
| Switches | name; "Measured", "Measured by one person", "Not measured yet", or "Colours are sent as they are" | Change, Make white look white |
| Driver | version and state | Install, Update or Remove |

- **Layout check**: stage dark, one key lit; "Press the lit key", steps 1 to 3, Skip this key, Choose myself. Ends with the result
  and "Use this layout", or "No layout fits".
- **Switches**: a dialog with search and groups (Yours, then by maker). "Some keys differ" goes to the stage: choose keys, then
  their switch.
- **Calibration**: "Which block is plain white?", three rounds with nine blocks on the keyboard, the stage and as buttons 74 high
  in the dock; None look white, Back a round, Adjust by hand. Fine-tune: Cool to warm, Green to pink, name, author, Export, Save.
  Method and numbers stay as in `SWITCHES.md`.
- **Driver**: the install dialog shows name, version, size, host, licence, source link and folder, and "Nothing is downloaded
  until you choose Install." Progress has Stop. An update keeps the old version until the new one works.

### 5.11 Settings and About (`app-settings*`, `app-about*`)
One list, at most 720 wide, rows 60 high with a line of help each. App: Theme, Start with Windows, When led-setter closes
(Keyboard's own light / Last colours). Light: Brightness of everything, Smoothness (15 / 30 / 60), Rest while you are away.
Driver: Look for driver updates. Help: Log detail, Data folder, Reset settings. Changes apply at once. About: version, licence,
typeface, source code, licences of others.

## 6. Words

| Idea | Word | Not |
|---|---|---|
| Lighting the user owns | **look**, "My looks" | profile, scene, theme |
| Ready-made lighting | **preset** | template, look |
| Part of a look | **layer** | |
| What a layer does | **effect** | scene, animation, mode |
| Put it on the keyboard | **Use** | apply, activate, try |
| Keep edits / drop them | **Save** / **Undo changes** | apply / revert, discard |
| Change a look | **Customise** | edit, configure |
| Opacity of a layer | **Strength** | opacity |
| SDK | **driver** ("Wooting RGB SDK" as its name) | support, provider |
| Mask | **keys** of a layer | mask |

Effect names: Still, Painted keys, Breathing, Wave, Colour cycle, Ripple, Key fade; the rest by their own name. British spelling.
Sentence case. No exclamation marks, no "successfully". Errors say what happened, then what to do. Code, files and the protocol
keep `Profile`, `opacity`, `mask`: only the words on screen change.

## 7. Keyboard, focus, accessibility

| Keys | Where | Does |
|---|---|---|
| Tab | everywhere | bar, head, dock: the order of the picture. A row of cards, chips or segments is one stop |
| Arrows | cards, layers, segments, menus | move; in the shade field and hue slider they change the colour |
| Enter, Space | card, button | use it |
| Ctrl+S | everywhere | Save, or keep the preset in use |
| Esc | everywhere | one step back: menu, dialog, open colour, then the screen's parent |
| Alt+arrows, Delete | a layer | move it, delete it |
| Arrows, Space | the stage, when it chooses or paints keys | move between keys, apply the tool |
| Letters | stage screens | typing plays on the picture, unless a text field has the focus |

- A new screen puts the focus on its main content (chosen card, first swatch, chosen layer, search), with a ring only when keys
  were used. After a delete the next item has it; after a dialog the opener.
- Roles: `radio-group` and `radio-button` for card groups, chips and segments; `switch`, `slider` with its value as words; the
  stage as a named group with one item per key. Toast and counts are polite live regions, errors assertive.
- Contrast: text at least 4.5:1 on every surface and over every light. Measured in the mockup over all presets: text 4.82, legends
  4.53 at the lowest.
- Targets at least 28 high, except the eye of a compact layer card (22x20), which its menu and keys also reach. Names cut with
  dots have a tooltip.

## 8. Redraw budget

Times from the spike: 1100x700 at 1.0 / 1920x1080 at 1.5. Shares of a core are computed from them, to be measured in part Z.

| Screen | Moves | Budget |
|---|---|---|
| Lighting | stage 30 fps; strip still, the card under the pointer 30 fps | 2.3 / 3.7 ms a tick, 7 / 11 % |
| Customise, Layers | stage 30 fps; effect picture and layer pictures 12 fps | 3 / 6 ms a tick |
| Picker, Presets, My looks | visible cards 12 fps, spread over the ticks; hovered one 30 | at most 4 ms a tick; above it cards get fewer frames, down to 5 fps |
| Keyboard setup, preset | stage 30 fps, or still when unlit | 2 / 3.1 ms |
| Settings, About, any still look | nothing | 0 |

One 33 ms timer for everything, off when nothing moves, the window is hidden or minimised, "reduce motion" is on, or the picture
is paused. Light map 100x64 at half size, dithered. No Slint gradient on dark surfaces, no shadow over moving pictures, no opacity
on groups. A dialog over the stage pauses it. Exe limit 26,214,400 bytes.

## 9. What this replaces

- `UX.md`: 2.1 and 2.3 to 2.8, 3, 4 (looks of it), 5, 6, 7 and 8. **2.2 stays** (where a new layer goes, D1).
- `LIGHTING.md`: 2, 3, 5 to 9. **4 stays** (layer presets), without the menu in the inspector: those presets are in the picker's
  tabs. "Only effects of the same kind" no longer applies there.
- Out: nav rail, Devices screen, side panel, inspector, stage toolbar, gallery dialog, the "unsaved changes" prompt, profile
  switcher, Apply live as a visible switch, azure accent, 1 px borders, Ctrl+L.

## 10. Build plan

Order: **F1 and F2 at the same time, then A to E at the same time** (with three or four sessions: B, D, E and A first, C as soon
as one is free), then Z. Each part works on its own branch and worktree from the merged foundation. `draw/` and `ui/board.slint`
belong to the drawing session (branch `v3`), which merges before F1 starts; the chosen effects (branch `fx`) merge before C.

**Why parts do not collide.** F1 gives every part a folder in `ui/`, a global of its own instead of rows in `Model`, a file in
`src/app/`, a sub-struct in `State`, and a module in one test program, each already declared and wired. Until a part is built its
`view.slint` shows the old screen, so the app works after every merge. A part never edits `main.slint`, `app/mod.rs`, `ui/shell/`,
`ui/parts/` or another part's folder; if it needs a change there it says so in its report.

### F1. Shell, tokens, shared widgets
| | |
|---|---|
| UI | `ui/tokens.slint` (values of section 2); `ui/parts/` (button, segments, chip, switch, slider, field, card, menu, dialog, toast, band, empty, icon: one file each); `ui/shell/` (bar, head, dock, stage, page, dialog slot); `ui/main.slint` rewritten; stubs `ui/<area>/{view,dialogs,state}.slint` for lighting, looks, settings, customise, keys, layers, picker, presets, preset, match, keyboard |
| Rust | `app/mod.rs` (State split, `Tag` complete, screens and Esc order); new `app/shell.rs`, `app/stage.rs` (one `draw::Board`; per screen which layers, marks and who gets the pointer), `app/covers.rs` (one timer, visible cards, budget of section 8), `app/edit.rs` (`with_draft`, `edited`). Moves without a change of behaviour: `layers.rs` to `customise.rs` + `layers.rs`, `lighting.rs` to `stage.rs` + `paint.rs`, `profiles.rs` to `looks.rs` |
| Tests | `tests/ui/main.rs` + `support.rs` + one module per part; the tests of `shots.rs`, `calibrate_shots.rs`, `sdk_shots.rs`, `switch_shots.rs` move into the module of their part |
| Look | sections 2, 3, 4 |
| Logic | navigation, focus, toast queue, stage size, timer; last step, after F2 is merged: `app/looks.rs` uses `look::Session` |
| Check | a sheet of all widgets in all states, both themes, against the mockup; unit px of section 3 for three boards and two sizes; timer off when nothing moves; old tests pass, except those of the old frame |

### F2. Looks, drafts, lists (no UI)
| | |
|---|---|
| Files | new `src/look/`: `session.rs`, `drafts.rs`, `in_use.rs`; new `src/effect_list.rs` (id, name, sentence, kind, typing); new `src/preset_list.rs` (the 12 of the strip, search, moods, fits) |
| Logic | **All of 5.2.** Drafts: one file per look in `drafts/` of the data folder, written atomically, restored with `SetActiveProfile` then `PreviewProfile`, removed with Save, Undo or the look. **Preset in use**: a normal profile made from the preset and activated; the GUI remembers its id in `in-use.json`, leaves it out of My looks, and deletes it when another card is used. If that file is lost it simply shows up as a look, so nothing is lost. First run: the daemon's untouched "Default" counts as in use |
| Not changed | the protocol, the daemon, the profile format |
| Check | tests with a fake daemon: switch away and back with edits; preset, then another, leaves no profile behind; first edit keeps it; a draft whose look was deleted; a broken draft file; a failed write keeps the draft in memory and says so; the reply order of quick clicks; every effect has a row in the list |

### Screen parts
| Part | UI folders | Rust (`src/app/`) | Look | Logic | Check (besides shots) |
|---|---|---|---|---|---|
| **A** Lighting, My looks, Settings | `lighting`, `looks`, `settings` | `lighting.rs`, `looks.rs`, `settings.rs` | 5.1, 5.9, 5.11 | strip rows, sub-line, head states, first run, trouble; rename, copy, delete with undo, import, export | table of head states; 1, 4 and 100 looks; a click in the strip with edits |
| **B** Customise, Keys | `customise`, `keys` | `customise.rs`, `paint.rs`, `keys.rs` (new), `color_list.rs`, `picker.rs` in `src/` | 5.3, 5.5 | colour editor, ready-made colours, sliders, tools, key sets | 1, 2, 8, 9 and 16 colours fit at 900x600 on three boards; space bar is one key; each tool |
| **C** Layers, effect picker | `layers`, `picker` | `layers.rs`, `effects.rs` (new), `layer_presets.rs` | 5.4, 5.6 | drag, move, eye, strength, add; search, kinds, "In my colours", colours only, save as a preset (its dialog; B opens it) | 1, 6, 7 and 16 layers; 20 and 60 effects; what a chosen effect keeps |
| **D** Presets | `presets`, `preset`, `match` | `presets.rs` (split: `presets/list.rs`, `presets/detail.rs`), `online.rs`, `mapping.rs` + `mapping/` | 5.7, 5.8 | sources, moods, filter, online states, use, keep, Choose keys | 60 and 160 presets; each online state; no request before consent; mapping tests |
| **E** Keyboard setup | `keyboard` | `devices.rs`, `check.rs`, `switches.rs`, `calibrate.rs`, `sdk.rs` | 5.10 | keyboard menu, layout check, switch list, some keys, calibration rounds, driver flow | the old check, switch, calibration and SDK tests in the new screens |

Each part: `cargo test -p gui --test ui <part>` while working; at the end once the checks of `ci.yml` (format, clippy, all tests).
Shots of its screens at 1100x700 and 900x600, dark and light, are looked at beside the mockup's. Independent runs start together,
each in its own worktree.

### Z. Finish
Delete the old files (`theme.slint`, `widgets.slint`, `nav.slint`, `stage.slint`, `inspector.slint`, `gallery.slint`,
`preset-menu.slint`, `profiles.slint`, `devices.slint`, `thumbs.rs`, `anim.rs` and what nothing uses); update `UX.md`,
`LIGHTING.md`, `PRESETS.md`, `SWITCHES.md`, `ARCHITECTURE.md`, `README.md` and the site's pictures; words in the tray and
installer. Check: walk through every screen by keys only; contrast over the light with all presets; the budget of section 8 with
`v3_budget`; exe size; one look at the real window with the owner.

## 11. Confirmed by the owner (2026-12-22)

1. A click on a preset puts it on the keyboard and leaves it there; it joins My looks with "Save to My looks" or the first edit.
2. Unsaved edits stay with their look and nothing asks; while the window is closed the keyboard shows the saved look.
3. The word "look" replaces "profile" on screen, and spelling is British.
4. The strip shows 12 chosen presets; which ones follows from the choice of presets.
