# UX revision (M2)

Revised desktop UX for the Slint GUI. The reference is the interactive mockup `mockup/index.html` (Dark and Light, open it in a browser; query parameters in `mockup/README.md`). Renders of the revised screens are `mockup/shots/ux-*.png`; renders of the current build are `mockup/shots/build/*.png`.

Fixed and not reopened here: themes and tokens (`mockup/COLORS.md`), motion tokens (ease-out `cubic-bezier(0.22,1,0.36,1)`; 120 ms hover, 200 ms state, 280 ms screen and dialog; key caps 60 ms down, 140 ms up), title bar with device switcher, nav rail, window 1100×700 default and 900×600 minimum, profiles as layer stacks (`layers[0]` on top), the 7 effects, drafts (Apply live, Save, Revert, unsaved marker), the privacy note on reactive effects, limits of 16 layers and 256 painted keys.

Every change is marked **must** (ship in M2) or **optional** (ship when cheap, or later).

## 1. Problems in the current build (ranked)

| # | Problem | Build shot |
|---|---|---|
| 1 | Paint tools (Select, Brush, Eyedropper, swatch, Fill all, Clear paint) show for every layer type and silently act on a paint layer | `build/inspector-wave-dark.png`, `build/menu-profile-dark.png` |
| 2 | Add layer is a plain text popup that opens up over the tools and the canvas: no preview, no description, a caps heading | `build/menu-add-layer-dark.png` |
| 3 | A new layer goes on top at 100%, so Static, Breathing, Wave or Spectrum hides every layer below with no hint | `build/menu-profile-dark.png` |
| 4 | Two color controls compete: the swatch in the tools bar and the picker in the inspector | `build/lighting-layers-dark.png` |
| 5 | Inspector header repeats name and type ("Wave / Wave"); a large empty area sits below the controls | `build/inspector-wave-dark.png` |
| 6 | Header: disabled Revert and Save boxes take space while clean; the unsaved dot sits far from Save | `build/lighting-layers-dark.png`, `build/lighting-unsaved-dark.png` |
| 7 | Layer rows show move and delete only on the selected row, repeat "100%" on every row and give no reorder affordance; "2 layers" sits beside a wide Add layer button | `build/lighting-layers-dark.png` |
| 8 | Layout-check dialog: footer buttons render outside the dialog card | `build/layout-check-step.png`, `build/layout-check-done.png` |
| 9 | Two hints share one line under the canvas; keys held read only as darker caps | `build/lighting-keys-held-dark.png` |
| 10 | Error banner: full-width Dismiss button, developer copy ("not supported yet"), pushes the canvas down | `build/lighting-error.png` |
| 11 | Profiles: a hard-coded color-bar banner instead of the real lighting, two accent primaries, a four-button row, a violet swatch | `build/profiles-dark.png` |
| 12 | Devices: action column width varies, icon tiles top-aligned, Error row has no Retry, "Install support (coming soon)" is a disabled full-width button | `build/devices-dark.png` |
| 13 | No-keyboard state covers the canvas but leaves the tools active; the Light nav rail has no active pill | `build/lighting-empty-dark.png`, `build/lighting-layers-light.png` |

## 2. Lighting

Proposed redesign, not built yet: [LIGHTING.md](LIGHTING.md). It replaces §2.1, §2.4 and §2.5 once it is built.

New layout (`ux-lighting-paint.png`, `ux-lighting-wave-dirty.png`): header, then two columns that fill the height. Left: banner (only when needed) and the stage card (info line, canvas, stage toolbar). Right: a 320 px side panel (280 px under 1000 px of content width) holding the Layers card above the inspector. Only the side panel's lists scroll; the screen itself never scrolls.

- **Why:** the layer list moves next to the settings it selects, the canvas gets the full column height, and the side panel can swap to the add-layer gallery without covering the canvas.
- **Slint:** `lighting.slint`: `HorizontalLayout { stage (horizontal-stretch: 1), side (width: 320px) }`, no outer `ScrollView`. Side: `VerticalLayout { LayersCard (max 5 rows, then scrolls), Inspector (vertical-stretch: 1, own ScrollView) }`. Gap `Theme.gap` (12), pad 24.

### 2.1 Add layer: effect gallery in the side panel (must)

What (`ux-add-layer.png`, `ux-add-layer-light.png`, `ux-add-layer-900x600.png`):
1. Add layer (or Ctrl+L) swaps the side panel for "Add a layer". The layer list and the inspector slide out; the canvas stays visible and live.
2. The gallery shows a Back button, the title, the count "3 of 16" and one line about placement.
3. It has three groups: **Color** (Static color, Per-key paint), **Animated** (Breathing, Wave, Spectrum cycle) and **Reacts to typing** (Reactive ripple, Reactive key fade). The privacy note ("Listens to key presses system-wide. Nothing is stored or sent.") heads the reactive group.
4. Each tile shows a keyboard thumbnail of the effect, its name and a one-line description:

   | Effect | Description |
   |---|---|
   | Static color | One color on every key |
   | Per-key paint | Paint keys one by one |
   | Breathing | One color fades in and out |
   | Wave | Colors roll across the keys |
   | Spectrum cycle | Every key cycles through hues |
   | Reactive ripple | Rings spread from each press |
   | Reactive key fade | Pressed keys glow, then fade |

5. Clicking a tile adds the layer, closes the gallery, selects the new row and focuses it (`ux-layer-added.png`). Back or Esc closes the gallery with no change.
6. At 16 layers, Add layer is disabled. If the gallery opens anyway, it explains the limit and disables its tiles.
7. With zero layers, the gallery is the side panel's default state and has no Back button (see §7).

Why: the popup hid the canvas and gave no way to tell effects apart. Thumbnails, descriptions and groups answer "what will this look like" before the layer exists. The gallery uses space the side panel already has, not a popup over the canvas.

Slint:
- Keep both panes instantiated in one slot and switch with a state on `Model.add-menu-open` (rename it to `gallery-open`). Animate `opacity` 0→1 and `x` 12px→0 over 280 ms, ease-out. Set `visible: opacity > 0` so the hidden pane takes no focus.
- Use one `PopupWindow` fewer: remove `AddLayerMenu` from `menus.slint`.
- Tile: 8 px padding, 6 px radius, 76 px thumbnail column with a 12 px gap. Name 13 px/600, description 12 px `tx-2`. Hover `card-2`, press `ctl-press`, focus ring 2 px `accent-fg`. The tile is about 48 px tall.
- Extend `AddOption { kind, label, note }` with `desc: string`, `group: int` and `thumb: image`.
- Thumbnails: Rust renders each one into a `SharedPixelBuffer` (about 70×27 px) using the canvas key geometry and the real effect code. It uses a fixed demo color and a still frame at t = 1.1 s: Breathing at its peak, a ripple mid-spread.
  - Still images are drawn once, so they cost no CPU while shown.
- **Optional:** animate only the hovered or focused tile. Re-render one 82-key buffer at the preview frame rate while the gallery is visible and a tile has hover or focus.
  - CPU cost (estimate, not measured): 82 composes and one small image upload per frame, under 1% of one core at 30 FPS. It is zero when nothing is hovered.

### 2.2 Where a new layer goes (must, owner decision D1)

What: Per-key paint and the two reactive effects go on top. Static, Breathing, Wave and Spectrum go just above the highest existing full-key layer, so they never cover paint or reactive layers. New layers take the tile's demo color: Static `#35C4F0`, Breathing `#2F6BFF`, Ripple `#FF8A3D`, Fade `#3DD598`.

Why: adding Breathing to Gaming put it over the WASD paint and turned every key the same color (problem 3). With this rule the user's painted keys stay visible, and covered layers get the hint in §2.6.

Slint: none. Rust picks the index in `add-layer(kind)`.

### 2.3 Stage toolbar shows paint tools only for a paint layer (must)

What:
- When a Per-key paint layer is selected, the toolbar under the canvas shows Select / Brush / Eyedropper, Fill all (Fill selection when keys are selected) and Clear paint.
- For any other layer it shows one button, **Paint keys**, and a note: "Switches to the Per-key paint layer." or "Adds a Per-key paint layer on top." (`ux-lighting-wave-dirty.png`).
- The canvas ignores clicks unless paint tools are active or a one-shot eyedropper pick is armed.
- The swatch button is gone. The brush color is the inspector's color picker, the only color control on the screen.

Why: tools that edit a layer you did not select were the top source of confusion (problems 1 and 4).

Slint: `if Model.selected-kind == LayerKind.paint : PaintTools {}`, otherwise `PaintKeysButton`. Add the callback `paint-keys()`. The toolbar is 44 px with a 1 px `line-2` top divider. At 900 px, the tool labels hide (icon buttons with tooltips) but Paint keys keeps its label.

### 2.4 Inspector (must)

What:
- **Header:** the layer thumbnail (32 px) and the editable layer name. The name looks like a heading and shows a border on hover and an accent border on focus. Enter or blur commits; Esc cancels; an empty name falls back to the effect name. A small effect-type line shows only when the name differs from the effect name.
- **Paint layer:** "5 of 256 keys painted. Unpainted keys show the layers below." The color picker is labelled "Brush color", or "Color for N selected keys" when keys are selected.
- **Other layers:** a **Colors** row holds 1 to 16 colors (header "Colors N of 16"). The effect only decides how they move and blend; there are no preset palettes. The row has:
  - Swatches in list order and a "+" after them (gone at 16). A new swatch is the last color turned +40° of hue, and it becomes the selected one.
  - Click selects a swatch. The picker below ("Color k of N") is the one color control and edits the selected swatch. The eyedropper there is a one-shot pick: Esc cancels it, and it never switches layers.
  - Hover or focus shows a small × on a swatch (Delete also removes it); it is off at one color. Drag a swatch, or press Alt+Left/Right, to reorder; the selection follows its swatch.
  - A "Rainbow" quick-fill button replaces the list with six hues. It is the only preset.
  - A gradient strip under the swatches for Wave, Spectrum (looped) and Static with two or more colors (open).
  - Static shows Direction only at two or more colors. Wave always shows it.
  - Meaning per effect: Static is a still gradient (one color is solid); Breathing uses the next color on each breath; Wave rolls a looped gradient; Spectrum blends the whole board through the list (one color is solid); Ripple colors a ring first to last over its life; Fade is the first color while held and blends to the last as it fades.
  - Screenshots: `mockup/shots/ux-colors-{wave,ripple,static}-{1,3,16}[-light].png`.
- **Reactive layers:** the privacy note.
- Speed, Brightness and Opacity sliders as today.

Why: the repeated "Wave / Wave" header (problem 5) and the missing rename. The paint count makes the 256-key limit visible before the user hits it.

Slint:
- The name is a `TextInput` in a 32 px `Rectangle`, 14 px/600, border `transparent`, `line` on hover, `accent-fg` on focus. Add the callback `rename-layer(int, string)`.
- The inspector is 320 px wide, padding `cpad`, gap 12, in its own `ScrollView`.
- Brushing past 256 keys does nothing and shows the notice "A profile can paint 256 keys at most".

### 2.5 Layer rows (must; drag optional)

What (`ux-row-hover.png`):
- Each row holds a grip, the eye button, the thumbnail, the name with a subline and an opacity value. The subline shows the effect type, or "Hidden by Wave" in `warn`. The opacity value shows only below 100%.
- Move up, Move down and Remove show on the selected row and on any hovered or focused row. They sit over the row's right end on a 16 px fade.
- The count "3 of 16" sits next to a compact Add layer button.

Why: actions only on the selected row forced an extra click, and "100%" on every row was noise (problem 7).

Slint:
- Rows stay 44 px. Grip 16 px, eye 28 px, thumbnail 22 px.
- Actions are 3 × 28 px. They are visible `if selected || ta.has-hover || any-child-has-focus`; animate opacity over 120 ms.
- The fade is a 16 px `@linear-gradient(90deg, transparent, card-2)` rectangle plus a solid `card-2` rectangle under the buttons.
- **Optional:** drag by the grip. Put a `TouchArea` on the grip and compute `target = round((mouse-y - grab) / 46px)`. Rust then calls `move-layer(from, to)`. Animate the other rows' `y` over 200 ms.

### 2.6 Covered-layer hint (must)

What:
- Problem: a visible layer at 100% opacity whose effect fills every key hides everything below it. The effects that fill every key are Static, Breathing, Wave and Spectrum.
- Rows below such a layer show "Hidden by <name>" in `warn` and dim to 55%.
- Selecting a hidden layer shows a warning note in the inspector: "Wave hides this layer. It covers every key at 100% opacity. Lower its opacity, or move this layer above it." (`ux-lighting-covered.png`).

Why: problem 3. Users edit a layer and see no change.

Slint: Rust computes `covered-by: string` for each `LayerRow`, empty when the row is not covered. The inspector note uses the existing `note warn` style.

### 2.7 Header (must)

What:
- **Clean:** the profile switcher, Apply live, and a quiet "✓ Saved" status.
- **Dirty:** "Saved" becomes the warn dot and "Unsaved", followed by Revert (subtle) and Save (primary, Ctrl+S). These sit together at the right end (`ux-lighting-wave-dirty.png`).
- If Save or Revert had focus when it disappears, focus moves to the Saved status.

Why: disabled boxes took space and attention while there was nothing to save; the unsaved marker sat far from Save (problem 6).

Slint: `if Model.dirty` swaps the right cluster; the status label is 12 px `tx-3` with an `ok` check. **Optional:** give the cluster a fixed width so Apply live does not shift when it swaps.

### 2.8 Stage info line (must)

What: one 28 px line above the canvas, with the play/pause preview button at its right. It shows the first case that applies:
1. The hovered or focused key: its name, color swatch, hex value, and "painted" when painted.
2. The current tool's hint, or "N keys selected · Esc clears".
3. The reactive privacy line: "Press keys to preview. Key presses are never stored."
4. "Hover a key to see its name and color."

Held keys sink and darken as today.

Why: two hints shared one line under the canvas (problem 9).

Slint: one `Text`, 12 px `tx-3`, elided. The name and hex are drawn in `tx`.

## 3. Profiles (must)

What (`ux-profiles.png`, `ux-profiles-light.png`):
- **List (280 px):** each row shows a 64 px mini keyboard drawn from the profile's real layers, the name, and "✓ Active" on the active row.
- **Detail card:** a large mini keyboard of the selected profile, which animates while visible. Below it: the name with a rename button, "Active on Wooting 80HE · 3 layers: …", and one row of actions.
- **Actions:** one primary button, Edit lighting (or Set active for an inactive profile), then Duplicate, Export, and Delete set apart at the right.
- **Header:** Import and New profile, both secondary.

Why: the color-bar banner did not show the keyboard, and two accent primaries competed (problem 11). The violet Night swatch goes away because previews are drawn from the profile itself.

Slint: reuse the canvas key geometry at mini scale, with rects only and no legends. Like the gallery thumbnails, render minis as images in Rust; only the detail preview animates. CPU cost: one 82-key compose per frame for one preview.

## 4. Devices and layout check (must)

What (`ux-devices.png`):
- **Fixed grid:** tile 36 px, name and meta `1fr`, layout select 196 px, action 156 px. Every row is centered vertically.
- **Actions per state:**

  | State | Action |
  |---|---|
  | SDK needed | Install support (primary) |
  | Layout guessed | Check layout |
  | Disconnected | Retry |
  | Error | Retry, with the error in plain words under the name: "Windows blocked access to the Logitech LED SDK." |

- **Layout select:** disabled for unknown models and for devices that need an SDK. A disconnected device keeps its saved layout, and the select stays enabled.
- **SDK needed (installer shipped, `ui/sdk.slint`):** the action column holds "Install <vendor> support" (188 px column) and the note reads "Needs the <SDK name>. It isn't installed yet." The stage banner offers "Install support". Both open the consent dialog. A board whose catalog has no build for this computer gets no button and the note "Support for this keyboard isn't available on this computer yet." Never a disabled full-width button.
- **Lighting SDKs list:** one row per catalog SDK with a build for this computer: name, chip (Not installed, Installing 45 %, Installed v1.8.0, Update available v1.9.0, Error), "vendor · licence · size", and Install, Update or Remove. A one-line banner above the screens says an update is out (Update, Later); nothing installs until the dialog's Install or Update is chosen.
- **SDK dialog:** consent shows the SDK and version, download size and host, licence and source links, the folder it installs to, and "Nothing is downloaded until you choose the button." Cancel works until the download ends; after that the flow finishes so the files and the background app agree. Failures name the cause in plain words with Retry.
- **Layout-check dialog** (`ux-layout-check.png`): the footer must sit inside the card. Slint: the dialog is a `VerticalLayout { body; footer }` with no fixed height. The body keyboard scales to the dialog width (max 640 px). The footer is a 64 px row with a `line-2` top border. Cancel sits at the left; Skip this key, Choose manually and the Use button sit at the right.

Why: problem 12, and problem 8, which is a layout bug.

## 5. Settings (no change)

The current Settings screen matches the mockup (`mockup/shots/settings.png`). Keep one card per group, 64 px rows, and the control column at 220–240 px.

## 6. Menus and dialogs (must)

- **Popups:** after this change the only `PopupWindow` menus are the device switcher and the profile switcher. Both have a title row, radio items and one footer link ("Manage devices", "Manage profiles"). They open downward from their anchor with 280 ms opacity + y. Esc closes them and returns focus to the anchor.
- **Confirm dialogs:** these are Delete profile, Remove SDK, Reset settings, and Discard changes when switching profiles. Each has a title as a question, one sentence of consequence, Cancel, and a danger button named verb + object ("Delete profile", "Discard and switch").

## 7. Empty, error and first-run states (must)

- **No keyboard** (`ux-no-keyboard.png`, `ux-no-keyboard-light.png`):
  - The canvas dims under a centered card: "Connect a keyboard", one sentence, and Open Devices.
  - The stage toolbar is empty.
  - Layers and the inspector stay editable on purpose ("You can still edit this profile"). Edits apply when a keyboard connects.
- **Device problem** (`ux-device-error.png`):
  - A 44 px banner sits in the left column above the stage, so the side panel never moves. It shows the state icon, the bold device name, a plain message and one action (Retry, Check layout or Install support).
  - It has no Dismiss button: the banner stays exactly as long as the problem does.
- **Zero layers:** the side panel opens on the gallery with "This profile has no layers, so the keyboard stays dark. Pick an effect to start." It has no Back button. Whether a profile may have zero layers is decision D3. Today Remove is disabled on the last layer.
- **First run:** the app opens on Lighting with the default profile. If a keyboard needs an SDK, the tray toast and the Devices badge lead to Install support. No onboarding screen is added.
- **Light theme:** the active nav item gets the same pill as Dark (`card` fill, 3 px accent bar). This fixes problem 13.

## 8. Keyboard and focus (must)

| Keys | Where | Action |
|---|---|---|
| Ctrl+S | Lighting | Save |
| Ctrl+L | Lighting | Open or close the add-layer gallery |
| Esc | Lighting | Close the gallery, then cancel a one-shot pick, then clear the key selection |
| ↑ / ↓ | Layer list | Move focus between rows |
| Alt+↑ / Alt+↓ | Layer row | Move that layer up or down |
| Delete | Layer row | Remove that layer (disabled on the last one) |
| Arrows, Home, End | Canvas | Move between keys (roving tab stop) |
| Enter / Space | Canvas key | Apply the tool (select, paint, pick) |
| Enter / Esc | Layer name | Commit / cancel the rename |

Focus rules:
- The focus ring is 2 px `accent-fg` with a 2 px offset, keyboard-only (`has-focus` combined with the last input being a key).
- The gallery opens with focus on its first tile, and closes with focus on Add layer.
- Adding a layer focuses the new row. Removing one focuses the next row.
- When Save disappears under focus, focus moves to the Saved status.
- Every icon button has an accessible label and a tooltip: Move Wave up, Remove Wave, Hide layer Wave, Pause preview.

## 9. Must-do and optional

| Must (M2) | Optional |
|---|---|
| Side panel layout; effect gallery with still thumbnails; insert rule; paint tools only for paint layers; single color control; inspector name edit and paint count; covered-layer hint; row actions on hover and focus; compact header; info line; Profiles previews and one primary; Devices fixed grid and Retry; layout-check footer inside the card; banner without Dismiss; no-keyboard state; Light nav pill; keyboard table above | Hover-animated gallery tile; drag to reorder; fixed-width save cluster |

## 10. Decisions for the owner

- **D1:** New full-key effects go under paint and reactive layers (recommended, in the mockup), or always on top (simpler, but recreates problem 3).
- **D2:** Gallery thumbnails stay still (recommended for M2), or the hovered tile animates (optional, under 1% of one core, estimated).
- **D3:** Choose whether a profile may have zero layers. If yes, the gallery is its empty state. If no, keep Remove disabled on the last layer, as today.
- **D4:** Ship drag to reorder in M2, or later. The Move buttons and Alt+arrows already cover reordering.
- **D5:** Until SDK install ships, a keyboard that needs one shows a note with no button (recommended), or no mention at all.
