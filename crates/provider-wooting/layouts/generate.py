#!/usr/bin/env python3
"""Generates layouts/wooting/<model>-<variant>.json. Run: python generate.py (from any folder).

The JSON files are the source `crates/brands` packs into the program; this script is how they were made, so a mapping fix
is one edit here plus a re-run. Keep `MODELS` in step with `src/models.rs`.

Sources (SDK tag v1.8.0 of https://github.com/WootingKb/wooting-rgb-sdk):
- SDK matrix picture, full-size and TKL boards (authoritative, cells exact):
  https://raw.githubusercontent.com/WootingKb/wooting-rgb-sdk/v1.8.0/resources/keyboard-matrix-rows-columns.png
- UwU matrix picture (authoritative): .../v1.8.0/resources/uwu-matrix.png, lightbar order from README.md
- 60HE family and 80HE cells (not in the SDK; taken from OpenRGB's per-model matrix maps, framebuffer
  index = row * 21 + col, so cells are SDK (row, col)):
  https://gitlab.com/CalcProgrammer1/OpenRGB/-/raw/master/Controllers/WootingKeyboardController/RGBController_WootingKeyboard.cpp
- Layout variants per model and the split space bar (2.75u + 1.25u + 2.25u) from wooting.io product and
  quickstart pages (60HE v2 ANSI/ISO, regular/split; 80HE ANSI/ISO/JIS).
- Where the keys sit and what their caps say: Wooting's own front pictures of the 60HE, 60HE v2, 80HE and Two HE, with
  and without caps (<https://wooting.io/wooting-80he> and the pages of the others; the caps of the ISO and JIS boards:
  <https://wooting.io/quickstart/keyboard/wooting-80he/prebuilt>). The positions are measured on the switches of the
  pictures without caps, to 0.02u. The One and the Two: photos of reviews
  (<https://www.techpowerup.com/review/wooting-one/3.html>, <https://hardzone.es/reviews/teclados/wooting-two>).

Guesses are marked `guess:` below; `cargo xtask layouts` draws and checks every file.
"""

import json
import pathlib

OUT = pathlib.Path(__file__).resolve().parent / "wooting"

ANSI, ISO, JIS, ANSI_SPLIT, ISO_SPLIT = "ANSI", "ISO", "JIS", "ANSI_SPLIT", "ISO_SPLIT"
SLUG = {ANSI: "ansi", ISO: "iso", JIS: "jis", ANSI_SPLIT: "ansi-split", ISO_SPLIT: "iso-split"}
LABEL = {
    ANSI: "ANSI",
    ISO: "ISO",
    JIS: "JIS",
    ANSI_SPLIT: "ANSI, split space bar",
    ISO_SPLIT: "ISO, split space bar",
}

# (slug, name, family, variants). Order and names follow wooting-usb.c.
MODELS = [
    ("one", "Wooting One", "tkl", [ANSI, ISO]),
    ("two", "Wooting Two", "full", [ANSI, ISO]),
    ("two-le", "Wooting Two Lekker Edition", "full", [ANSI, ISO]),
    ("two-he", "Wooting Two HE", "full", [ANSI, ISO]),
    ("two-he-arm", "Wooting Two HE (ARM)", "full", [ANSI, ISO]),
    ("60he", "Wooting 60HE", "60", [ANSI, ISO]),
    ("60he-arm", "Wooting 60HE (ARM)", "60", [ANSI, ISO]),
    ("60he-plus", "Wooting 60HE+", "60", [ANSI, ISO]),
    ("60he-v2", "Wooting 60HE V2", "60", [ANSI, ISO, ANSI_SPLIT, ISO_SPLIT]),
    ("80he", "Wooting 80HE", "80", [ANSI, ISO, JIS]),
    ("uwu", "Wooting UwU", "uwu", [ANSI]),
    ("uwu-rgb", "Wooting UwU RGB", "uwu", [ANSI]),
]

# The lights under the space bar, per board: the numbers n of the slots `Space.n`, left to right, each at
# matrix cell (5, 3 + n). Cell (5, 6) is the switch's own. Each light gets an equal part of the bar; `Space`
# stays the physical key (docs/SPACE-LEDS.md). Boards not listed have one `Space` key.
# Four: two each side of the switch, none at (5, 6). Confirmed on a 60HE+ ANSI (owner, 2026-12-22); for the
# other boards from wooting.io/wooting-80he's FAQ ("similar to the 60HE") and OpenRGB's LED map.
FOUR = (1, 2, 4, 5)
FIVE = (1, 2, 3, 4, 5)  # unconfirmed
SPACE_BAR_LEDS = {
    "60he": FOUR,
    "60he-arm": FOUR,
    "60he-plus": FOUR,  # ANSI checked on the board; ISO not
    "60he-v2": FIVE,  # no source states a count
    "80he": FOUR,
    "80he-jis": FIVE,  # Wooting states two lights, but not their cells
}

LETTERS = "QWERTYUIOP"
HOME = "ASDFGHJKL"
BOTTOM = "ZXCVBNM"


def digit_labels():
    return [(f"Digit{d}", str(d)) for d in list(range(1, 10)) + [0]]


class Board:
    """Collects keys; `cell` maps a key id to its matrix cell for the current family."""

    def __init__(self):
        self.keys = []

    def add(self, key, label, x, y, w, h, cell):
        self.keys.append((key, label, x, y, w, h, cell))

    def add_space_bar(self, x, y, w, bar):
        """The space bar: one `Space` key, or with `bar` lights one slot `Space.n` per light, sharing the bar
        equally. The slot at the middle (or right of it) carries the legend."""
        if not bar:
            self.add("Space", "Space", x, y, w, 1, (5, 6))
            return
        sw = w / len(bar)
        for i, n in enumerate(bar):
            label = "Space" if i == len(bar) // 2 else ""
            self.add(f"Space.{n}", label, round(x + i * sw, 4), y, round(sw, 4), 1, (5, 3 + n))


# What the caps right of the space bar say after `Alt`, left to right, at cells (5, 11) on.
WIN, MENU = ("MetaRight", "Win"), ("ContextMenu", "Menu")
FN, CTRL = ("Fn", "Fn"), ("ControlRight", "Ctrl")
RIGHT_KEYS = {
    "tkl": [WIN, FN, CTRL],
    "full": [WIN, FN, CTRL],
    "60": [MENU, CTRL, FN],
    "80": [CTRL, FN],
}
# The Two HE has a Menu cap where the One and the Two have the Windows key.
RIGHT_KEYS_OF = {"two-he": [MENU, FN, CTRL], "two-he-arm": [MENU, FN, CTRL]}


def main_block(b, fam, var, y0, bar, right):
    """Rows 1..5 of the alpha block (x in key units, y0 = y of the number row). Cells per family; `right` as in
    `RIGHT_KEYS` (JIS has its own)."""
    split = var in (ANSI_SPLIT, ISO_SPLIT)
    iso = var in (ISO, ISO_SPLIT, JIS)
    jis = var == JIS
    ec = 14 if fam == "80" else 13  # matrix col of Backspace, ANSI \, Enter, right Shift
    yen = fam == "80" and jis

    # Row 1: number row. 60% boards put Escape where ` sits.
    if fam == "60":
        b.add("Escape", "Esc", 0, y0, 1, 1, (1, 0))
    elif jis:
        b.add("Backquote", "半全", 0, y0, 1, 1, (1, 0))
    else:
        b.add("Backquote", "`", 0, y0, 1, 1, (1, 0))
    for i, (kid, lab) in enumerate(digit_labels()):
        b.add(kid, lab, 1 + i, y0, 1, 1, (1, 1 + i))
    b.add("Minus", "-", 11, y0, 1, 1, (1, 11))
    b.add("Equal", "^" if jis else "=", 12, y0, 1, 1, (1, 12))
    if yen:
        b.add("IntlYen", "¥", 13, y0, 1, 1, (1, 13))
        b.add("Backspace", "Bksp", 14, y0, 1, 1, (1, ec))
    else:
        b.add("Backspace", "Bksp", 13, y0, 2, 1, (1, 13 if fam != "80" else ec))

    # Row 2
    y = y0 + 1
    b.add("Tab", "Tab", 0, y, 1.5, 1, (2, 0))
    for i, ch in enumerate(LETTERS):
        b.add(f"Key{ch}", ch, 1.5 + i, y, 1, 1, (2, 1 + i))
    b.add("BracketLeft", "@" if jis else "[", 11.5, y, 1, 1, (2, 11))
    b.add("BracketRight", "[" if jis else "]", 12.5, y, 1, 1, (2, 12))
    if not iso:
        b.add("Backslash", "\\", 13.5, y, 1.5, 1, (2, ec))

    # Row 3
    y = y0 + 2
    b.add("CapsLock", "英数" if jis else "Caps", 0, y, 1.75, 1, (3, 0))
    for i, ch in enumerate(HOME):
        b.add(f"Key{ch}", ch, 1.75 + i, y, 1, 1, (3, 1 + i))
    b.add("Semicolon", ";", 10.75, y, 1, 1, (3, 10))
    b.add("Quote", ":" if jis else "'", 11.75, y, 1, 1, (3, 11))
    if iso:
        b.add("Backslash", "]" if jis else "#", 12.75, y, 1, 1, (3, 12))
        # guess: ISO/JIS Enter lights its lower cell (3, 13|14), the ANSI `\` cell (2, 13|14) stays unused.
        # The upper 0.25u of the tall Enter is cut so the bounding rect does not overlap `#`.
        b.add("Enter", "Enter", 13.75, y - 1, 1.25, 2, (3, ec))
    else:
        b.add("Enter", "Enter", 12.75, y, 2.25, 1, (3, ec))

    # Row 4
    y = y0 + 3
    if iso and not jis:
        b.add("ShiftLeft", "Shift", 0, y, 1.25, 1, (4, 0))
        b.add("IntlBackslash", "<", 1.25, y, 1, 1, (4, 1))
    else:
        b.add("ShiftLeft", "Shift", 0, y, 2.25, 1, (4, 0))
    for i, ch in enumerate(BOTTOM):
        b.add(f"Key{ch}", ch, 2.25 + i, y, 1, 1, (4, 2 + i))
    b.add("Comma", ",", 9.25, y, 1, 1, (4, 9))
    b.add("Period", ".", 10.25, y, 1, 1, (4, 10))
    b.add("Slash", "/", 11.25, y, 1, 1, (4, 11))
    if jis:
        b.add("IntlRo", "ろ", 12.25, y, 1, 1, (4, 13))
        b.add("ShiftRight", "Shift", 13.25, y, 1.75, 1, (4, ec))
    else:
        b.add("ShiftRight", "Shift", 12.25, y, 2.75, 1, (4, ec))

    # Row 5: bottom row. Cells 4..8 on 60/80% boards are under the space bar (SPACE_BAR_LEDS). The
    # full-size/TKL SDK picture has no LEDs there (cells 3, 4, 5, 7, 8, 9 are blank), so those boards keep one
    # `Space` key. Split-space layouts: which lights belong to which half is undocumented, so no slots.
    y = y0 + 4
    b.add("ControlLeft", "Ctrl", 0, y, 1.25, 1, (5, 0))
    win = 1 if jis else 1.25
    b.add("MetaLeft", "Win", 1.25, y, win, 1, (5, 1))
    b.add("AltLeft", "Alt", 1.25 + win, y, 1.25, 1, (5, 2))
    if jis:
        # guess: the cells right of the bar run on from left to right, as on every other board; OpenRGB marks
        # (5, 3) and (5, 9) as the keys only this variant has.
        b.add("NonConvert", "無変換", 3.5, y, 1, 1, (5, 3))
        b.add_space_bar(4.5, y, 4.5, bar)
        b.add("Convert", "変換", 9, y, 1.25, 1, (5, 9))
        b.add("KanaMode", "かな", 10.25, y, 1.25, 1, (5, 10))
        b.add("AltRight", "Alt", 11.5, y, 1.25, 1, (5, 11))
        b.add("Fn", "Fn", 12.75, y, 1, 1, (5, 12))
    else:
        if split:
            # Three keys, 2.75u + 1.25u + 2.25u; the middle cap says "...". guess: cells (5,5), (5,6), (5,7); the
            # middle key's id and which of the under-space lights belong to which half are not documented.
            b.add("SpaceLeft", "Space", 3.75, y, 2.75, 1, (5, 5))
            b.add("Vendor1", "...", 6.5, y, 1.25, 1, (5, 6))
            b.add("SpaceRight", "Space", 7.75, y, 2.25, 1, (5, 7))
        else:
            b.add_space_bar(3.75, y, 6.25, bar)
        for i, (kid, lab) in enumerate([("AltRight", "Alt")] + right):
            b.add(kid, lab, 10 + 1.25 * i, y, 1.25, 1, (5, 10 + i))


def f_row_standard(b, y, cols):
    """Esc + F1..F12 with the usual gaps (full size and TKL). `cols` = cells of Esc then F1..F12."""
    b.add("Escape", "Esc", 0, y, 1, 1, cols[0])
    for i in range(12):
        x = 2 + i + 0.5 * (i // 4)
        b.add(f"F{i + 1}", f"F{i + 1}", x, y, 1, 1, cols[i + 1])


def nav_cluster(b, y_top, x0=15.25):
    """Insert/Home/PageUp, Delete/End/PageDown (cells from the SDK picture) and the arrows."""
    for i, (kid, lab) in enumerate([("Insert", "Ins"), ("Home", "Home"), ("PageUp", "PgUp")]):
        b.add(kid, lab, x0 + i, y_top, 1, 1, (1, 14 + i))
    for i, (kid, lab) in enumerate([("Delete", "Del"), ("End", "End"), ("PageDown", "PgDn")]):
        b.add(kid, lab, x0 + i, y_top + 1, 1, 1, (2, 14 + i))
    b.add("ArrowUp", "↑", x0 + 1, y_top + 3, 1, 1, (4, 15))
    b.add("ArrowLeft", "←", x0, y_top + 4, 1, 1, (5, 14))
    b.add("ArrowDown", "↓", x0 + 1, y_top + 4, 1, 1, (5, 15))
    b.add("ArrowRight", "→", x0 + 2, y_top + 4, 1, 1, (5, 16))


# The number row of the One and the Two boards lies this far under the top of the F row: 0.31u between the two rows,
# measured on Wooting's picture of the Two HE; the photos of the One and the Two show the same.
FULL_ROW_1 = 1.3


def build_full(var, numpad, right):
    b = Board()
    y1 = FULL_ROW_1
    cells = [(0, 0)] + [(0, 2 + i) for i in range(12)]
    f_row_standard(b, 0, cells)
    b.add("PrintScreen", "Prt", 15.25, 0, 1, 1, (0, 14))
    b.add("Pause", "Pau", 16.25, 0, 1, 1, (0, 15))
    if numpad:
        b.add("ScrollLock", "Scr", 17.25, 0, 1, 1, (0, 16))
    else:
        b.add("Vendor4", "Mode", 17.25, 0, 1, 1, (0, 16))  # the One has no numpad to put it over
    main_block(b, "full", var, y1, (), right)
    nav_cluster(b, y1)
    width = 18.25
    if numpad:
        width = 22.5
        # A1..A3 (profile keys) and Mode above the numpad: SDK picture cells (0,17..20).
        for i, (kid, lab) in enumerate([("Vendor1", "A1"), ("Vendor2", "A2"), ("Vendor3", "A3"), ("Vendor4", "Mode")]):
            b.add(kid, lab, 18.5 + i, 0, 1, 1, (0, 17 + i))
        b.add("NumLock", "Num", 18.5, y1, 1, 1, (1, 17))
        b.add("NumpadDivide", "/", 19.5, y1, 1, 1, (1, 18))
        b.add("NumpadMultiply", "*", 20.5, y1, 1, 1, (1, 19))
        b.add("NumpadSubtract", "-", 21.5, y1, 1, 1, (1, 20))
        for r, row in enumerate([(7, 8, 9), (4, 5, 6), (1, 2, 3)]):
            for c, n in enumerate(row):
                b.add(f"Numpad{n}", str(n), 18.5 + c, y1 + 1 + r, 1, 1, (2 + r, 17 + c))
        b.add("NumpadAdd", "+", 21.5, y1 + 1, 1, 2, (2, 20))
        b.add("NumpadEnter", "Ent", 21.5, y1 + 3, 1, 2, (4, 20))
        b.add("Numpad0", "0", 18.5, y1 + 4, 2, 1, (5, 18))
        b.add("NumpadDecimal", ".", 20.5, y1 + 4, 1, 1, (5, 19))
    return b, [width, y1 + 5]


def build_60(var, bar, right):
    b = Board()
    main_block(b, "60", var, 0, bar, right)
    return b, [15, 5]


def build_80(var, bar, right):
    b = Board()
    # Matrix cols are the physical columns on this 17-column board: F1..F8 at cols 1..8, none at 9.
    b.add("Escape", "Esc", 0, 0, 1, 1, (0, 0))
    for i in range(12):
        col = 1 + i if i < 8 else 2 + i
        b.add(f"F{i + 1}", f"F{i + 1}", 1.25 + i + 0.25 * (i // 4), 0, 1, 1, (0, col))
    b.add("Vendor1", "Mode", 14, 0, 1, 1, (0, 14))
    b.add("PrintScreen", "Prt", 15.25, 0, 1, 1, (0, 15))
    b.add("Pause", "Pau", 16.25, 0, 1, 1, (0, 16))
    main_block(b, "80", var, 1.25, bar, right)
    for i, (kid, lab) in enumerate([("Insert", "Ins"), ("PageUp", "PgUp")]):
        b.add(kid, lab, 15.25 + i, 1.25, 1, 1, (1, 15 + i))
    for i, (kid, lab) in enumerate([("Delete", "Del"), ("PageDown", "PgDn")]):
        b.add(kid, lab, 15.25 + i, 2.25, 1, 1, (2, 15 + i))
    b.add("ArrowUp", "↑", 15.25, 4.25, 1, 1, (4, 15))
    b.add("ArrowLeft", "←", 14.25, 5.25, 1, 1, (5, 14))
    b.add("ArrowDown", "↓", 15.25, 5.25, 1, 1, (5, 15))
    b.add("ArrowRight", "→", 16.25, 5.25, 1, 1, (5, 16))
    return b, [17.25, 6.25]


def build_uwu():
    b = Board()
    # Three analog keys (yellow in the SDK picture); the blue digital buttons have no LED.
    for i, col in enumerate([1, 3, 5]):
        b.add(f"Vendor{i + 1}", str(i + 1), col, 2, 1, 1, (2, col))
    # Lightbar, in the SDK README order, ids Grid0..Grid13.
    bar = [(0, 0), (0, 2), (0, 4), (0, 6), (1, 6), (2, 6), (3, 6), (4, 5), (4, 4), (4, 2), (4, 1), (3, 0), (2, 0), (1, 0)]
    for n, (r, c) in enumerate(bar):
        b.add(f"Grid{n}", f"L{n + 1}", c, r, 1, 1, (r, c))
    return b, [7, 5]


def write(slug, name, fam, var):
    bar = SPACE_BAR_LEDS.get(f"{slug}-jis" if var == JIS else slug, ())
    right = RIGHT_KEYS_OF.get(slug, RIGHT_KEYS.get(fam))
    if fam == "tkl":
        b, size = build_full(var, False, right)
    elif fam == "full":
        b, size = build_full(var, True, right)
    elif fam == "60":
        b, size = build_60(var, bar, right)
    elif fam == "80":
        b, size = build_80(var, bar, right)
    else:
        b, size = build_uwu()
    lid = f"wooting/{slug}-{SLUG[var]}"
    lines = []
    for key, label, x, y, w, h, (r, c) in b.keys:
        lines.append(
            "    { "
            + f'"id": {json.dumps(key)}, "label": {json.dumps(label, ensure_ascii=False)}, '
            + f'"rect": [{x:g}, {y:g}, {w:g}, {h:g}], "matrix": [{r}, {c}]'
            + " }"
        )
    text = (
        "{\n"
        f'  "id": "{lid}",\n'
        f'  "name": {json.dumps(f"{name} ({LABEL[var]})")},\n'
        f'  "model": {json.dumps(name)},\n'
        f'  "variant": "{var}",\n'
        f'  "verified": {"true" if lid in VERIFIED else "false"},\n'
        f'  "size": [{size[0]:g}, {size[1]:g}],\n'
        '  "keys": [\n' + ",\n".join(lines) + "\n  ]\n}\n"
    )
    (OUT / f"{slug}-{SLUG[var]}.json").write_text(text, encoding="utf-8", newline="\n")


# Layouts confirmed key by key on real hardware by a user.
VERIFIED = {
    "wooting/60he-plus-ansi",  # owner's board, 2026-12-20
}


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for old in OUT.glob("*.json"):
        old.unlink()
    for slug, name, fam, variants in MODELS:
        for var in variants:
            write(slug, name, fam, var)


if __name__ == "__main__":
    main()
