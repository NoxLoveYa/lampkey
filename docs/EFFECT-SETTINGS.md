# Settings of effects

Design of the settings each effect has of its own ("Rest when low", "Foam"), beside colours, speed, direction and brightness.
Status: all of section 6 is built and released with 1.1.0. When a part
ships, its rules move to the docs named in section 6 and this file keeps the tables.

## 1. Data model

The screen says **settings**. Code says **dial**, because `Settings` is already the app's own.

```rust
// core/src/dial.rs
pub enum Unit { Percent, Seconds, Keys, Count, Choice(&'static [&'static str]) }

pub struct Dial {
    pub id: &'static str,        // "rest_low": in files, permanent once released
    pub label: &'static str,     // "Rest when low": at most 16 characters
    pub unit: Unit,
    pub min: f32, pub max: f32, pub step: f32,
    pub default: f32,            // today's constant
    pub above: Option<(&'static str, f32)>,  // stays this far above that dial of the same effect
}

/// The values that differ from their default. JSON: { "rest_low": 3.0 }
#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dials(BTreeMap<String, f32>);
impl Dials {
    pub fn get(&self, dial: &Dial) -> f32;      // the value or the default
    pub fn part(&self, dial: &Dial) -> f32;     // get / 100, for percent
    pub fn set(&mut self, all: &[Dial], id: &str, value: f32);  // clamps, snaps, pushes, drops a default
    pub fn check(&self, all: &[Dial]) -> Result<(), DialError>;
}
impl EffectKind { pub fn dials(self) -> &'static [Dial]; }
```

- **One value type.** Every value is a number. A choice is its position in the list of names, so names are only ever added at the
  end; on/off is a choice of two. Text would read better in a file, but needs a second type everywhere.
- **The number in the file is the number on screen.** `12` is 12 %; the effect divides. Whole numbers up to 2^24 divided by 100
  give exactly the literal of today (`12.0 / 100.0 == 0.12_f32`).
- **Two sliders, not a range slider.** Lowest and highest are two dials, the upper one with `above: Some(("low", 20.0))`. `set`
  pushes the other one along, so they never cross. A range slider saves one row in very few effects and
  costs a new control with two handles for keyboard and screen reader.
- **Seconds are real seconds, at any speed**, so "Rest 3 s" is true. Today's times all scale with Speed, so only a new pause
  whose default is 0 has this unit; the effect multiplies it by the speed. Every existing time is a percentage of the usual.

**Where the values live: in `EffectSpec`**, as `settings: Dials` in every variant but `Paint`
(`#[serde(default, skip_serializing_if = "Dials::is_empty")]`). As a field of `Layer` it would touch far fewer lines, but
changing the effect would leave the old effect's values behind. In the spec they come and go with the effect, also in the picker,
the covers and "Save this layer as a preset". The price is about 60 struct literals, most of them in tests.

**Declaration**, one constant per dial, in five files that follow the blocks of `scene.rs`:

```rust
// core/src/dial/water_patterns.rs
pub mod tide {
    pub const REST_LOW: Dial = seconds("rest_low", "Rest when low", 10.0);
    pub const LOW: Dial = percent("low", "Lowest point", 10.0, 12.0, 60.0);
    pub const HIGH: Dial = percent("high", "Highest point", 40.0, 88.0, 100.0).above("low", 20.0);
    pub const ALL: &[Dial] = &[REST_LOW, /* ... */ LOW, HIGH];
}
```

**Into the effect.** `new(colors, speed, direction)` becomes `new(p: Params)` for all 60, with
`Params { colors, speed, direction, dials }`. A scene reads `p.dials.part(&tide::LOW)` once, in `new`. The compiler finds a wrong
name, and nothing is looked up per frame.

**Checking.** `EffectSpec::validate` calls `Dials::check`. An unknown id, a number outside `min..=max`, a fraction in a `Count`
or `Choice`, or a crossed pair is an error in plain words, as speed 9 is today; nothing is silently clamped in a file. Only `set`,
which the screen uses, clamps and snaps. A value off the step is valid.

**Permanent once released:** the id, the meaning, the default and the range (it may only grow, with a new schema number). Files
leave defaults out, so a changed default would change people's looks. A revised picture is therefore a new dial value, not a new
default.

**Deliberate exceptions**, redrawn at their defaults because the owner asked for it and saw them before and after (name them in
the release notes): Gravity well, Lightning, Portal, Warp, Bubbles, Water drop, Night sky, Plasma storm, Star field, Fireflies,
Kaleidoscope, Oil slick, Rain.

## 2. File format

```json
{ "schema": 5, "name": "Slow shore", "brightness": 1.0,
  "layers": [ { "effect": { "type": "scene", "scene": "tide", "speed": 0.6, "direction": "up",
      "colors": ["#e8fffb", "#12b5e8", "#1234c8"],
      "settings": { "rest_low": 3.0, "low": 12.0, "high": 95.0, "foam": 150.0 } } } ] }
```

- **Schema 5** marks a layer with a non-empty `settings`, or a scene added after 1.0.0 (a list `SCENES_OF_5` in
  `profile_file.rs`). `schema_for` still writes the lowest number that fits, so everything else stays 2, 3 or 4.
- **Schema 6** marks a layer with a setting added after 1.2.0 (a list `DIALS_OF_6` there): `held` of Sparks. 1.2.0 reads
  schema 5 and refuses a setting it does not know, so with a 5 it would set the look aside as a broken file (`.bad`);
  with a 6 it skips it and leaves it alone.
- **A value equal to its default is not written.** `set` removes it; back on all defaults, the file is schema 4 again. A
  hand-written default is valid and stays until that dial is moved.
- **Migration:** none. Schema 1 to 4 have no `settings`, and none means today's picture.
- **An older app** (1.0.0; for schema 6 also 1.1.0 and 1.2.0) sees the number as `UnknownSchema`: it skips a look with a warning and never renames or overwrites it, and
  lists a preset as "Needs Lampkey X". With a 4 it would drop the settings silently.
- **Later:** a release that adds dials, choices or scenes, or widens a range, takes one new schema number.
- **IPC protocol 9 becomes 10.** Release versions must match already, but a development daemon of the same version would lose the
  values silently. No message changes.

## 3. The screen

**Place.** Settings open in the dock of Customise, over the Colours and Motion columns, as the colour editor opens over the
ready-made colours. The keyboard keeps its size and nothing scrolls.

| Option | Cost |
|---|---|
| **Panel in the dock (chosen)** | Colours and speed are one click away while it is open |
| Rows added to the Motion column | It is full: four rows of 36 fill the 144 of a low window |
| A taller dock | The keyboard shrinks, against DESIGN.md principle 2 |
| A dialog | It covers the keyboard |

**The way in** is the fourth row of Motion. It loses its label "Keys", as the button already says "All keys", and gets
a small button **More settings** at the right: about 100 + 8 + 118 of 268 px. An effect without dials has
no such button. Not "Fine-tune": that word belongs to the calibration.

900x600: content 836 x 144, effect column 136, gap 20, panel 680. At 1100x700: 1020 x 156, 164, 36, 820, with 4 between rows.

```
+--------------+ +-------------------------------------------------------------------+
| picture  64  | | Settings of Tide                             [Reset all]  [Close] | 36
|              | | Rest when low  --o------  3.0 s <  Rest when high o--------   0 s | 36
| Tide       > | | Lowest point   o--------   18%  <  Highest point  -------o-   95% < 36
| Animated     | | Uneven waves   ----o----  100%     Foam           ------o--  150% < 36
| Layers   3 > | |                                                                   |
+--------------+ +-------------------------------------------------------------------+
     136       20                 328                24             328
```

`<` is the reset button of a changed row.

| Part of a row | 900 | 1100 | Made of |
|---|---|---|---|
| name | 116 | 128 | `Words`, 500 |
| control | about 104 | about 162 | `Slider`; `Segments` with `low: true` for a choice |
| value | 64 | 64 | `Words`, right: "3.0 s", "88%", "14.0 keys", "4"; a choice has none and may take its place |
| reset | 28 | 28 | icon button `Icons.undo`; its place is always kept, so nothing moves |

- A column is at most 440 wide; a larger window leaves space at the right. Dials fill row by row, so a pair stands side by
  side. **Six dials fill the panel, which is the limit**; most effects have 3 or 4.
- 0 dials: no button, no panel. 3 dials: two rows. 5 or 6: three rows.
- **Reset one** appears when the value is not the default; tooltip "Back to 88%". **Reset all** is disabled without a change, and
  its toast "Settings of Tide are back to normal" has Undo (`edit_with_undo`). "Undo changes" of the look covers the rest.
- An open colour stays open under the panel and is there again when it closes.
- **Another effect** brings its own values: defaults from Effects, the preset's from Presets. The toast's Undo restores the whole
  layer, dials included. "Take the colours only" leaves dials alone. The panel closes with the screen or the layer.
- Still has its dials only with two or more colours, like its direction.
- **Keyboard:** opening puts the focus on the first control, closing on "More settings". Tab goes row by row, each reset after its
  control. Arrows step, Page Up/Down ten steps, Home/End the ends. Esc closes the panel before the screen.
- **Screen reader:** a group "Settings of Tide"; each slider has its label and says "3 seconds", "88 percent", "2.6 keys"; the reset
  is "Reset Highest point".
- **Dragging** takes the path of Speed: at most one draft per 16 ms, and the engine rebuilds the effect. Redrawn are the row (and
  its partner when pushed), the effect picture and the stage, which moves anyway, so the budget of DESIGN.md section 8 stands. The
  row under the pointer is not written back; the other rows are. A rebuilt effect starts over or jumps in its cycle, as with Speed.

### The website

The Effects page offers the same settings, drawn from `site/gen/effects.json` alone: `cargo xtask site` writes it from the
declarations. `effects` lists the scenes, each with its `settings`; `basics` has those of the other effects by type. A
setting is `{ id, label, unit, min, max, step, default, choices, above }`: `unit` is `percent`, `seconds`, `keys`, `count`
or `choice`, `choices` is null or the names, `above` is null or `{ id, gap }`.

- **More settings** (only for an effect that has some) puts them where the description, colours and speed stand; Close and
  Esc bring those back. Pairs push, each changed row has its reset, and there is **Reset all** (`site/js/effects/dials.js`).
- The preview gets a schema 5 file only while a value differs from its default. Picking another effect starts at its
  defaults.
- Checked by `site/js/check/effects.mjs`, which `site-check.yml` runs with the other page checks.

## 4. Checks

Over every effect, plain ones included, without an exception list: "Default is today" in `effects/src/scene/tests/golden.rs`,
the declarations in `core/src/dial/tests.rs`, the rest in `effects/src/scene/tests/dials.rs`. If a range fails, narrow the range,
not the check.

| Check | Sampling |
|---|---|
| **Default is today** | `tests/golden/<file of dials>.txt`, recorded from the code before this work: 16 keys at 1, 4, 9 and 17 s, 3 presses a second, tolerance 3 of 255 (sine differs between systems). About 24 KB for all |
| **Each dial shows** | `differ` of `controls.rs` (a key by 40 of 255 within 2400 frames of typing, a hold and two pauses, stops at the first), the default against each end that is not the default, each choice against the default. A dial that nothing reads is reported (tested) |
| **Extremes do not strobe** | 8 runs per effect (below), white, 60HE+: ambient 900 frames; reactive "everywhere", "one key", "one held", 240 each |
| **Extremes are not dark** | the same runs, ambient: no longer than 5 s without a key at 10 % light, or than the default if that is longer |
| **WCAG scenes** | `Plankton`, `Jelly`, `PoolLight`: the 8 runs at speed 1, 1800 frames, limit 0.1 of luminance |
| **Reactive** | all at min and all at max: lights its key in the same frame; dark and asleep within 30 s |
| **Odd boards** | the 8 runs on an empty, a one-key and the 6 x 21 board, with a jump of days |
| **Speed** | `bench_scenes` (release, by hand) also with all at max: median under 50 µs for 108 keys |
| **Declarations** (core) | ids unique, snake_case; at most 6; label at most 16 characters; default in range and on a step; a pair can always be pushed apart |
| **Released** (core) | `dial/released.txt`, written at each release: every line still exists with its default, its range not narrower |

**The 8 runs** are an orthogonal array for up to 7 things with two ends: in run `r` (0 to 7), thing `f` (1 to 7) is at its maximum
when `(r & f).count_ones()` is odd. Things 1 to 6 are the dials, 7 is the speed (1 or 4). Each *pair* of ends then meets in two
runs. It can miss a fault that needs three ends at once; the limiter still
catches such a flash on the keyboard. That is no more frames than today's flash test.

**The limiter** (`limiter.rs`) runs today only for a stack with a scene. It now also runs when a plain effect has dials set.

## 5. The settings

How to read the tables: `%` with default 100 is a share of the usual, so 100 multiplies today's constant by 1. "Today" names that
constant; `inline` is a number inside the render function, `new` something that did not exist. The step is 5 for `%` when all three
numbers are multiples of 5, else 1; 0.5 for `s`; 0.1 for `keys`. No unit is a count, step 1. For a choice, the first name is the default.
"Stays for" scales every time constant after the release. A raised count also raises the scene's `MAX_*`.

### 5.1 Plain (`dial/plain.rs`)

| Effect | id | Label | Min / default / max | Today |
|---|---|---|---|---|
| Still | edges | Colours | Blend, Bands | new |
| | middle | Middle | 10 / 50 / 90% | new |
| | tilt | Tilt | -100 / 0 / 100% | new |
| Breathing | rest_dark | Rest when dark | 0 / 0 / 4 s | new: longer looks switched off |
| | rest_bright | Rest when bright | 0 / 0 / 10 s | new |
| | low | Lowest light | 0 / 0 / 80% | `MIN_LEVEL` |
| Wave | length | Wave length | 50 / 100 / 300% | board width per lap |
| | dark | Dark gap | 0 / 0 / 80% | new |
| | tilt | Tilt | -100 / 0 / 100% | new |
| | edges | Colours | Blend, Bands | new |
| Colour cycle | rest | Rest on a colour | 0 / 0 / 30 s | new |
| | spread | Spread | 0 / 0 / 50% | new: keys lag along the board |
| Ripple | width | Ring width | 1 / 2.8 / 6 keys | 2 x `HALF_WIDTH` |
| | reach | Reach | 20 / 100 / 150% | `LIFETIME` |
| | rings | Rings per press | 1 / 1 / 3 | new |
| | glow | Key glow | 25 / 100 / 300% | `FADE_SECS` |
| Key fade | glow | Fade time | 25 / 100 / 400% | `FADE_SECS` |
| | spread | Spread | 0 / 0 / 3 keys | new: neighbours light too |

Painted keys has none. Breathing changes colour in the dark, so above `low` 0 it blends the two colours at the bottom of a breath.
`length` changes the pattern, not how often a key changes. Colour cycle is the dullest of all; `spread` is its remedy.

### 5.2 Space and fire (`dial/space_fire.rs`)

| Effect | id | Label | Min / default / max | Today |
|---|---|---|---|---|
| Nebula | size | Cloud size | 50 / 100 / 200% | `CLOUD` |
| | cover | Cloud cover | 30 / 50 / 80% | thresholds 0.34, 0.66 |
| | drift | Drift | 0 / 100 / 300% | `DRIFT` |
| | churn | Change of shape | 0 / 100 / 300% | `CHURN` |
| Star field | stars | Stars | 50 / 100 / 170% | pairs, 0.5 of the width |
| | trail | Trails | 0 / 100 / 300% | `BLUR` |
| | surge | Surges | 0 / 100 / 125% | `CARRY` |
| Night sky | stars | Stars | 40 / 100 / 250% | 1 / `STAR` |
| | size | Star size | 70 / 100 / 150% | how far a star and its halo reach |
| | falling | Shooting stars | 0 / 100 / 400% | 1 / `WAIT` |
| | twinkle | Twinkle | 0 / 60 / 100% | light a star loses |
| Galaxy | arms | Arms | 1 / 2 / 4 | inline 2 |
| | wind | Winding | 40 / 100 / 180% | `WIND` |
| | core | Core size | 1 / 2.6 / 4 keys | inline 2.6 |
| | turn | Turns | Right, Left | new |
| Black hole | ring | Ring size | 60 / 100 / 140% | 0.48, 0.66 |
| | width | Ring width | 50 / 100 / 200% | 0.48 |
| | falling | Falling light | 0 / 6 / 10 | `PIECES` |
| | lean | Lean | 0 / 100 / 250% | tilt -0.2 ± 0.16 |
| Pulsar | beams | Beams | 1 / 2 / 3 | inline 2 |
| | width | Beam width | 50 / 100 / 250% | `WIDTH` |
| | after | Afterglow | 0 / 100 / 250% | `AFTERGLOW` |
| | core | Core size | 0 / 100 / 200% | 1.5 + 0.5 |
| Meteor shower | count | Meteors | 50 / 100 / 250% | `LANES` |
| | tail | Tail | 3 / 8 / 14 keys | `TAIL` |
| | slant | Slant | 0 / 100 / 150% | `SLANT` |
| Comet | size | Head size | 1 / 1.7 / 3 keys | `HEAD` |
| | tail | Tail length | 40 / 100 / 200% | `PIECE` |
| | dust | Dust | 0 / 100 / 250% | 0.55 + 0.6 |
| Solar wind | sun | Sun size | 0 / 2.7 / 5 keys | `SUN` |
| | gust | Gust length | 50 / 100 / 200% | `GUST` |
| | dark | Dark between | 40 / 100 / 150% | inline |
| Fire | height | Flame height | 40 / 100 / 180% | 1 / falloff 0.95 |
| | width | Flame width | 60 / 100 / 200% | `TONGUE[0]` |
| | sway | Sway | 0 / 100 / 250% | 3.2 |
| | flare | Flare-ups | 0 / 100 / 150% | fuel 0.75 |
| Embers | bed | Coal bed | 0.5 / 1.9 / 4 keys | `BED` |
| | cold | Glow of the bed | 0 / 25 / 60% | `COLD` |
| | sparks | Sparks | 0 / 100 / 250% | `SPARKS` |
| Lava lamp | blobs | Blobs | 50 / 100 / 170% | 1 / `SPACING` |
| | size | Blob size | 60 / 100 / 150% | 1.35 + 0.6 |
| | lazy | Uneven pace | 0 / 100 / 200% | `LAZY` |
| Candles | count | Candles | 40 / 100 / 170% | 1 / `SPACING` |
| | height | Flame height | 60 / 100 / 125% | 0.78 |
| | flicker | Flicker | 0 / 100 / 150% | quiver 0.4 |
| | draught | Draught | 0 / 100 / 250% | 2.4 |
| Plasma storm | hold | Between strikes | 60 / 100 / 300% | `HOLD` |
| | jag | Zigzag | 30 / 100 / 200% | bend 1.1, jag 1.1 |
| | halo | Glow | 0 / 100 / 200% | `HALO` |
| | fork | Forks | 0 / 100 / 200% | `FORK` |

- Many or surging stars make Star field rarer again, so no key flashes: hence its narrow `stars` and `surge`.
- Pulsar stops at 3 beams (4 would pass a key 3.1 times a second at speed 4), and Vortex at 3 arms.
- Galaxy and Vortex are close on 5 rows: presets should pull them apart (one wide arm here, tight winding there).
- Nebula, Ink in water and Oil slick are all soft patches. Low `cover` gives Nebula real black between its clouds.

### 5.3 Water and patterns (`dial/water_patterns.rs`)

| Effect | id | Label | Min / default / max | Today |
|---|---|---|---|---|
| Tide | rest_low | Rest when low | 0 / 0 / 10 s | new |
| | rest_high | Rest when high | 0 / 0 / 10 s | new |
| | low | Lowest point | 10 / 12 / 60% | `LOW` |
| | high | Highest point | 40 / 88 / 100% | `HIGH`, 20 above `low` |
| | uneven | Uneven waves | 0 / 100 / 200% | 0.22 and ragged 0.6 + 0.17 |
| | foam | Foam | 0 / 100 / 200% | width 0.13, traces 0.45 |
| Pool light | mesh | Mesh size | 70 / 100 / 200% | `MESH` |
| | line | Line width | 60 / 100 / 150% | `LINE` |
| | floor | Water light | 12 / 12 / 40% | inline 0.12 |
| | drift | Drift | 0 / 100 / 200% | `DRIFT` |
| Rain | drops | Drops | 30 / 100 / 140% | 1 / `PERIOD`, `DENSEST` |
| | tail | Drop length | 1 / 2.6 / 5 keys | `TAIL` |
| | wind | Wind | 0 / 100 / 400% | `WIND` |
| | splash | Splash | 0 / 100 / 200% | reach 1.7 keys, `SPRAY` |
| Snowfall | flakes | Flakes | 30 / 100 / 250% | 1 / `AREA` |
| | size | Flake size | 70 / 100 / 160% | radius 1.05 |
| | deep | Snow depth | 0 / 42 / 80% | `DEEP` |
| | wind | Wind | -100 / 0 / 100% | new |
| Aurora curtains | height | Curtain height | 50 / 100 / 160% | 0.22 + 0.5 |
| | hem | Hangs down to | 40 / 72 / 95% | hem 0.72 |
| | folds | Fold width | 50 / 100 / 200% | 1 / 0.62 |
| | sway | Sway | 0 / 100 / 200% | 0.2, slide 1.8 |
| | far | Second curtain | 0 / 60 / 100% | inline 0.6 |
| Plankton | count | Swimmers | 40 / 100 / 170% | 1 / `AREA` |
| | wake | Wake length | 40 / 100 / 150% | `GAP` |
| | width | Wake width | 70 / 100 / 140% | `WIDTH` |
| Dripping goo | drips | Drips | 40 / 100 / 150% | 1 / `PERIOD` |
| | size | Drop size | 60 / 100 / 140% | `DROP` |
| | stretch | Stretch | 50 / 100 / 150% | `STRETCH` |
| | top | Goo on top | 50 / 100 / 200% | `CEILING`, `SAG` |
| | pool | Pool | 0 / 100 / 300% | `POOL` |
| Jelly | size | Size | 70 / 100 / 130% | `SIZE` |
| | leap | Leap height | 40 / 100 / 120% | leap speed |
| | sit | Rest on ground | 40 / 100 / 300% | `SIT` |
| | wobble | Wobble | 30 / 100 / 120% | 1 / `CALM` |
| Slime cells | cells | Cells | 50 / 100 / 160% | 1 / `AREA` |
| | gap | Gap between | 50 / 100 / 180% | `WALL` |
| | grow | Growth | 30 / 100 / 200% | `GROW` |
| Ink in water | drops | Drops | 50 / 100 / 160% | 1 / `LANE` |
| | size | Spread | 60 / 100 / 150% | `END` |
| | curl | Curl | 0 / 100 / 220% | `CURL` |
| Oil slick | bands | Band width | 60 / 100 / 200% | `WIDTH` |
| | bend | Bends | 0 / 100 / 180% | `BEND` |
| | dark | Dark film | 0 / 100 / 150% | gap 0.62, 0.21 |
| Vortex | arms | Arms | 1 / 2 / 3 | `ARMS` |
| | wind | Winding | 0 / 100 / 220% | `WIND`; drawn at most 150% with 2 arms, 100% with 3 |
| | hole | Hole size | 0.4 / 1 / 2.5 keys | `HOLE` |
| Kaleidoscope | mirrors | Mirrors | 3 / 6 / 12 | `MIRRORS` |
| | size | Shape size | 70 / 100 / 170% | `WIDTH` |
| | breathe | In and out | 0 / 100 / 170% | `BREATH` |
| | dark | Dark between | 40 / 100 / 160% | gap 0.5, 0.12 |
| Fireflies | count | Fireflies | 40 / 100 / 200% | 1 / `AREA` |
| | size | Glow size | 1.4 / 1.8 / 3 keys | halo radius |
| | blink | Between blinks | 60 / 100 / 180% | `BLINK` |
| | chorus | All together | At times, Never, Always | `CHORUS` |
| Snake | short | Start length | 2 / 4 / 12 | `SHORT` |
| | grow | Growth | 1 / 2 / 6 | `GROWTH` |
| | full | Longest | 25 / 45 / 70% | `FULL` |

- **Tide**: the cycle becomes `SWELL + (rest_low + rest_high) * speed` scene seconds. While it rests the shore keeps its small chop,
  so it looks alive. The height a wave loses to `uneven` is a share of the way from `low` to `high`, so both hold on a narrow
  range too, and no wave falls below `low` + 10 %. `low` stops at 10: at 0 a long rest without foam leaves the board black.
- Plankton, Jelly and Pool light hold the WCAG limit themselves, so their ranges are narrow. Plankton and Jelly pass it only just
  as they come: once one of their settings is changed, each key follows the light within 0.15 s (`EASE`), and the whole range
  holds. The rate of Plankton's darts and twinkle is not offered: faster would flicker.
- Pool light's `floor` starts at its default: nobody can see the way from 12 to 0.
- Snowfall's snow is hard to see while it is thin; `deep` and `size` are its remedy.

### 5.4 Reactive, liquid and slow (`dial/reactive_slow.rs`)

| Effect | id | Label | Min / default / max | Today |
|---|---|---|---|---|
| Water drop | size | Drop size | 1 / 1.6 / 2.2 keys | `DROP_RADIUS` |
| | life | Rings last | 40 / 100 / 160% | `DAMP`, `LEAK` |
| | trough | Between rings | 0 / 35 / 80% | `TROUGH` |
| Jelly press | size | Size | 1.3 / 1.9 / 3 keys | `RADIUS` |
| | squash | Squash | 0 / 100 / 160% | `FLAT` |
| | wobble | Wobble | 30 / 100 / 180% | 1 / `DRAG` |
| | stay | Stays for | 50 / 100 / 250% | `LIFE` |
| Sticky goo | size | Blob size | 60 / 100 / 150% | `BLOB_MIN`, `BLOB` |
| | thread | Thread width | 60 / 100 / 170% | `THREAD` |
| | snap | Time to snap | 40 / 100 / 250% | 1 / `THIN*` |
| | stay | Stays for | 30 / 100 / 400% | `SIT` |
| Ink bloom | size | Drop size | 75 / 100 / 140% | `DROP_RADIUS`, `DROP` |
| | creep | Spread | 30 / 100 / 150% | `CREEP` |
| | stay | Stays for | 40 / 100 / 200% | 1 / `FADE`, `DRY` |
| Paint splat | size | Blot size | 0.6 / 1 / 2 keys | `BLOT` |
| | drops | Flying drops | 0 / 6 / 10 | `DROPS` |
| | drip | Drip length | 0 / 2.2 / 4 keys | `DRIP` |
| | stay | Stays for | 40 / 100 / 300% | `DRY`, `DRY_SPREAD` |
| Bubbles | size | Largest bubble | 1.2 / 2.3 / 3.5 keys | `LARGE` |
| | rise | Rise | 40 / 100 / 200% | `RISE`, `LIFT` |
| | sway | Sway | 0 / 100 / 250% | `SWAY` |
| | spray | Spray | 0 / 1.5 / 3 keys | `SPRAY` |
| Frost | size | Arm length | 1.5 / 3 / 6 keys | `TAPPED` |
| | arms | Arms | 4 / 6 / 8 | inline 6 |
| | branch | Branches | 0 / 100 / 180% | `BRANCH` |
| | stay | Stays for | 50 / 100 / 300% | `STAND`, 1 / `THAW` |
| Vines | flower | Flower size | 60 / 100 / 250% | `FLOWER` |
| | leaves | Leaves | 0 / 100 / 200% | 1 / `LEAF_EVERY` |
| | wind | Winding | 0 / 100 / 180% | `WIND` |
| | stay | Stays for | 40 / 100 / 300% | `GREEN`, `WITHER` |
| Typing heat | size | Touch size | 1.4 / 2.1 / 2.8 keys | `TOUCH_RADIUS` |
| | heat | Heat per press | 60 / 100 / 200% | `TOUCH` |
| | spread | Spread | 0 / 100 / 300% | `SPREAD` |
| | stay | Stays warm | 40 / 100 / 180% | 1 / `COOL`, `RADIATE`, `DRAIN` |
| Firefly swarm | flies | Fireflies | 3 / 7 / 12 | `FLIES` |
| | scare | Scatter | 0 / 100 / 170% | `SCARE` |
| | ring | Lamp circle | 1 / 1.75 / 3 keys | `RING`, step 0.05 |
| | stay | Stays for | 30 / 100 / 400% | `STAY` |
| Footprints | stride | Step length | 70 / 100 / 170% | `STRIDE` |
| | pace | Haste | 50 / 100 / 200% | 1 / `PACE` |
| | prints | Prints last | 40 / 100 / 300% | `STEP_LIFE` |
| | glow | Key glow | 30 / 100 / 250% | `KEY_LIFE` |
| Tidal pull | height | Hill height | 50 / 100 / 150% | the whole hill |
| | width | Hill width | 60 / 100 / 180% | `HILL` |
| | slosh | Slosh | 40 / 100 / 200% | 1 / `DRAG` |
| | stay | Water stays | 40 / 100 / 300% | 1 / `EBB` |

- Ink bloom and Typing heat are simulations: `creep` and `spread` stop where the step stays stable. Longer `stay` must still end
  within 30 s; Typing heat is the closest.
- Water drop and Tidal pull are close when typing fast; a narrow, high hill sets Tidal pull apart.

### 5.5 Reactive, space and energy (`dial/reactive_energy.rs`)

| Effect | id | Label | Min / default / max | Today |
|---|---|---|---|---|
| Supernova | reach | Burst size | 2.5 / 4.6 / 8 keys | `REACH` |
| | torn | Ragged edge | 0 / 100 / 150% | inline 0.7 |
| | swell | Swell when held | 0 / 100 / 150% | inline 2.6 |
| | stay | Cloud stays | 30 / 100 / 250% | `LIFE` |
| Gravity well | size | Size | 60 / 100 / 140% | 2.5 + 3.0 |
| | arms | Arms | 1 / 2 / 4 | inline 2 |
| | wind | Winding | 0 / 100 / 200% | `WIND` |
| | dark | Dark around it | 0 / 100 / 100% | veil |
| Constellation | figure | Stars | 3 / 7 / 14 | `FIGURE` |
| | line | Line light | 0 / 42 / 80% | `LINE` |
| | walk | Walking light | On, Off | `WALK` |
| | stay | Stays for | 30 / 100 / 300% | `REST` |
| Warp | stars | Stars | 6 / 15 / 22 | `STARS` |
| | streak | Streaks | 0 / 100 / 200% | inline 0.26 |
| | push | Push per press | 40 / 100 / 250% | `PUSH` |
| | coast | Coasting | 40 / 100 / 300% | `COAST` |
| Meteor strike | path | Fall length | 4 / 9 / 14 keys | `PATH` |
| | trail | Trail | 40 / 100 / 250% | `TRAIL` |
| | crater | Crater size | 60 / 100 / 170% | inline |
| | stay | Crater glows | 30 / 100 / 250% | `CRATER` |
| Fireworks | sparks | Sparks | 5 / 11 / 20 | `SPARKS` |
| | reach | Burst size | 2 / 3.5 / 6 keys | `REACH` |
| | fall | Sparks fall | 0 / 100 / 250% | `GRAVITY` |
| | stay | Sparks glow | 50 / 100 / 200% | `BURN` |
| Sparks | sparks | Sparks | 3 / 8 / 16 | `TAP`, `RATE` with it |
| | held | While held | 0 / 100 / 100% | share of `RATE`, in strikes `STRIKE` apart; since schema 6 |
| | fall | Weight | 30 / 100 / 200% | `GRAVITY` |
| | bounce | Bounce | 0 / 50 / 85% | `BOUNCE` |
| | tail | Streaks | 0 / 100 / 250% | `TAIL` |
| Lightning | jag | Zigzag | 0 / 100 / 200% | `AMP` |
| | fork | Forks | 0 / 100 / 150% | inline |
| | second | Second stroke | On, Off | `SECOND` |
| | stay | Path stays | 0 / 100 / 250% | `PATH` |
| Shockwave | reach | Reach | 40 / 100 / 150% | `START` |
| | bend | Arrow shape | 0 / 100 / 200% | inline |
| | wake | Wake | 0 / 100 / 200% | inline |
| Portal | size | Ring size | 60 / 100 / 160% | inline |
| | bolts | Bolts | 50 / 100 / 140% | 1 / `EVERY` |
| | length | Bolt length | 1 / 2 / 4 keys | `LENGTH` |
| | stay | Stays open | 50 / 100 / 300% | `OPEN` |
| Dominoes | run | Keys that fall | 4 / 17 / 30 | `RUN` |
| | next | Between keys | 50 / 100 / 300% | `NEXT` |
| | lying | Light when down | 0 / 34 / 70% | inline 0.34 |
| | stay | Stays down | 30 / 100 / 400% | `LIE` |
| Echo | echoes | Echoes | 2 / 5 / 8 | `ECHOES` |
| | size | Size | 1.2 / 2.3 / 3.5 keys | `RADIUS` |
| | keep | Size kept | 60 / 86 / 100% | `SMALLER` |
| | gap | Between echoes | 50 / 100 / 250% | `HOP` |

- Gravity well shades the layers below, and black hides them in the mode Cover only: `dark` does nothing in another mode or
  alone. Its check runs in Cover over a white Still.
- Sparks: below 100, what follows the tap while the key is held comes in short strikes, one every `STRIKE` seconds, not
  as single sparks far apart, which look like a fault. 0 is the tap alone; the key stays lit.
- Supernova, Fireworks and Meteor strike all end in a round glow. `torn`, `fall` and `trail` keep them apart in presets.

### 5.6 Grounds (`dial/grounds.rs`)

Scenes added after 1.0.0, with their settings from the start: "Today" is the constant that 100 % stands for.

| Effect | id | Label | Min / default / max | Today |
|---|---|---|---|---|
| Dunes | ridges | Ridges | 2 / 3 / 5 | new |
| | creep | Creep | 20 / 100 / 400% | `CREEP`: 1 key in 20 s to 1 key a second |
| | shadow | Hard shadow | 0 / 100 / 100% | new: its edge is 3 to 0.4 keys wide |
| | gusts | Gusts | 0 / 100 / 300% | 1 / `GUST` |
| Marble | veins | Veins | 1 / 3 / 5 | new |
| | width | Vein width | 0.5 / 1 / 2 keys | new |
| | flow | Flow | 0 / 100 / 800% | `FLOW`: still to 1 key a second |
| | polish | Polish | 0 / 100 / 300% | `SHINE` |
| Weave | width | Band width | 1 / 3 / 5 keys | new: lying bands are two thirds as high, in whole rows |
| | slide | Slide | 0 / 100 / 500% | `SLIDE`: still to 1 key a second |
| | thread | Thread | On, Off | new |
| | contrast | Over and under | 0 / 50 / 100% | new |
| Daybreak | day | Length of a day | 35 / 100 / 1000% | `DAY`: 21 s to 10 min |
| | night | Night | 0 / 33 / 60% | share of a day; at 0 a short dusk is left |
| | sun | Sun size | 2 / 3.5 / 5 keys | new |
| | moon | Moon | On, Off | new |

### 5.7 Bodies (`dial/bodies.rs`)

Scenes added after 1.0.0, with their settings from the start. "Today" is the constant or field the setting feeds.

| Effect | id | Label | Min / default / max | Today |
|---|---|---|---|---|
| Silk ribbon | thick | Thickness | 1 / 1.6 / 3 keys | `thick` |
|  | swing | Rows it swings | 1 / 4 / 5 | `swing`; one row still sways by 0.3 |
|  | twists | Twists | 0 / 2 / 4 | `twists` |
|  | ribbons | Ribbons | 1 / 1 / 2 | `ribbons`; two make a braid |
| Koi | fish | Fish | 1 / 2 / 4 | `count` |
|  | length | Length | 3 / 4 / 6 keys | `length`, the width with it |
|  | rests | Rests | 0 / 100 / 300% | 1 / `AWAKE` |
|  | patches | Patches | 0 / 1 / 3 | `patches` |
| Butterflies | count | Butterflies | 1 / 3 / 5 | `count` |
|  | size | Wing size | 1.5 / 2 / 3 keys | `wing` |
|  | beats | Beats a minute | 20 / 65 / 100 | `beats`, at most `FASTEST` |
|  | sits | Sits down | 0 / 100 / 300% | 1 / `FLY` |
| Pendulum | swing | Time of a swing | 50 / 100 / 250% | `SWING`, at least `FASTEST` |
|  | size | Weight size | 1.5 / 2.5 / 4 keys | `radius` |
|  | rod | Rod | 0 / 25 / 100% | `rod` |
|  | trail | Trail | 0 / 100 / 300% | `TRAIL` |

- `FASTEST` keeps a key at 3 flashes a second or fewer at speed 4: a pendulum is never quicker than one swing a real second.

### 5.8 Stories in light and shadow (`dial/stage.rs`)

| Effect | id | Label | Min / default / max | Today |
|---|---|---|---|---|
| Eclipse | size | Disc size | 3 / 5 / 7 keys | |
| | crossing | Time to cross | 45 / 100 / 285% | `CROSSING` |
| | rim | Rim width | 0.6 / 1 / 2 keys | |
| | wait | Wait between | 0 / 6 / 30 s | |
| Searchlights | beams | Beams | 1 / 2 / 3 | |
| | width | Width at the top | 1.5 / 3 / 5 keys | |
| | lean | Widest lean | 40 / 100 / 140% | `LEAN` |
| | pause | Pause at the end | 0 / 0.4 / 2 s | |
| Equaliser | beat | Beats a minute | 50 / 100 / 140 | |
| | columns | Columns | 3 / 5 / 6 | |
| | bounce | Bounce | 0 / 50 / 100% | |
| | cap | Cap | On, Off | |
| | mirror | Mirrored | Off, On | |
| Night train | wait | Wait between | 1 / 6 / 60 s | |
| | coaches | Coaches | 2 / 5 / 10 | |
| | shine | Ground shine | 0 / 50 / 100% | |
| | ways | Both ways | On, Off | |

- A long wait is not a dark board: from 3 s on, the light of the next disc or train shows at the edge it comes from.
- `lean` above 100 also slows the swing, or three beams would pass a key too often. Seven columns are ragged on 15 keys.

### 5.9 Reactive, shapes (`dial/shapes.rs`)

Scenes made after this spec, with their settings from the start.

| Effect | id | Label | Min / default / max | What |
|---|---|---|---|---|
| Zip | reach | How far it opens | 3 / 15 / 15 keys | to each side; 15 is the whole row |
| | close | Time to close | 0.2 / 0.7 / 3 s | after the key is let go |
| | height | Rows that open | 1 / 3 / 5 | step 2: the row of the key is the middle one |
| | slider | Slider | 0 / 100 / 100% | its light; 0 is hidden |
| Falling blocks | width | Block width | 1 / 2 / 4 keys | step 0.5; whole columns that fill the board, so about |
| | fall | Speed of fall | 2 / 6 / 15 | rows a second at speed 1 |
| | stay | Blocks lie for | 1 / 6 / 20 s | from where they land to dark |
| | highest | Highest pile | 1 / 3 / 4 | rows; a higher pile may also be steeper |
| Paper fan | size | Size | 2 / 4 / 7 keys | step 0.5; from the key to the rim |
| | opening | Opening angle | 60 / 120 / 240 | degrees, step 10 |
| | ribs | Ribs | 3 / 5 / 9 | |
| | fold | Time to fold | 0.2 / 0.5 / 2 s | after the key is let go |
| Tug of war | push | Push of a key | 0.3 / 1 / 3 keys | |
| | drift | Back to middle | 1 / 3 / 15 s | with nobody typing; dark 2 s later |
| | glow | Glow of sides | 0 / 50 / 100% | 0 is the border alone, 100 two full halves |
| | jagged | Jagged border | 0 / 100 / 100% | 0 is a straight line |

## 6. Build plan

Nothing is compiled on the owner's PC. GitHub runs the checks: `effects.yml` on every push to `fx*` (core and effects), and `ci.yml`
on a draft pull request (window, daemon and xtask too).

### Part A: foundation, one worker, in this order

| Step | Does | Done when |
|---|---|---|
| A1 | The golden test and its files, before any other change; the first run prints the samples | green on Linux and Windows |
| A2 | `core/src/dial.rs`; the five files with an empty `ALL` for **every** effect, wired in `EffectKind::dials`; `settings` in `EffectSpec`; validation; schema 5; protocol 10; tests of files | core tests; schema 5 round trip; a look without settings is written as before |
| A3 | `Params` in all 60 `new` and `build`; limiter rule | golden test unchanged |
| A4 | Wave and Tide with their dials | golden test unchanged; contact sheets at the ends |
| A5 | The checks of section 4, over whatever is declared | green; a test dial that does nothing fails "Each dial shows" |
| A6 | The panel: `ui/customise/settings.slint`, `src/app/customise/settings.rs`, the row of Motion; UI tests and shots with 0, 3 and 6 dials at both sizes | `ci.yml` green; shots looked at |
| A7 | `settings` in `site/gen/effects.json`; the Effects page draws its controls from it and sends schema 5 | `site-check` green; Tide's rest shows |

The wasm preview reads files with `ProfileFile`, so it needs a rebuild and no code. No other work on scenes runs
during part A, because A3 touches every scene file.

### Part B: the scenes, three workers at the same time

| Batch | Owns | Effects |
|---|---|---|
| B1 | `dial/plain.rs`, `dial/space_fire.rs`, their scene files | 5 plain and 14 scenes |
| B2 | `dial/water_patterns.rs`, its scene files | 14 scenes, three of them under the WCAG check |
| B3 | `dial/reactive_slow.rs`, `dial/reactive_energy.rs`, their scene files | 24 scenes, a few lines each |

- **No merge conflicts:** the dials are not in `scene.rs`. A2 wires every effect once, so a batch only fills constants in files
  nobody else opens. `scene.rs`, `scene/mod.rs`, the shared helpers and `tests/` are closed to part B; a need there goes back to A.
- **Done when** every row of its tables exists, the golden test is unchanged, all checks are green, and the contact sheets of
  both ends were looked at. A range that had to change is changed in section 5 too.
- Each batch adds one or two preset files that need the new dials. Their rows in `preset_builtin.rs`, a shared file, come in part C.

### Part C: one worker, after B

New scenes (entries at the end of the blocks in `scene.rs`, listed in `SCENES_OF_5`, with dials from the start), the preset rows and, at the release, `dial/released.txt`.

### Docs

- **A:** `ARCHITECTURE.md` (IPC, Scenes, Profile file), `PRESETS.md` 1 and 2, `DESIGN.md` 5.3 and 7, `effects/src/scene/README.md` (how to declare a dial, the checks).
- **B:** the tables of section 5 only.
- **C:** `presets/README.md`, `PRESETS.md` 1.1.

## 7. Risks

- **Ranges are estimates**, from reading the code, not from seeing pictures. The checks find flashes and darkness, not ugliness; only the contact sheets show that.
- **Jumps while dragging** a dial that changes a cycle, as Speed does today. Handing the old state over is not planned.
- **Test time.** "Each dial shows" is 218 dials with up to two ends each. It stops early for nearly all, but the real time is
  known only after A5. If it is slow, raise `opt-level` for the effects crate in tests before cutting any sampling.
