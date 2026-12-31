# Lampkey switches

Some switch housings tint the LED light (a turquoise one turns white into cyan). Lampkey can
scale the red, green and blue of every frame by three gains so white looks white again. This folder
lists switches and the gains people measured for them. The app shows the list in the switch picker
on the page of each keyboard (click its name in the top bar); anyone can add a switch or a calibration with a pull
request.

The app cannot read which switch is installed (neither Wooting's SDKs nor Wootility expose it), so
you tell it. Design notes: [`docs/SWITCHES.md`](../docs/SWITCHES.md).

## 1. What is here

| Path | What | Who writes it |
|---|---|---|
| `<maker>/<slug>.json` | One switch and its calibrations. | You (pull request). |
| `index.json` | The list the app embeds and downloads: one entry per switch with the published gains and status. | `cargo xtask switches index` (you, or the bot after a merge). |
| `LICENSE` | CC0 1.0. | |

A switch with no calibration is **listed anyway**: users can say what they have, and you are
invited to calibrate it.

## 2. Calibrate a switch

1. Open Lampkey with your keyboard connected and click its name in the top bar to open its page. Next to
   **Switches**, use **Change** to pick your switch, then **Make white look white**.
2. Pick the block that looks most like plain white, three rounds; **Adjust by hand** fine-tunes it.
   Use a dark room, the keyboard at your usual angle, and look at the keys, not the screen.
3. **Save** keeps the result for your board only.
4. **Export** writes `<slug>.json` with your calibration (`how` is `eye-3x3` or `eye-manual`).
   Leave `author` empty to stay anonymous.

   The exported file is for your computer, not for this folder yet: its `id` is `yours/<slug>` and its name ends in "(calibrated)". CI refuses the maker `yours`, so change both before you share it (section 3).

Measured with a colorimeter or spectrometer? Set `"how": "meter"` and `"instrument"` to its name
(`"i1Display Pro"`) in the file; one meter calibration is enough to verify a switch.

## 3. Share it

1. Fork the repository.
2. **New switch:** put the file in `switches/<maker>/<slug>.json` and set its `id` to `<maker>/<slug>`
   (the path without `.json`) and its `name`, `maker` and `housing` to the switch's own: the export has
   `yours/<slug>` and a "(calibrated)" name. **Known switch:** do not send the exported file; copy only the
   calibration object from its `calibrations` array into the `calibrations` array of the existing file, and
   do not replace the others.
3. Leave `index.json` alone: a bot rewrites it on `main` after the merge. (If you have Rust,
   `cargo xtask switches check` runs the same checks as CI.)
4. Open a pull request with **one switch** and nothing else.
5. CI checks the files; a maintainer reads it and merges.

## 4. File format

```json
{
  "schema": 1, "id": "gateron/jade-pro", "name": "Jade Pro", "maker": "Gateron",
  "housing": "PC top, PA66 bottom", "wootility": "Gateron Jade Pro",
  "calibrations": [
    { "author": "example", "gains": [1.0, 0.8, 0.8], "how": "eye-3x3",
      "board": "wooting/60he-ansi", "date": "2026-12-21" }
  ]
}
```

(The gains are made up for the example.)

- `id` is `<maker>/<slug>`, each part 1 to 48 characters of `a-z`, `0-9` and `-`, and equal to the
  file's path without `.json`: `switches/gateron/magnetic-jade.json`.
- `name`, `maker`, `housing` (may be empty) and `wootility` (optional) are at most 64 characters.
  `wootility` is the name in Wootility's Switch Selector, only when you can confirm it there.
- A calibration: `gains` `[r, g, b]`, each 0.25 to 1.0 with the largest exactly 1.0; `how` is
  `eye-3x3`, `eye-manual` or `meter`; `board` is a layout id; `date` is `YYYY-MM-DD`.
- At most 32 calibrations and 8 KiB per file. LF line endings (`.gitattributes` does this).
- Do not guess gains. Only measured values go in a file.

## 5. Status

CI derives the published gains and the status from the calibrations. `gains` in `index.json` is
the per-channel median of all calibrations, scaled so the largest is 1.0.

| Status | When | Gains |
|---|---|---|
| `unmeasured` | No calibration. | none |
| `unverified` | One calibration, or several that disagree. | the median |
| `verified` | One `meter` calibration, or two different authors whose gains agree within 0.08 on every channel. | the median |

Authors compare without case or outer spaces; anonymous calibrations count as one author. A second
person's agreeing calibration is the most useful thing you can add.

## 6. What CI checks

`cargo xtask switches check` prints one line per problem, `switches/<path>: <what is wrong>`:

| Message | Fix |
|---|---|
| `a switch goes in <maker>/<slug>.json …` | Move the file to `switches/<maker>/<slug>.json`, lower case, no spaces or underscores. |
| `` `id` is "…" but the file is switches/…: they must match `` | Make the `id` and the path the same. |
| `the file is N bytes, over the 8192 byte limit` | Remove old calibrations of your own, or shorten the texts. |
| `not a valid switch file: …` | Broken JSON, a misspelt or unknown field, or a missing one. The message says where. |
| `gains must be three finite numbers from 0.25 to 1.0 with the largest at 1.0` | Export again; do not edit gains by hand. |
| `` `instrument` is required for a meter calibration and for no other `` | Add it for `meter`, remove it otherwise. |
| `` `date` must look like 2026-12-21 `` / `` `board` must be a layout id … `` | Fix the value. |
| `` the maker `yours` is reserved for files on your computer `` | You sent the exported file as it is. Move it to `switches/<maker>/<slug>.json` and set `id` (and `name`) as in section 3. |
| `switches/index.json is out of date: run …` | Run `cargo xtask switches index` and commit the result. |

## 7. Licence

Everything in this folder is released under [CC0 1.0](LICENSE), public domain. By opening a pull
request you agree that your file is released under CC0 and that you have the right to do so.
`author` is public in the repository; leave it empty to stay anonymous.
