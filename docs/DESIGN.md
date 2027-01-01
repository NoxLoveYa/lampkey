# Design of the desktop app (v3)

The binding design of Lampkey's window: what it looks like, how it behaves, and how to build it. Where any other file
differs from this one, this file wins.

Sizes are logical px. The smallest window is 900x600. "Narrow" is a window up to 1000 wide, "low" one up to
640 high; both apply at 900x600. Renderer limits: [ARCHITECTURE.md](ARCHITECTURE.md) §4. The drawn keyboard, its light and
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
| `lifted` / `lifted-2` | `#3a3733` / `#484540` | `#ffffff` / `#f4f1ec` | card that lies on `tone` / under the pointer |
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

**App icon.** A key in `ink` on two layers of light, rose `#ff4d6a` over amber `#ffb52e`, whose glow is gone before the edge of a
warm black tile: the neutral control, the lit keyboard and the layers of a look in one sign. `scripts/make-icon.ps1` draws each
frame of `app/assets/icon.ico` by itself, 16 to 256 px, in whole pixels: up to 24 px flat, from 32 px with the shading of the
drawn caps. The exe, the tray and the setup window take it from there. `site/favicon.svg` and the symbol `mark` in
`site/template.html` are the same key, drawn by hand without the shading: they change together. No text, no other colours.

The tokens are `native-ui-kit`'s; `crates/gui/ui/tokens.slint` adds the one size only Lampkey has. `draw/material.rs` holds the
colours the drawn keyboard shares with them.

## 3. Frame

| Part | 1100x700 | 900x600 | Content |
|---|---|---|---|
| Bar | 52 | 52 | word mark, nav (Lighting, Presets, My looks), right: keyboard name with menu, settings, window buttons 44 wide |
| Keyboard name in the bar | | while the keyboard tells its profile: "name · profile", cut with dots; behind it a "Tachyon" pill (24 high, r 8, `tone`) while the profile has that mode saved as on, with the tooltip "Tachyon is on in this profile, as saved in Wootility". The tooltip of the button and a row of the menu have the profile and what it has saved as on ("Saved in Wootility: …"); picking the row shows the message again. Before the name, while the saved profile leaves less than the full light and the light is not switched off: a bulb (32 square, `ink`, no colour of its own), with a note under it that wraps (300 wide, `ink`): "This profile leaves 70% of the light, as saved in Wootility. You can raise its brightness there.", with Tachyon on also "With Tachyon on, you may have to unlock it first." The note takes no focus and blocks nothing. It shows at once under the pointer and while the keyboard is on the bulb, and a press or Enter holds it until Esc, a press elsewhere, the focus moving on, or another board or profile. The percent is also in the message and the row, as "Light 70%". Bulb and words go when the profile can no longer be told |
| Head | 80 (96 on pages) | 64 (80) | h1 + sub-line left, actions right |
| Stage | what is left: 372 high | 312 high | keyboard, centred |
| Dock | 196, padding 20 | 172, padding 14 | the only part that differs per screen |

- **Stage screens**: Lighting, Customise, Layers, Keys, opened preset, Choose keys, Share, Keyboard setup and its tools. **Pages** (head,
  optional filter row, scrolling content): effect picker, Presets, My looks, Settings, About.
- **Size of the keyboard**: `unit = floor(min(cap, (w - 2 side) / (cols + 0.68), (stage height - 20) / (rows + 0.86)))`, `side` 28
  (narrow 24), `cap` 60 (84 above 760 high). This gives px per key: 60HE+ 60 / 49, 80HE 49 / 41, Two HE 45 / 36. A large board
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
| Large card | My looks 3 columns, 172 high (142), r 18; Presets 4 columns (5.7); name, one line, one button | the picture opens it, the button uses it |
| Menu | 224 to 330 wide (464 with large pictures), rows 38, r 14, pad 6 | icon or picture, text, optional second line 13; check on the chosen row; 6 px gap instead of a line; keys that do the same at the right in `soft` |
| Dialog | 400 or 500 wide, pad 24, r 18, on `veil` | h2, text, content, buttons right: Cancel then main. Enter = main, Esc = cancel, focus returns to the opener |
| Toast | 42 high, r 14, `ink` fill, 10 above the dock (24 from the bottom on pages) | one at a time; 5 s, 8 s with a button. An error about lost or unwritten work stays, behind newer messages, until **Close**. Clicks pass through except on its button |
| Profile message | a toast with a second line (13); above a toast that is there | "Profile: name" and what the profile has saved as on; 5 s. It goes when the profile can no longer be told, and with another keyboard, a minimised window, a dialog, the layout check and the calibration |
| Band | 48 high, r 12, `tone`, above page content | icon, sentence, one action. For offline, loading, a file that could not be read |
| Empty state | centred h2, sentence, one or two buttons | |

**The menu of a card.** A right click on the card of a layer, a look or a preset, on its words or its button, opens the Menu with
a corner at the pointer; the Menu key and Shift+F10 open it on the card with the focus. It has all a card can do: what a click or
its button does first, Delete last. It never chooses the card, changes the keyboard or starts a drag by itself, and a right press
during a drag means nothing. While it is open the card keeps its hover and its ring. A click beside it, Esc, the wheel, another
screen, or the end of the card closes it; a right click on another card opens that one's. Cards of the effect picker and colours
have none: a click does it all, or opens the editor that does.

**Roles.** Every layer has one role, said with the same word and mark on every screen: **Base** (solid tile; lights the whole
keyboard), **Animated** (two waves; moves over the base), **Reactive** (a key with rays; answers to typing), **Painted** (brush;
keys coloured by hand), always in this order, from the ground up. An effect has the role `EffectKind::role()`. In a look its
place counts too: only the lowest layer can be the base. A base effect that lies higher is Animated, or **Colour** (a drop)
when it stands still. Words, marks and places come from `src/roles.rs` and `parts/role.slint`. A mark is `soft` and never
coloured; where it stands alone, the tooltip or the accessible name has the word.

**Pictures.** The card of a look or a preset always shows the whole board. Only cards of the picker come close, for effects of
single keys (`effect_list::card`). A layer that lies on a base has a dim ground
under it in its picture. One that answers to typing shows keys being pressed, slowed down so that an answer is always in
sight; the real keyboard is not read. A still picture of a pulsing effect uses the brightest of a few sampled moments, so no
card is black. A picture is made when it scrolls into view; until then the card is `sheet`.

**Legends** on lit keys are pure black or white, whichever has more contrast on the cap (at least 4.5:1 on any colour).

## 5. Screens

### 5.1 Lighting (`app-lighting*`)
Head: name of the look with a menu (Rename, Duplicate, Share, Save as a preset, Export, Delete). Right: pause, and **Customise** as the
main button. Sub-line, first match wins: trouble with its one action; for a preset "It stays on your keyboard.
Save it to keep it in My looks."; "Changed, not saved yet";
the description; else the names of the first three layers.

| State | Head actions |
|---|---|
| saved look | pause, **Customise** |
| edited look | pause, Undo changes, **Save**, Customise |
| preset in use | pause, Save to My looks, **Customise** |

Dock: the strip. "My looks", then "Presets" (the preset in use if it is not listed, 12 chosen ones, and a card "All N presets").
It scrolls sideways: wheel, two arrow buttons at the right, arrow keys. My looks are in the order of the daemon (by name). The
scroll position is kept; the chosen card is brought into view. A look with edits says "Not saved" beside its name. Right click on a
look: Use (not on the one in use), Customise, then the rows of the head's menu. On a preset: as in 5.7. "All N presets" has no menu.
The cards have no marks: the page of a preset names its roles.

First run: the same screen with h1 "Pick a look", "Click a picture below. Your keyboard changes right away.", and only presets in
the strip. No wizard. With no keyboard, a device error, no driver or the light switched off, the stage is unlit, the sub-line says it
and offers the one action. Everything else keeps working; edits apply when a keyboard is back.

| Trouble | Line | Action |
|---|---|---|
| none Lampkey can light | "No Wooting keyboard found. Lampkey can't light other keyboards yet." | Tell us which one you have (a narrow window: Tell us which one): the form on GitHub |
| a known one is unplugged | "Your keyboard is unplugged. Plug it in and this look lights it." | Keyboard setup |
| no driver | "This keyboard needs a driver before Lampkey can light it." | Install driver |
| an error | what the driver says | Try again |
| the light is switched off | "The light is off." | Turn the light on |

The sentences with a brand in them are in `gui::devices::brand`, nowhere else.

**The light is off** (switched off in the tray): every screen says it in the bar, "Wooting 60HE · light off" with the crossed bulb, and
the first row of that menu is "Turn the light on". Using or changing a look leaves it off; the message is then "Candy is your look
now. The light is off." No profile key blinks, and the bulb of a dimmed profile is not shown: it is back with the light.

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
| Effect | its moving picture 82 high (72), a row with the effect's name and under it the role (opens the picker), a row "Layers 3" |
| Colours | swatches 52 high (46) sharing the width, "+" to add one between; above 8 colours two rows of 8; at most 16. Below: "Ready-made colours", six blends and "More" (8, by name) that change the colours only |
| Motion | Speed 0.1x to 4.0x, Direction (four arrows), Brightness, then "All keys" (opens Keys) and, for an effect with settings of its own, **More settings**. Only rows the effect has |

- **A swatch opens the colour editor in the same column**: swatches shrink to 32 with a bar under the open one; below a shade
  field, hue slider, code field, remove and Close. It replaces the ready-made row, so nothing moves elsewhere.
- An effect without colours says "This effect has no colours to choose."
- **More settings opens the effect's own settings over Colours and Motion**: a head of 36 with "Settings of Tide", Reset all and
  Close, then up to six rows of 36 in two columns (at most 440 wide, gap 24), so that a linked pair stands side by side. A row is
  name 128 (116), slider or segments, value 64, and 28 kept for the icon button that sets a changed one back ("Back to 88%").
  Reset all is disabled without a change and has Undo in its toast. Labels are at most 16 characters. The rows come from what the
  effect declares ([EFFECT-SETTINGS.md](EFFECT-SETTINGS.md)). An open colour waits under the panel; another layer or screen closes it.
- **Painted keys**: the colour editor is always open, and Motion becomes five labelled tools (Brush, Select, Pick, Fill, Erase, 54
  high) with the count of painted keys, "Clear all" and Brightness. A hint line says what the tool does. Pick returns to Brush
  after one use. Clear all can be undone from its toast.

### 5.4 Layers (`app-layers*`)
Head: pause, "...", Edit layer, **Done** (to Lighting, as in Customise). Dock, sheet. Row: "Layers", "The first one lies on top", then for the chosen layer Strength, Mix, its keys, "..." (its menu),
and Add. The hint goes when long texts leave no room for all of it. Below: one card per
layer, top first, 6 columns, 110 high (100): picture, name, role, eye. 7 and 8 stand in one row of 8; from 9 on two rows of
8, 52 high (46), with the mark of the role alone in a corner of the picture: all 16 fit without scrolling. Chosen = `ink`
fill. Hidden = picture at 30 %, crossed eye.

- **The base is the ground**: a `tone` plate, 6 px larger than the pile, lies under all cards. The card of the base is one with
  it, those above are `lifted`. One layer alone has no plate.
- **No base** (the lowest layer is not a base effect): no plate, and after the last card an outlined place "No base yet, Add a
  base". It opens the picker on Base, and the new layer goes to the bottom. With 16 layers the hint of the row says "This look
  has no base".
- Click chooses; a click on the chosen one, or "Edit layer", opens it in Customise.
- The menu, the same with "..." for the chosen layer and with a right click for the one under the pointer: Edit layer, Change effect,
  Keys of this layer; Hide or Show, Rename, Duplicate, Save as a preset; Move up, Move down; Delete. What can't be done is disabled
  with the reason. Edit layer, Change effect and Keys choose the layer; the others leave the chosen one. A right click beside the
  cards offers "Add a layer".
- Drag: after 5 px the card follows the pointer, the others make room, the empty place shows a 2 px outline. The keyboard shows
  the new order while dragging.
- Add opens the picker on the first role the look has none of: Base, Animated, Reactive. The new layer goes where
  `stack::insert_index` says: under every layer whose role lies further up, a first base to the bottom. Dragging is free. At 16
  layers Add is disabled with the reason. The last layer can't be deleted.
- **Mix** says how the layer meets the ones below it: a menu of eight modes, each with a picture (80x30), its name and one line of
  help. The pictures are the user's own layers from the chosen one down, drawn by the real compositor when the menu opens, with the
  chosen layer at full strength. The names and lines are in `app/layers/mix.rs`.
- While a row is pointed at, or has the focus of the keyboard, the stage shows it. The draft and the keyboard change only on a
  choice, so closing the menu leaves nothing behind.
- With no visible layer below, Mix is disabled: "Nothing below to mix with". With one layer it is not there, like Strength.
- A card whose mode is not Blend says it in a corner of its picture; a low card has the sign of Mix there and the name in its
  tooltip. Not on the lowest visible layer, where a mode does nothing.

### 5.5 Keys of a layer (`app-keys*`)
With all keys there is no ring. With a choice, chosen keys have a ring and the others dim. Click or drag on the stage; the first
key of a drag decides whether it adds or removes. Dock: "12 of 61 keys", one sentence, chips for All keys, Letters, Numbers, WASD,
Arrows, F keys, Modifiers (only sets the board has), Swap, None. Several lights under a space bar count as one key.

### 5.6 Effect picker (`app-picker*`)
Page. Head: back, "Choose an effect" or "Add a layer", "For Candy wave in Candy", segments Effects / Presets / Yours, search.
Filter row: the four roles as chips with their marks, one open at a time, and "In my colours", which draws every card in the
layer's colours; in the preset tabs "Take the colours only", which needs no roles. Under the row one line says what the role
does.

Cards in 5 columns, each effect once. Changing a layer opens on the role of its effect, with that one chosen; adding as in
5.4. Search looks at name, description and words like "fire", through all roles, with a heading per role. Presets offers
built-in and downloaded presets of one layer, and the layers above the base out of larger ones; Yours the same of your own.
Of a shared preset, a layer that is off or at zero brightness or strength is not offered, here or to "Add as a layer". Equal
ones appear once. A role with nothing says "No painted presets yet" and offers "Show effects". Choosing returns to
Customise, with a toast to undo it. Keys, strength, mix, brightness and visibility of the layer stay. The layer takes the
name of the preset, or loses the name an effect gave it; a name the user typed stays.

### 5.7 Presets (`app-presets*`)
Page: **one wall** of everybody's presets, the same card for all. Head: segments All / Lampkey / Shared / Yours, search (name,
description, tags, author, effects), Import (its icon alone). Filter row: All, Still, Moves, Reacts to typing; nine colours as dots
(one at a time, again to let go); "Fits my 60HE+" (every painted key has a place; a name over 10 letters: "Fits my keyboard");
the count; the order: **New first**, By name, Lampkey first. All of it combines, and the count is that of the wall. The page is
kept as it was, with its place. A built-in preset that is in the online list too is there once. Lampkey's are the ones that come
with the app, whatever author a shared preset names. "Fits" places the keys over several frames: with many presets the wall fills
from the top.

- **Card**: 4 columns (more from 1100 wide on), the whole keyboard, name 16, one line, one button. About 12 are in view.
- **The line**, first match: "On your keyboard" (ring, button Customise), "Damaged. Try again later", "Needs Lampkey 1.4" (button
  Update, to the download page), "Getting it, 60%", "Needs a connection" (Use off), "13 keys don't fit", "In My looks", "No base. It
  lies on your look", else "by mika", with "New" before it for 14 days after it was shared.
- **A colour** counts when a fifth of the lit part of the preset has it (`src/hue.rs`).
- **Right click**: Use or Customise, See it (its page), Save to My looks; Add as a layer (presets of one layer), Export; of own
  ones Share, Rename, Delete. A file that can't be read has Delete only.
- After Use the message "Candy is on your keyboard" has **Undo**: it brings back what was there before, a look with its unsaved
  changes or a preset. It is left out when that is gone.
- **Text of strangers** is plain text, cut with dots, never a link.

**Going online is asked once**, in a band over the wall: "Show presets that other people shared?", what comes from where and
what GitHub sees, "No thanks" and "Show them". The answer is kept, and changed in Settings, Online. After a no the question is
gone; the segment Shared still offers "Show them". Without a yes nothing shared is listed, opened or offered as an effect, also
not what was downloaded before; what the person used or saved stays theirs. Rules and moments of the network: `PRESETS.md` 3.

| State | What it shows |
|---|---|
| no answer, or no | the wall without shared ones; Shared: what it would get, and Show them |
| the first list is coming | a band with Stop; Shared: the shapes of cards |
| no connection, with a list | the wall, and a band "Can't reach GitHub. These are the presets from your last visit, 2 days ago." with Try again |
| no connection, no list | the wall and a band; Shared: "Can't reach GitHub" |
| a list that can't be read | the last good one with a band, or the same as above |
| nobody shared one | "Nobody has shared one yet": Show Lampkey's, Share a look |
| nothing matches | what it looked for in words, Clear the search, Show all presets |

### 5.8 One preset (`app-preset-*`) and Choose keys (`app-match*`)
The stage shows the preset. Head: back, name, description; "..." (Add as a layer, Choose keys, Export, and for own ones Share,
Rename, Delete), Save to My looks, **Use**. Dock, plain: four facts (the roles over the names of the layers, colours, your
keyboard, made by), then a row: the switch, up to three tags or a sentence, "2 of 83" and previous / next, which go through the
wall as it is filtered. The name of who made it leads to all of that person's presets, a tag to all with it.

**Show it on my keyboard** (a switch, off at each visit) puts the preset on the real keyboard for as long as the page is open.
The look in use, its unsaved changes and its file stay as they are, and come back when the page closes, the window closes or
crashes, the switch goes off, or the light or keyboard goes. Use ends it by putting the preset there for good; another look, from
the tray for example, ends it too. With previous / next the next one shows. The row says "Gaming comes back when you leave this
page." It is off, with the reason in its tooltip, without a keyboard, with the light off, and for a file that can't be had now.
Code: `look/session/trying.rs`, a `PreviewProfile` of the look in use, which the daemon never writes.

**Made with a newer Lampkey**: "Made with Lampkey 1.4. You have 1.2." and one button, Get Lampkey 1.4. No switch, no menu.

**A preset without a base** (only animated or reactive layers) says so. The stage shows the preset alone, over a dim
ground, and Use lays its layers on the look in use, with Undo in the toast.

A preset with painted keys the keyboard lacks says "13 keys don't fit" in the fact of your keyboard. The row says where it was
made and what is missing ("Made on a Two HE. Your 60HE+ has no F row and no arrows, so those stay unlit."; where that has no room,
"Made on a Two HE. 16 keys stay unlit here."), with "Place them". Use stays the main button. "Place them" opens Choose keys: the stage shows the result on your board;
the dock a small picture "As it was made", the missing keys as chips with their colour and where they went. Choose opens with
the suggested places already filled in. Choose a chip, click a key. "Place them for me", "Leave out F6", "Leave out the rest",
"Start over". "Leave out the rest" drops every key still without a place in one step. Use is always possible; keys without a
place stay in the preset and do not light on this keyboard. Rules and limits of the mapping stay as in `PRESETS.md`.

### 5.9 My looks (`app-looks*`)
Page of large cards. Line: "On your keyboard", "Changes not saved", or the number of layers. Button Use or Customise, "..." as in
Lighting; a right click has both. Head: Import (icon and word), **New look** (asks a name, starts as one warm colour, opens Customise). A file that can't be read shows a
band with its name and what may be wrong. Everywhere, Import is the arrow into the tray (`Icons.download`), Export the one out of it
(`Icons.upload`).

### 5.10 Keyboard setup (`app-keyboard*`, `app-check*`, `app-switch-keys*`, `app-calibrate*`)
Opened from the keyboard name in the bar, whose menu also switches between keyboards. Dock, sheet, three columns:

| Column | Shows | Actions |
|---|---|---|
| Layout | ANSI / ISO / split; "Reported by the keyboard" or "Checked by you" | Check it, Change |
| Switches | name; "Measured", "Measured by one person", "Not measured yet", or "Colours are sent as they are"; then "space bar left out", "1 key differs" | Change, Make white look white |
| Driver | version and state | Install, Update or Remove |

- **Layout check**: stage dark, one key lit; "Press the lit key", steps 1 to 3, Skip this key, Choose myself. Ends with the result
  and "Use this layout", or "No layout fits".
- **Switches**: a dialog with search and groups (Yours, then by maker). "Some keys differ" goes to the stage: choose keys, then
  their switch. A switch chosen for keys applies at once; the toast's Undo reverts it. That Undo, like the one of a calibration save, goes when the background app refuses the change or another switch is sent to the board.
- **Calibration**: "Which block is plain white?", three rounds with nine blocks on the keyboard, the stage and as buttons 74 high
  in the dock; None look white, Back a round, Adjust by hand. Method and numbers are in `SWITCHES.md`.
- **Fine-tune**: the colour wheel fills the height of the dock at the left (156, or 144 in a low window): white in the middle, a
  small ring at the start, a handle of 24 (28 in the hand) in the colour that is sent. Beside it two equal columns of three rows
  of 40: the colour in words with Reset, Cool to warm, Green to pink; and Leave out, Name, Author. Head: Back a round, Export, Save.
- **Leave keys out**: the same screen; the stage chooses keys, the dock keeps the wheel and shows the keys left out, a "Space
  bar" chip and None. Done, Esc or the arrow lead back to the colour. On the stage they are white, the others grey. The title of
  Fine-tune is then "Match the space bar" or "Match the plain white keys".
- **Driver**: the install dialog shows name, version, size, host, licence, source link and folder, and "Nothing is downloaded
  until you choose Install." Progress has Stop. An update keeps the old version until the new one works.

### 5.11 Settings and About (`app-settings*`, `app-about*`)
Two columns, one under the other in a narrow window; rows 60 high with a line of help each. Licences: names in H3, text in small, lines of 21; Page Up/Down moves by whole lines. App: Theme, Start with Windows, When Lampkey closes
(Keyboard's own light / Last colours). Light: Brightness of everything, Smoothness (15 / 30 / 60), Rest while you are away, Sleep mode
("Set times" works before it is turned on). Keys: Show the Fn layer, Show Caps Lock, Show locked keys, Show profile changes, one short line
each; what Lampkey reads for them and what they need is said once, in a note under the rows.
Lampkey: the version, with Update, its progress, Go back or Report a bug. Online: Shared presets (the answer of 5.7), Look for updates. Help: Log detail, Data folder, Reset settings. Changes apply at once. About: version, licence,
typeface, source code, licences of others.

### 5.12 Share (`app-share*`)
Stage screen, from the menu of a look or an own preset. The stage shows the light that will be shared, as it was when the page
opened, unsaved changes included. The line under the title says, before the button is pressed, that Continue sends this look
to GitHub, into a form that is filled in (GitHub has it as the page opens, before anything is submitted), and that it is public
once submitted, free to use, with the GitHub name; a narrow window says the same in fewer words. After that come the names of
the layers and of the keyboard that are in the file, as they are. More than two lines scroll, and the keyboard begins lower to
leave room for the second. A layer that gives no light (off, or at zero strength or brightness) is not sent: the stage, the names and the checks
leave it out, and the line says so before the names, only then ("Layers that give no light are left out."). Dock, sheet: Name, Your name (optional, kept for the next time), Tags,
Description (280), and the three steps that follow. **Continue on GitHub** opens the filled form in the browser. Lampkey
itself sends nothing: the browser does.

What the bot would refuse is said here first, next to its cause, and the button is off: a name that is taken (built in, or in the
list this computer has), the name Lampkey as author, a description that is too long, and in the line under the title a light
that is in Presets already, is too large, has painted keys without a keyboard, has no layer that gives any light (also a look at brightness 0), or has a layer or
keyboard name with a character nobody can see. Names that only look like a taken one are left to the bot. What nobody can see
(`text::is_unseen`) is taken out of the fields, so that they show what is shared.

Then **Finish on GitHub**: Open it again, **Done**, and what is left to do (tick the licence, press the button, the bot, a person).
A look too long for a link has the button **Copy and open GitHub**, and the line says so: the press puts it on the clipboard (not
before) and opens the form, and a band says to paste it, with Copy again; when the clipboard can't be had, the form does not open. Back and Esc lead to the words, once more to where it was opened. The words of the same look are kept until
Lampkey closes.

## 6. Words

| Idea | Word | Not |
|---|---|---|
| Lighting the user owns | **look**, "My looks" | profile, scene, theme |
| Ready-made lighting | **preset** | template, look |
| Part of a look | **layer** | |
| What a layer does | **effect** | scene, animation, mode |
| What a layer is in its look | **Base**, **Animated**, **Reactive**, **Painted**, **Colour** | background, overlay, type, category |
| Put it on the keyboard | **Use** | apply, activate, try |
| Try a preset on the keyboard | **Show it on my keyboard** | preview, test |
| Give a look to everyone | **Share** | publish, upload |
| Keep edits / drop them | **Save** / **Undo changes** | apply / revert, discard |
| Change a look | **Customise** | edit, configure |
| Opacity of a layer | **Strength** | opacity |
| How a layer meets the ones below | **Mix** | blend mode, compositing |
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
| Arrows; Shift + arrows, Page Up/Down | colour wheel | a small step; a large one. One Tab stop |
| Home | colour wheel | white, no correction |
| Enter, Space | card, button | use it |
| Ctrl+S | everywhere | Save, or keep the preset in use |
| Esc | everywhere | one step back: menu, dialog, settings of the effect, open colour, then the screen's parent |
| Alt+arrows, Delete | a layer | move it, delete it |
| Menu, Shift+F10 | the card of a layer, look or preset | its menu; the focus comes back to the card |
| Arrows, Space | the stage, when it chooses or paints keys | move between keys, apply the tool |
| F5 | Presets | get the shared list again, after a yes |
| Letters | stage screens | typing plays on the picture, unless a text field has the focus |

- A new screen puts the focus on its main content (chosen card, first swatch, chosen layer, search), with a ring only when keys
  were used. After a delete the next item has it; after a dialog the opener.
- The settings of an effect open on their first control and give the focus back to "More settings". A reset button goes after its
  use and leaves the focus on its control.
- Roles: `radio-group` and `radio-button` for card groups, chips and segments; `switch`, `slider` with its value as words; the
  stage as a named group with one item per key. Toast and counts are polite live regions, errors assertive.
- Contrast: text at least 4.5:1 on every surface and over every light. Measured in the mockup over all presets: text 4.82, legends
  4.53 at the lowest.
- Targets at least 28 high, except the eye of a narrow layer card (22x20), which its menu and keys also reach. Names cut with
  dots have a tooltip.

## 8. Redraw budget

Budgets for 1100x700 at 1.0 / 1920x1080 at 1.5. Shares of a core are computed from them, not measured.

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

The cards' painting stops at 2 ms a tick, half of the budget, because Slint's copy to the window costs about as much again. The
cards left over wait, never more than 200 ms. `gui` and `i-slint-core` are built at `opt-level = 3`: at `"s"` the large window is
over budget. The code generated from the `.slint` files is not (`crates/window`): it gains nothing from it.

Measured 2026-12-23, median / p95 ms a tick, the lowest of 6 runs each on 16 logical cores shared with other work
(`cargo test -p gui --release --test ui bench -- --ignored --nocapture`). On a loaded machine the p95 goes over the budget.
Presets in the large window is at the limit: it is over in this run and between 3.7 and 4.1 in others.

| Screen | 1100x700 | 1920x1080 at 1.5 |
|---|---|---|
| Lighting | 0.8 / 1.1 | 3.0 / 4.1 |
| Customise | 0.9 / 1.2 | 3.1 / 4.1 |
| Layers | 0.8 / 1.1 | 3.6 / 4.9 |
| Picker, base | 0.8 / 1.2 | 2.3 / 3.8 |
| Picker, animated | 0.7 / 0.9 | 1.9 / 2.8 |
| Picker, reactive | 0.9 / 1.3 | 3.4 / 5.0 |
| Presets | 1.5 / 2.2 | 4.4 / 6.1 |

The wall with 1000 shared presets beside the 217 built-in ones, measured 2026-12-30 on the laptop, ms a frame while the wheel turns
from the top to the bottom (`... --test ui wall_of_a_thousand -- --ignored --nocapture`). Only the rows near the view have cards and
pictures: 12 pictures in the small window, 35 in the large one.

| | median / p95 / max | memory: 217 presets, 1217, after scrolling all of it |
|---|---|---|
| 1100x700 | 1.0 / 2.9 / 4.5 | 18, 25, 29 MB |
| 1920x1080 at 1.5 | 4.9 / 8.0 / 11.3 | 50, 63, 87 MB (the test process, with a full-size buffer of its own) |

## 9. Removed from the old UI

The old lighting and UX docs are gone. Their text is in git history, and older UX text is in [UX-history.md](UX-history.md).

Out: nav rail, Devices screen, side panel, inspector, stage toolbar, gallery dialog, the "unsaved changes" prompt, profile switcher, Apply live as a visible switch, azure accent, 1 px borders, Ctrl+L.

## 10. Confirmed by the owner (2026-12-22)

1. A click on a preset puts it on the keyboard and leaves it there; it joins My looks with "Save to My looks" or the first edit.
2. Unsaved edits stay with their look and nothing asks; while the window is closed the keyboard shows the saved look.
3. The word "look" replaces "profile" on screen, and spelling is British.
4. The strip shows 12 chosen presets; which ones follows from the choice of presets.
