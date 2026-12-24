# Building a screen

How an area of the window fits into the shell. What it looks like is in `docs/DESIGN.md`; this says which names to use.
Two complete samples compile and are tested: `tests/ui/samples.slint` (a stage screen and a page) and
`tests/ui/sheet.slint` (every widget).

## Files of an area

| File | Holds |
|---|---|
| `ui/<area>/view.slint` | `<Area>Screen`, one component per screen, built when the screen opens and gone when it closes |
| `ui/<area>/dialogs.slint` | `<Area>Dialogs`, always there, over every screen |
| `ui/<area>/state.slint` | the global `<Area>Ui`: rows, texts, callbacks, and what must survive between visits (scroll place, search) |
| `src/app/<file>.rs` | the type of the area with its `Area` hooks, and its `<Area>State` in `State` |
| `tests/ui/<area>.rs` | its tests (`match` is `match_keys`) |

Rust files: lighting, looks, settings, customise, keys, layers and presets have their own name; picker is `effects.rs`, preset is
`PresetPage` in `presets.rs`, match is `mapping.rs`, keyboard is `devices.rs`. In `State` the fields are named like the areas,
except `settings_area`, `effects` (picker), `presets` (also preset) and `mapping` (match, while it is open).

The widgets, the window, the bar, the head, the dock and the tokens are `native-ui-kit`'s (`import { ... } from
"@nuk/nuk.slint";`, the tag in the root `Cargo.toml`). `ui/shell/` holds `Screen` and the global `Nav` (`Nav.go` changes the
screen), led-setter's bar and its screen with the keyboard; `ui/parts/` what the kit lacks.

An area does not edit `main.slint`, `app/mod.rs`, `app/area.rs`, `app/shell.rs`, `ui/shell/`, `ui/parts/` or another area. To
Rust go only the globals that `main.slint` exports, so keep to the one global. Its structs and enums are exported with it, all
into one name space: start their names with the area (`LooksCard`, not `Card`).

## View

`StageScreen` (keyboard in the middle) takes a `Head` and a `Dock`; `PageScreen` takes a `Head { page: true; }`, a `FilterRow` if
it has filters, and a `PageBody`. Children of both begin under the bar. Where a screen is used it gets
`height: root.height - self.y;` (`main.slint`; `KeyboardScreen` is no kit screen, so its views have the line): without it the screen has its new height one step after a resize.

- **First focus:** `entered => { ... }` on the screen. Not `init`: it runs too early and the focus is lost.
  Rows of chips and segments have `focus-chosen()`; cards take `called = i`.
- **On the keyboard:** `at-x(units)`, `at-y(units)`, `unit`, `stage-top`, `stage-height` place something over the board;
  `focus-stage()` gives it the keys.
- **`Head`:** `title`, or a title menu with `rows` and `picked(i)`; `back: true`; `sub` with `sub-icon`, `sub-strong`,
  `sub-leads` + `sub-clicked`, `sub-action` + `sub-action-clicked`. Its children are the actions at the right.
- **`Dock`:** `sheet: true` for settings, `bare: true` for the strip from edge to edge.
- **`PageBody`:** `most` limits the width; `content-y <=> <Area>Ui.<place>` keeps the place; `reveal(y, height)` on `arrived`.
- **Dialogs:** `Dialog { open: XUi.asking; ... accepted => { XUi.asking = false; ... } cancelled => { XUi.asking = false; } }`.
  The owner closes it. The stage and the covers rest meanwhile. The focus goes to the main button, or to Cancel when that one
  is missing or disabled; a dialog with steps calls `focus-button()` at each. `own-focus: true` with a
  `Field { first: true; }` inside. `far` is a third, quiet button at the left.
- **Message:** the kit's window shows it (`app.toast`). Its button is the next Tab stop after the screen, before the bar.

## Widgets (the kit's, `@nuk/nuk.slint`)

Owners keep `current`, `checked`, `on-now` and `value` bound to their state and change the state in the callback.

| Widget | Notes |
|---|---|
| `Button` | `kind`: `plain`, `main` (one per screen), `quiet`; `small`, `icon`; an icon alone needs a `tip`. A `quiet` one at the edge of a column stands 10 px further out, so that its text is on the edge |
| `MenuButton`, `Menu` | `rows: [MenuRow]`, `picked(i)`, `opening()` to fill the rows. For larger pictures `picture-width`, `picture-height` and `most` (the widest); `start` is the row with the first focus; `pointed(i)` to show what a row would do, -1 when it closes. `keys` of a row is only shown |
| `Segments`, `Chips`, `ToggleChips` | one of a few; one filter; sets that can be on together |
| `Switch`, `Slider`, `SliderRow`, `Field`, `Search` | |
| `Card`, `LargeCard` | pictures of lighting, see Covers; `called <=> root.called` for the arrows, `LargeCard` also `stop <=> root.stop` |
| `CardMenu` | the menu of a card, one for the window (the kit's `AppWindow`). Every `GroupCard` asks for it on a right click with its `group` and `index`; `src/app/card_menu.rs` says which groups have one and fills it from the area's own list. `has-menu: false` for a card that is none of its group; `MenuArea` for a part of the screen that is no control |
| `CardGrid` | `LargeCard`s in columns; only the rows near the view exist. led-setter's own, `ui/parts/grid.slint` |
| `RoleMark`, `RoleArt` | the marks of the roles of a layer, `ui/parts/role.slint`; `RoleArt.marks(...)` and `choices(...)` give their pictures to the kit's `MarkRow`, `Card`, `Chips` |
| `Picture` | the picture alone; `corners` is the colour it lies on when that is not the page |
| `Band`, `Empty`, `ScrollArea`, `Icon` | |
| `Words`, `Soft`, `Label`, `H1`, `H2`, `GroupTitle`, `H3` | text; no other sizes |

`on: Ground.sheet` (or `pop`) tells a widget what it lies on. Colours, sizes and times come from `Tokens`; `Tokens.low` and
`Tokens.narrow` are the small window (`Sizes` of `ui/tokens.slint` has the one size the kit lacks). Every `animate` takes `Tokens.dur-fast` or `Tokens.dur`: they are 0 with "reduce motion".

Slint traps: `opacity` works per item, not per group; an element with a fixed size and no `x`/`y` outside a layout is centred;
images are not smoothed, so draw them at their size in physical pixels.

## Rust (`src/app/`)

Hooks of `Area`, all optional: `wire`, `opened`, `closed`, `escape` (true: something of the area closed first), `parent`,
`stage`, `stage_input`, `draft_changed`, `profiles_changed`, `layout_changed`, `devices_changed`, `settings_changed`, `replied`.

| To | Call |
|---|---|
| answer a callback | `on!(app, ui, on_picked, \|a, i\| a.picked(i));` in `wire` |
| change the screen | `app.go(Screen::Keys)`, `app.back()` |
| say something | `app.toast("Copied")`, `app.show_error("...")` |
| offer Undo | `app.toast_with("Deleted Work", "Undo", move \|app\| ...)`; for an edit of the draft call `edited` first, then `app.toast_undo_edit("Removed a colour", ...)`: the next edit ends it. For a switch change `app.toast_undo_switch(device, ...)` after the send: a refused or newer switch of that board ends it |
| edit the draft | `app.with_draft(\|d\| ...)` then `app.edited(true)`; `false` while a slider is dragged |
| ask the daemon | `app.send(request, Tag::Ask(Screen::Keys, id))`; the answer or its error comes to `replied` |

**Stage.** `Area::stage` returns a `StageView`: `source` (`Live`, `Layers`, `Colors`, `Off`), `selected` (ringed), `bright` (the others
are dimmed), `interactive`, `paused`, `name`. Call `app.refresh_stage()` when the answer changed. An interactive one sends
`StageInput` (`Down`, `Move`, `Up`, `Leave`, `Cursor`, `Act`) to `stage_input`. Nothing else draws the keyboard.

**Covers.** Give cards their `group: "x"` (the names are in `src/app/covers.rs`), `index`, `count` and `picture: XUi.covers[i]`. In `wire`:
`ui.set_covers(app.cover_pictures(CoverGroup::X))`; whenever the list changes:
`app.set_covers(CoverGroup::X, vec![CoverSpec { layout, art, framing }])`, in the order of the cards. Only cards in view are
drawn, within the budget of section 8 of the design.

**Rows.** Fill a model that a list shows with `sync_model(&model, rows)`: it keeps the rows that stay, so the card with the
focus keeps it. A new model builds every card again and the focus is lost.

**Timer.** `motion.rs` has the only timer that repeats, for stage and covers. Do not start another; it stops when nothing moves.

## Looks (`src/app/looks.rs`)

`look::Session` owns looks, unsaved changes and the preset in use. A screen calls `App`; never send a profile request
itself. Each call takes effect at once, says its own toasts and errors, and the areas hear of it in `draft_changed` and
`profiles_changed`.

| To | Call |
|---|---|
| use a look, a preset | `use_look(&id)`, `use_preset(key, &preset)` (keys are placed on the keyboard shown) |
| keep the preset in use | `keep_preset()` |
| Ctrl+S, Undo changes | `save_profile()`, `revert_profile()` |
| new, rename, duplicate | `new_look(name)`, `rename_look(&id, name)`, `duplicate_look(&id)` |
| delete | `ask_delete_look(&id)`: asks first, the toast undoes |
| files | `import_look()`, `export_look(&id)`: the host asks for the path |
| the cards of My looks | `my_looks()`: `LookRow { id, name, layers, on_keyboard, not_saved }`, in the daemon's order |
| the head of Lighting | `look_head()`: `Head { id, name, state, first_run, trouble }` |

`LookState`: `Saved`, `Edited`, `Preset { key }`. `Trouble`: `NoKeyboard`, `NoDriver { provider }`, `Device(words)`.

## Tests

`cargo test -p gui --test ui <area>`. Everything is off-screen and the clock is the test's own, so nothing waits.

```rust
let c = Ctx::on(Screen::Keys);          // window, app and a daemon that answers
click(&c.window, (80.0, 540.0));        // also move_to, drag, press_key, press_text, right_click and choose
let requests = c.pump();                // what the app asked, answered
advance(5_000);                         // time passes
resize(900, 600);
shot_both("keys-some-900x600", &c.window); // target-shots/<name>-{dark,light}.png
```

`tests/ui/real_daemon.rs` drives the window against the daemon's engine and server, headless, on its own pipe.

Hooks that are private to the crate are tested in `src/app/tests.rs`.
