//! What the `Fn` layer of a Wooting holds, the colours its user gave it and the profile it is on, asked of the board on
//! its own HID interface (usage page `FF55`) the way Wootility asks when it opens. Learnt by reading what the web
//! Wootility does and public notes on the protocol (<https://github.com/eng1n88r/wooting/blob/main/docs/protocol.md>,
//! <https://github.com/OpenKeyboard-Pr0ject/openkeyboard/blob/main/docs/wooting.md>); no code of them is used.
//!
//! What a command tells of a profile is what that profile has saved: a change tried in Wootility and not saved there
//! is not in it.
//!
//! A profile's distances are not read: the notes give millimetres for a travel of 4.0 mm, seen on boards with one kind
//! of switch, and the board's switches are not asked about.
//!
//! A question is a feature report: report id 1, `D1 DA`, the command, and a parameter of 4 bytes. The answer is an
//! input report: report id, `D1 DA`, the command, a status, the length of the body (2 bytes), the body. Numbers are
//! little endian. Only the commands of [`Command`] exist here, and each of them only reads.

use std::{collections::BTreeMap, error, fmt, io};

use led_core::{
    BoardProfile, FnInterface, FnLayer, FnLight, FnUse, HidPort, KeyMap, KeySetup, KeyUse,
    RapidTrigger, Rgb, effect::MAX_NAME_CHARS, text::valid_text,
};

pub const FN_INTERFACE: FnInterface = FnInterface {
    hid: crate::vendor_hid::HID,
    read,
    read_keys,
    read_maps,
    read_profile,
};

const MAGIC: [u8; 2] = [0xD1, 0xDA];
/// Report id, magic, command, status, length.
const HEADER: usize = 7;

/// The layer `Fn 1` opens. 0 is the one without `Fn`.
const FN_LAYER: u32 = 1;

/// Stands for "no profile": the maps for all of them.
const ALL_PROFILES: u32 = 0xFFFF;

/// The rows and columns of a layer as the firmware sends it, for every board.
const ROWS: usize = 6;
const COLUMNS: usize = 21;
/// The colours of a layer come in two halves.
const HALF: usize = ROWS / 2;
/// No board has as many profiles of one kind.
const PROFILES: u8 = 16;
/// The profiles a board keeps itself have a key each, `P1` to `P4`.
const PROFILE_KEYS: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Command {
    ActiveProfile = 11,
    /// The settings of a profile: actuation, rapid trigger, Tachyon mode.
    ProfileSettings = 39,
    /// What the keys of a profile do on a gamepad.
    GamepadKeys = 40,
    /// The light of a profile: its brightness and its effects. The notes name it `GetRgbProfileCore`.
    ProfileLight = 50,
    /// The keys of a profile that do more than one thing, from the one with the number in the third byte on.
    AdvancedKeys = 52,
    /// The name, the colour and the icon of a profile.
    ProfileLooks = 55,
    /// The keys of a profile that have rapid trigger on their own.
    OwnRapidTrigger = 61,
    /// Half the colours of a layer of a profile: empty when it has none.
    LayerColours = 57,
    /// A layer of a profile, before firmware 2.15: one byte a key.
    ProfileBytes = 48,
    /// The same for all profiles.
    GlobalBytes = 89,
    /// A layer of a profile, from firmware 2.15 on ("Remap v2"): one 64-bit binding a key.
    ProfileBindings = 90,
    /// The same for all profiles.
    GlobalBindings = 91,
}

/// What a key is bound to. 0: nothing, which leaves the key as it is on the layer below.
type Binding = u64;

/// The active profile, as the commands for bindings take it, and as the one for colours does. The second byte of the
/// answer tells a profile linked to a program from one of the board.
fn active_profile(port: &mut dyn HidPort) -> io::Result<(u32, u32)> {
    let active = ask(port, Command::ActiveProfile, 0)?.ok_or(io::ErrorKind::Unsupported)?;
    let byte = |at: usize| u32::from(active.get(at).copied().unwrap_or(0));
    Ok((byte(0) | byte(1) << 8, byte(0) | byte(1) << 24))
}

/// The board is on another profile than the one that was being read.
#[derive(Debug)]
struct Changed;

impl fmt::Display for Changed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the profile changed while it was read")
    }
}

impl error::Error for Changed {}

fn is_changed(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|e| e.is::<Changed>())
}

/// Runs `read` for the active profile, and drops what it read when the board is on another one by then ([`Changed`]).
fn of_the_active_profile<T>(
    port: &mut dyn HidPort,
    read: impl FnOnce(&mut dyn HidPort, (u32, u32)) -> io::Result<T>,
) -> io::Result<T> {
    let profile = active_profile(port)?;
    let out = read(port, profile)?;
    if active_profile(port)? != profile {
        return Err(io::Error::other(Changed));
    }
    Ok(out)
}

/// Reads what the keys of the active profile do, without `Fn` and with it, and then the profile's own settings. Each
/// part is read on its own: what fails of one leaves the other. A board that changes its profile meanwhile is read once
/// more, all of it, as the maps are then of one it has left.
fn read_keys(port: &mut dyn HidPort) -> io::Result<KeySetup> {
    match read_setup(port) {
        Err(e) if is_changed(&e) => read_setup(port),
        read => read,
    }
}

fn read_setup(port: &mut dyn HidPort) -> io::Result<KeySetup> {
    let mut setup = read_maps(port)?;
    setup.details = read_details(port, setup.profile, &mut setup.missed)?;
    Ok(setup)
}

/// The first part of [`read_keys`] alone.
fn read_maps(port: &mut dyn HidPort) -> io::Result<KeySetup> {
    let mut setup = KeySetup::default();
    of_the_active_profile(port, |port, (own, number)| {
        setup.profile = number;
        setup.keys = noted(maps(port, own), &mut setup.missed)?;
        Ok(())
    })?;
    Ok(setup)
}

/// The keys of a profile, without `Fn` and with it. `None`: the firmware gives neither form of its map.
fn maps(port: &mut dyn HidPort, profile: u32) -> io::Result<Option<(KeyMap, KeyMap)>> {
    for form in FORMS {
        let Some(rows) = layer(port, form, profile, 0)? else {
            continue;
        };
        let mut with_fn = layer(port, form, profile, FN_LAYER)?.unwrap_or_default();
        // The two layers of a board are never the same, so the second answer is in doubt: see `both`.
        if with_fn == rows
            && let Some(again) = layer(port, form, profile, FN_LAYER)?
        {
            with_fn = again;
        }
        let uses = |rows: &[Vec<Binding>]| cells(rows, |_, _, &binding| key_use(binding));
        return Ok(Some((uses(&rows), uses(&with_fn))));
    }
    Ok(None)
}

/// The name of the profile `id` and what it has on, as the profile has it saved. What the board does not tell is left
/// out. The name and the settings come first, and count only while the board is on that profile before and after them.
/// The facts that take more questions follow in what time is left of the exchange, each lost alone: they are asked of
/// the profile by its index, whichever is active by then. `None`: the board did not say that it stayed on the profile.
/// An error: it said that it did not ([`Changed`]), or the reading is called off.
fn read_details(
    port: &mut dyn HidPort,
    id: u32,
    missed: &mut bool,
) -> io::Result<Option<BoardProfile>> {
    let first = of_the_active_profile(port, |port, (profile, number)| {
        if number != id {
            return Err(io::Error::other(Changed));
        }
        let looks = noted(ask(port, Command::ProfileLooks, profile), missed)?;
        let settings = noted(ask(port, Command::ProfileSettings, profile), missed)?;
        Ok((profile, looks, settings))
    });
    let first = match first {
        Err(e) if is_changed(&e) => return Err(e),
        first => noted(first.map(Some), missed)?,
    };
    let Some((profile, looks, settings)) = first else {
        return Ok(None);
    };
    // Field 1 of the answer. A number that is not in it is 0.
    let settings = settings.as_deref().and_then(|body| message(body, 1));
    let on = |field| settings.is_some_and(|s| number(s, field).is_some_and(|n| n != 0));
    let rapid_trigger = if on(3) {
        RapidTrigger::On
    } else if settings.is_some()
        && noted(ask(port, Command::OwnRapidTrigger, profile), missed)?
            .is_some_and(|b| has_keys(&b))
    {
        RapidTrigger::SomeKeys
    } else {
        RapidTrigger::Off
    };
    let gamepad = noted(ask(port, Command::GamepadKeys, profile), missed)?;
    // SOCD can take the most questions, but its list ends at the board's own count, long before the time does with a
    // board that answers. The light is asked after every fact that was there before it: one that is slow to be told, or
    // not told at all, takes nothing from them.
    let socd = noted(has_socd(port, profile).map(Some), missed)? == Some(true);
    let light = noted(ask(port, Command::ProfileLight, profile), missed)?;
    Ok(Some(BoardProfile {
        id,
        name: profile_name(looks.as_deref(), profile),
        rapid_trigger,
        socd,
        gamepad: gamepad.is_some_and(|body| is_mapped(&body)),
        tachyon: on(5),
        brightness: light.as_deref().and_then(brightness),
    }))
}

/// How bright the profile is, of 255: field 1 of field 1 of its light. `None`: not told, or no such amount. The
/// firmware writes a 0 out too, so a number that is not there is not 0.
fn brightness(light: &[u8]) -> Option<u8> {
    u8::try_from(number(message(light, 1)?, 1)?).ok()
}

/// The name in the looks of a profile (field 1), if it may be shown. A profile without one that the board keeps itself
/// is called after its key; one linked to a program has none.
fn profile_name(looks: Option<&[u8]>, profile: u32) -> String {
    let name = looks.and_then(|body| message(body, 1));
    let name = name.and_then(|name| std::str::from_utf8(name).ok());
    match name.map(str::trim) {
        Some(name) if valid_text(name, 1, MAX_NAME_CHARS) => name.to_owned(),
        _ if profile < PROFILE_KEYS => format!("P{}", profile + 1),
        _ => String::new(),
    }
}

/// Whether a group of keys with rapid trigger (field 1) has a key in it (field 1 of the group), by its place.
fn has_keys(body: &[u8]) -> bool {
    let groups = rows(body).unwrap_or_default();
    groups
        .into_iter()
        .any(|group| lists_a_key(group, 1, is_place))
}

/// Whether a gamepad button has a key: the list of them is field 1 of field 2 of field 1.
fn is_mapped(body: &[u8]) -> bool {
    let mapping = message(body, 1).and_then(fields).unwrap_or_default();
    mapping
        .into_iter()
        .any(|field| matches!(field, (2, Value::Bytes(list)) if lists_a_key(list, 1, is_mapping)))
}

/// Whether the repeated numbers of this field, packed or not, have one at least that `is_key` takes. A packed list
/// that ends inside a number has none.
fn lists_a_key(body: &[u8], field: u64, is_key: fn(u64) -> bool) -> bool {
    fields(body).is_some_and(|fields| {
        fields.into_iter().any(|f| match f {
            (n, Value::Number(value)) => n == field && is_key(value),
            (n, Value::Bytes(packed)) => {
                n == field && varints(packed).is_some_and(|all| all.into_iter().any(is_key))
            }
        })
    })
}

/// A matrix place, as the firmware writes it: `row << 5 | column`.
fn is_place(at: u64) -> bool {
    at >> 5 < ROWS as u64 && at & 0x1F < COLUMNS as u64
}

/// A key of a gamepad mapping: the button it stands for in the high byte, its place in the low one.
fn is_mapping(key: u64) -> bool {
    (1..=0xFF).contains(&(key >> 8)) && is_place(key & 0xFF)
}

/// Whether a pair of keys has SOCD. The board tells its advanced keys (field 1) a few at a time, and how many there are
/// (field 3); it can have no more than a layer has places.
fn has_socd(port: &mut dyn HidPort, profile: u32) -> io::Result<bool> {
    let places = ROWS * COLUMNS;
    let mut seen = 0;
    while seen < places {
        let param = profile | (seen as u32) << 16;
        let body = ask(port, Command::AdvancedKeys, param)?.unwrap_or_default();
        let keys = rows(&body).ok_or_else(nonsense)?;
        if keys.iter().any(|key| is_socd_pair(key)) {
            return Ok(true);
        }
        seen += keys.len();
        if keys.is_empty() || number(&body, 3).is_none_or(|total| seen as u64 >= total) {
            break;
        }
    }
    Ok(false)
}

/// Whether an advanced key is one of an SOCD pair: its setup (field 5) names another key (field 1 of it) than its own
/// (field 8), both by matrix place. Both have to be there: the firmware writes a place 0 out too.
fn is_socd_pair(key: &[u8]) -> bool {
    let Some(setup) = message(key, 5) else {
        return false;
    };
    let (Some(other), Some(own)) = (number(setup, 1), number(key, 8)) else {
        return false;
    };
    own != other && is_place(own) && is_place(other)
}

/// The message or the text in this field.
fn message(body: &[u8], field: u64) -> Option<&[u8]> {
    fields(body)?.into_iter().find_map(|f| match f {
        (n, Value::Bytes(inner)) if n == field => Some(inner),
        _ => None,
    })
}

/// The number in this field.
fn number(body: &[u8], field: u64) -> Option<u64> {
    fields(body)?.into_iter().find_map(|f| match f {
        (n, Value::Number(value)) if n == field => Some(value),
        _ => None,
    })
}

/// Which profile the board is on, with the mark of one linked to a program.
fn read_profile(port: &mut dyn HidPort) -> io::Result<u32> {
    active_profile(port).map(|(_, number)| number)
}

/// A part of the layer that could not be read counts as one the board does not give: what the other part tells is
/// still shown. An error: the reading is called off, which ends it.
fn part<T>(read: io::Result<Option<T>>) -> io::Result<Option<T>> {
    match read {
        Err(e) if e.kind() != io::ErrorKind::Interrupted => {
            log::debug!("a part is not read: {e}");
            Ok(None)
        }
        read => read,
    }
}

/// As [`part`], noting in `missed` that the part failed this time: another try may get it.
fn noted<T>(read: io::Result<Option<T>>, missed: &mut bool) -> io::Result<Option<T>> {
    *missed |= read.is_err();
    part(read)
}

/// Reads the colours of the layer and what its keys do. A key with a colour gets it, another one that does something
/// else with `Fn` is told by what it does.
fn read(port: &mut dyn HidPort) -> io::Result<FnLayer> {
    of_the_active_profile(port, |port, (profile, for_colours)| {
        let colours = part(colours(port, for_colours))?;
        let bound = part(bound(port, profile))?;
        // Without the map, a board with no colour at all has told nothing about its keys.
        if bound.is_none() && colours.as_ref().is_none_or(Vec::is_empty) {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let mut layer: BTreeMap<_, _> = bound.unwrap_or_default().into_iter().collect();
        layer.extend(colours.unwrap_or_default());
        Ok(layer.into_iter().collect())
    })
}

/// The keys that do something else with `Fn`, from the key map in its newer or else its older form. `None`: the
/// firmware gives neither.
fn bound(port: &mut dyn HidPort, profile: u32) -> io::Result<Option<FnLayer>> {
    for form in FORMS {
        let Some(with_fn) = layer(port, form, profile, FN_LAYER)? else {
            continue;
        };
        let Some(mut without) = layer(port, form, profile, 0)? else {
            continue;
        };
        // The two layers of a board are never the same: see `both`.
        if with_fn == without {
            let Some(again) = layer(port, form, profile, 0)? else {
                continue;
            };
            without = again;
        }
        return Ok(Some(uses(&with_fn, &without)));
    }
    Ok(None)
}

type Decode = fn(&[u8]) -> Option<Vec<Vec<Binding>>>;

/// The two forms of a key map, the newer one first: how to ask for that of a profile and that for all, and how the
/// answer is read.
const FORMS: [(Command, Command, Decode); 2] = [
    (Command::ProfileBindings, Command::GlobalBindings, bindings),
    (Command::ProfileBytes, Command::GlobalBytes, bytes),
];

/// The bindings of a layer of a profile. `None`: the firmware has no map in this form.
fn layer(
    port: &mut dyn HidPort,
    (of_profile, global, decode): (Command, Command, Decode),
    profile: u32,
    layer: u32,
) -> io::Result<Option<Vec<Vec<Binding>>>> {
    let Some(own) = ask(port, of_profile, profile | layer << 16)? else {
        return Ok(None);
    };
    // A profile without a map of its own uses the one for all.
    let body = if own.is_empty() {
        match ask(port, global, ALL_PROFILES | layer << 16)? {
            Some(body) if !body.is_empty() => body,
            _ => return Ok(None),
        }
    } else {
        own
    };
    decode(&body).map(Some).ok_or_else(nonsense)
}

fn nonsense() -> io::Error {
    io::Error::other("the Fn layer of the keyboard makes no sense")
}

/// The answers to one command with two parameters. An answer does not say its parameter, so one to the first question
/// (another program's, or a second copy) would pass for the second: two that are the same are not taken at once.
fn both(
    port: &mut dyn HidPort,
    command: Command,
    first: u32,
    second: u32,
) -> io::Result<Option<[Vec<u8>; 2]>> {
    let Some(a) = ask(port, command, first)? else {
        return Ok(None);
    };
    let Some(mut b) = ask(port, command, second)? else {
        return Ok(None);
    };
    if a == b && !a.is_empty() {
        let Some(again) = ask(port, command, second)? else {
            return Ok(None);
        };
        b = again;
    }
    Ok(Some([a, b]))
}

/// The keys with a colour; black is how the board says none. `None`: the firmware keeps no colours for its layers.
fn colours(port: &mut dyn HidPort, profile: u32) -> io::Result<Option<FnLayer>> {
    let param = |half: u32| profile | FN_LAYER << 8 | half << 16;
    let Some(halves) = both(port, Command::LayerColours, param(0), param(1))? else {
        return Ok(None);
    };
    let mut rows = Vec::new();
    for body in halves {
        if body.is_empty() {
            rows.resize(rows.len() + HALF, Vec::new());
        } else {
            rows.extend(colour_rows(&body).ok_or_else(nonsense)?);
        }
    }
    Ok(Some(cells(&rows, |_, _, &colour| {
        (colour != 0).then(|| FnLight::Colour(rgb_of_565(colour)))
    })))
}

/// 5 bits red, 6 green, 5 blue.
fn rgb_of_565(colour: u64) -> Rgb {
    let part = |shift: u32, bits: u32| {
        let max = (1 << bits) - 1;
        ((colour >> shift & max) * 255 / max) as u8
    };
    Rgb::new(part(11, 5), part(5, 6), part(0, 5))
}

/// The cells `light` gives something for, from the row, the column and the value.
fn cells<T>(
    rows: &[Vec<u64>],
    light: impl Fn(usize, usize, &u64) -> Option<T>,
) -> Vec<((u8, u8), T)> {
    let mut out = Vec::new();
    for (row, values) in rows.iter().enumerate() {
        for (col, value) in values.iter().enumerate() {
            if let (Ok(r), Ok(c), Some(light)) =
                (u8::try_from(row), u8::try_from(col), light(row, col, value))
            {
                out.push(((r, c), light));
            }
        }
    }
    out
}

/// The body of the answer. `None`: the firmware does not know the command.
fn ask(port: &mut dyn HidPort, command: Command, param: u32) -> io::Result<Option<Vec<u8>>> {
    let mut question = vec![1, MAGIC[0], MAGIC[1], command as u8];
    question.extend(param.to_le_bytes());
    let answer = port.ask(&question, &|report| reply(command, report).is_some())?;
    let body = reply(command, &answer).ok_or_else(nonsense)?;
    Ok(body.map(<[u8]>::to_vec))
}

/// `report` as an answer to `command`: its body, or `Some(None)` when the firmware does not know the command. `None`:
/// no answer to it that can be used.
fn reply(command: Command, report: &[u8]) -> Option<Option<&[u8]>> {
    const OK: u8 = 0x88;
    const UNKNOWN: u8 = 0x66;
    const UNSUPPORTED: u8 = 0xAA;
    if report.len() < HEADER || report[1..3] != MAGIC || report[3] != command as u8 {
        return None;
    }
    match report[4] {
        UNKNOWN | UNSUPPORTED => Some(None),
        OK => {
            let len = usize::from(u16::from_le_bytes([report[5], report[6]]));
            let body = report.get(HEADER..HEADER + len)?;
            fits(command, body).then_some(Some(body))
        }
        _ => None,
    }
}

/// Whether `body` has the shape of an answer to `command`. An empty one says that there is nothing of the kind.
fn fits(command: Command, body: &[u8]) -> bool {
    use Command::*;
    let whole = |rows: Option<Vec<Vec<Binding>>>| rows.is_some_and(|rows| sized(&rows, ROWS));
    match command {
        ActiveProfile => matches!(*body, [slot] | [slot, 0 | 1] if slot < PROFILES),
        LayerColours => body.is_empty() || colour_rows(body).is_some(),
        ProfileBytes | GlobalBytes => body.is_empty() || whole(bytes(body)),
        ProfileBindings | GlobalBindings => body.is_empty() || whole(bindings(body)),
        ProfileSettings | GamepadKeys | ProfileLooks | ProfileLight => fields(body).is_some(),
        AdvancedKeys | OwnRapidTrigger => {
            rows(body).is_some_and(|items| items.iter().all(|item| fields(item).is_some()))
        }
    }
}

fn sized(rows: &[Vec<Binding>], count: usize) -> bool {
    rows.len() == count && rows.iter().all(|row| row.len() == COLUMNS)
}

/// The rows of half the colours of a layer, each colour 16 bits wide.
fn colour_rows(body: &[u8]) -> Option<Vec<Vec<Binding>>> {
    let narrow = |rows: &[Vec<Binding>]| rows.iter().flatten().all(|&c| c <= 0xFFFF);
    bindings(body).filter(|rows| sized(rows, HALF) && narrow(rows))
}

/// The keys that do something else with `Fn` than without it, and the `Fn` keys.
fn uses(with_fn: &[Vec<Binding>], without: &[Vec<Binding>]) -> FnLayer {
    cells(with_fn, |row, col, &binding| {
        let below = without.get(row).and_then(|r| r.get(col)).copied();
        let same = below == Some(binding) && !is_fn(binding);
        (binding != 0 && !same).then(|| FnLight::Use(use_of(binding)))
    })
}

// The kind of a binding: its lowest byte. What it is bound to starts at the next one.
const KEY: u8 = 1;
const CONSUMER: u8 = 3;
const BOARD: u8 = 4;
const MOUSE: u8 = 5;
const TEXT: u8 = 7;

/// `Fn 1`, `Fn` lock, `Fn 2`, `Fn 3`.
fn is_fn(binding: Binding) -> bool {
    let [kind, code, ..] = binding.to_le_bytes();
    kind == BOARD && matches!(code, 9 | 11..=13)
}

fn use_of(binding: Binding) -> FnUse {
    let [kind, low, high, ..] = binding.to_le_bytes();
    match kind {
        KEY => match low {
            0x3A..=0x45 | 0x68..=0x73 => FnUse::Function,
            0x4A | 0x4B | 0x4D | 0x4E => FnUse::Navigate,
            0x4F..=0x52 => FnUse::Arrow,
            _ => FnUse::Other,
        },
        CONSUMER => match u16::from_le_bytes([low, high]) {
            0x6F | 0x70 => FnUse::Brightness,
            0xE2 | 0xE9 | 0xEA => FnUse::Volume,
            _ => FnUse::Media,
        },
        BOARD => match low {
            1 | 2 => FnUse::Brightness,
            3..=6 | 8 | 14 => FnUse::Profile,
            9 | 11..=13 => FnUse::Arrow,
            10 => FnUse::Lock,
            _ => FnUse::Other,
        },
        MOUSE => FnUse::Navigate,
        TEXT => FnUse::Text,
        _ => FnUse::Other,
    }
}

/// What goes on the cap of a key with this binding. `None`: nothing of its own.
fn key_use(binding: Binding) -> Option<KeyUse> {
    if binding == 0 {
        return None;
    }
    let [kind, low, high, ..] = binding.to_le_bytes();
    let name = match kind {
        // With modifiers it is a shortcut: the cap has no room for it, and the key's own name would be wrong.
        KEY if high != 0 => "Combo",
        KEY if low == 0 => "Off",
        KEY => return Some(KeyUse::Key(low)),
        CONSUMER => match u16::from_le_bytes([low, high]) {
            0xB5 => "Next",
            0xB6 => "Prev",
            0xB7 => "Stop",
            0xCD => "Play",
            0xE2 => "Mute",
            0xE9 => "Vol+",
            0xEA => "Vol-",
            _ => "Media",
        },
        BOARD => match low {
            1 => "Bri+",
            2 => "Bri-",
            // `P2`, `P3`, `P4`, `P1`.
            3..=5 => return Some(KeyUse::Profile(low - 2)),
            6 => return Some(KeyUse::Profile(0)),
            8 => "Mode",
            9 => "Fn",
            10 => "Lock",
            12 => "Fn2",
            13 => "Fn3",
            14 => "Cycle",
            _ => "?",
        },
        MOUSE => "Mouse",
        // The rest of the binding is the user's text: it is not read.
        TEXT => "Text",
        _ => "?",
    };
    Some(KeyUse::Named(name))
}

/// The newer form: a protobuf message of rows (field 1), each with its bindings (field 1).
fn bindings(body: &[u8]) -> Option<Vec<Vec<Binding>>> {
    rows(body)?
        .into_iter()
        .map(|row| {
            let mut out = Vec::new();
            for (field, value) in fields(row)? {
                match value {
                    Value::Number(n) if field == 1 => out.push(n),
                    Value::Bytes(packed) if field == 1 => out.extend(varints(packed)?),
                    _ => {}
                }
            }
            Some(out)
        })
        .collect()
}

/// The older form: the same rows, each with one byte a key.
fn bytes(body: &[u8]) -> Option<Vec<Vec<Binding>>> {
    rows(body)?
        .into_iter()
        .map(|row| {
            let mut out = Vec::new();
            for (field, value) in fields(row)? {
                if let (1, Value::Bytes(keys)) = (field, value) {
                    out.extend(keys.iter().map(|&key| binding_of_byte(key)));
                }
            }
            Some(out)
        })
        .collect()
}

fn rows(body: &[u8]) -> Option<Vec<&[u8]>> {
    let rows = fields(body)?.into_iter().filter_map(|field| match field {
        (1, Value::Bytes(row)) => Some(row),
        _ => None,
    });
    Some(rows.collect())
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// The fields of a protobuf message, as far as these two forms use them.
fn fields(mut message: &[u8]) -> Option<Vec<(u64, Value<'_>)>> {
    let mut out = Vec::new();
    while !message.is_empty() {
        let tag = varint(&mut message)?;
        let value = match tag & 7 {
            0 => Value::Number(varint(&mut message)?),
            2 => {
                let len = usize::try_from(varint(&mut message)?).ok()?;
                let (value, rest) = message.split_at_checked(len)?;
                message = rest;
                Value::Bytes(value)
            }
            _ => return None,
        };
        // There is no field 0.
        if tag >> 3 == 0 {
            return None;
        }
        out.push((tag >> 3, value));
    }
    Some(out)
}

/// A packed list of numbers. `None`: it ends inside one, or has one that is too wide.
fn varints(mut bytes: &[u8]) -> Option<Vec<u64>> {
    let mut out = Vec::new();
    while !bytes.is_empty() {
        out.push(varint(&mut bytes)?);
    }
    Some(out)
}

fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        // The tenth byte has room for one bit of the 64.
        if shift == 63 && byte > 1 {
            return None;
        }
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

/// A key of the older form as the newer one has it.
fn binding_of_byte(byte: u8) -> Binding {
    let bound = |kind: u8, to: u16| Binding::from(kind) | Binding::from(to) << 8;
    let key = |usage: u8| bound(KEY, usage.into());
    match byte {
        1..=46 => key(byte + 3),
        48..=81 => key(byte + 3),
        82 => key(0x63),
        83..=96 => key(byte + 2),
        97 => key(0x64),
        99..=106 => key(byte - 99 + 0xE0),
        107..=118 => key(byte - 107 + 0x68),
        119 => key(0x65),
        192 => bound(CONSUMER, 0xB5),
        193 => bound(CONSUMER, 0xB6),
        194 => bound(CONSUMER, 0xCD),
        195 => bound(CONSUMER, 0xE2),
        196 => bound(CONSUMER, 0xE9),
        197 => bound(CONSUMER, 0xEA),
        // Mail, the browser, the calculator and other programs: which one makes no difference here.
        198..=208 | 212 | 213 => bound(CONSUMER, 0x0183),
        214 => bound(CONSUMER, 0x70),
        215 => bound(CONSUMER, 0x6F),
        216..=220 => bound(MOUSE, u16::from(byte - 215)),
        // Brightness and the first profiles; one more profile; `Mode`, `Fn 1` and the rest.
        224..=228 => bound(BOARD, u16::from(byte - 223)),
        229 => bound(BOARD, 6),
        230..=236 => bound(BOARD, u16::from(byte - 222)),
        // The Japanese and Korean keys.
        237..=247 => key(0x87),
        255 => 0,
        // Not known: it does something, so it is not nothing.
        _ => Binding::from(u8::MAX),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::RefCell, collections::HashMap, rc::Rc, sync::atomic::AtomicBool, time::Duration,
    };

    use platform::vendor_ask::{Bus, Collection, Unsettled, Wire, exchange};

    use super::*;

    /// A board that answers from a table; what it does not have it does not support. Several answers to one question
    /// are given one after the other, the last one from then on.
    #[derive(Default, Clone)]
    struct Board {
        answers: HashMap<(u8, u32), Vec<Vec<u8>>>,
        asked: Vec<(u8, u32)>,
        status: Option<u8>,
        cut: usize,
        /// A command whose question fails in this way.
        fails: Option<(u8, io::ErrorKind)>,
        /// The time of the exchange runs out on this command: neither it nor any later question is answered.
        stops_at: Option<u8>,
        stopped: bool,
        /// How long each answer takes to come over a [`Cable`].
        takes: Duration,
    }

    impl Board {
        fn with(mut self, command: Command, param: u32, body: &[u8]) -> Self {
            let answers = self.answers.entry((command as u8, param)).or_default();
            answers.push(body.to_vec());
            self
        }

        /// The input report that answers `question`.
        fn report(&mut self, question: &[u8]) -> Vec<u8> {
            let [1, 0xD1, 0xDA, command, a, b, c, d] = *question else {
                panic!("not a question: {question:?}");
            };
            let param = u32::from_le_bytes([a, b, c, d]);
            self.asked.push((command, param));
            let body = match self.answers.get_mut(&(command, param)) {
                Some(answers) if answers.len() > 1 => Some(answers.remove(0)),
                Some(answers) => answers.first().cloned(),
                None => None,
            };
            let status = self
                .status
                .unwrap_or(if body.is_some() { 0x88 } else { 0xAA });
            let body = body.unwrap_or_default();
            let len = (body.len() as u16).to_le_bytes();
            let mut report = vec![3, 0xD1, 0xDA, command, status, len[0], len[1]];
            report.extend(body);
            report.truncate(report.len() - self.cut);
            report
        }
    }

    impl HidPort for Board {
        fn ask(
            &mut self,
            question: &[u8],
            is_answer: &dyn Fn(&[u8]) -> bool,
        ) -> io::Result<Vec<u8>> {
            if let Some((_, kind)) = self.fails.filter(|f| f.0 == question[3]) {
                return Err(kind.into());
            }
            self.stopped |= self.stops_at == Some(question[3]);
            if self.stopped {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let report = self.report(question);
            let mut other = report.clone();
            other[3] ^= 1;
            assert!(!is_answer(&other), "the answer to another program");
            if is_answer(&report) {
                Ok(report)
            } else {
                Err(io::ErrorKind::TimedOut.into())
            }
        }
    }

    /// The layer of a board without colours.
    fn read_uses(board: &mut Board) -> io::Result<Vec<((u8, u8), FnUse)>> {
        let layer = read(board)?.into_iter();
        Ok(layer
            .map(|(cell, light)| match light {
                FnLight::Use(what) => (cell, what),
                FnLight::Colour(_) => panic!("a colour"),
            })
            .collect())
    }

    fn put_varint(out: &mut Vec<u8>, mut n: u64) {
        while n > 0x7F {
            out.push(n as u8 | 0x80);
            n >>= 7;
        }
        out.push(n as u8);
    }

    fn message(rows: &[Vec<u8>]) -> Vec<u8> {
        let mut out = Vec::new();
        for row in rows {
            let mut inner = vec![0x0A];
            put_varint(&mut inner, row.len() as u64);
            inner.extend(row);
            out.push(0x0A);
            put_varint(&mut out, inner.len() as u64);
            out.extend(inner);
        }
        out
    }

    /// `count` rows of `columns` bindings, as the firmware sends them: what is not given is nothing.
    fn sized_form(rows: &[&[Binding]], count: usize, columns: usize) -> Vec<u8> {
        let packed = |row: usize| {
            let given = rows.get(row).copied().unwrap_or_default();
            let mut out = Vec::new();
            for col in 0..columns {
                put_varint(&mut out, given.get(col).copied().unwrap_or(0));
            }
            out
        };
        message(&(0..count).map(packed).collect::<Vec<_>>())
    }

    fn new_form(rows: &[&[Binding]]) -> Vec<u8> {
        sized_form(rows, ROWS, COLUMNS)
    }

    fn colour_form(rows: &[&[Binding]]) -> Vec<u8> {
        sized_form(rows, HALF, COLUMNS)
    }

    /// The older form: one byte a key, 255 for nothing.
    fn old_form(rows: &[&[u8]]) -> Vec<u8> {
        let row = |at: usize| {
            let mut keys = rows.get(at).map_or_else(Vec::new, |r| r.to_vec());
            keys.resize(COLUMNS, 255);
            keys
        };
        message(&(0..ROWS).map(row).collect::<Vec<_>>())
    }

    const PROFILE_FN: u32 = 1 << 16;
    const GLOBAL: u32 = 0xFFFF;
    const GLOBAL_FN: u32 = 0x1_FFFF;
    /// The two halves of the colours of the `Fn` layer of profile 0.
    const UPPER: u32 = 0x100;
    const LOWER: u32 = 0x1_0100;

    #[test]
    fn a_layer_for_all_profiles_is_read_when_the_profile_has_none() {
        use Command::*;
        // 1, A, Fn 1, left Shift; with Fn: F1, a heart, Fn 1, the same Shift.
        let heart = u64::from_le_bytes([7, 0xE2, 0x9D, 0xA4, 0xEF, 0xB8, 0x8F, 0]);
        let mut board = Board::default()
            .with(ActiveProfile, 0, &[0, 0])
            .with(ProfileBindings, 0, &[])
            .with(ProfileBindings, PROFILE_FN, &[])
            .with(
                GlobalBindings,
                GLOBAL,
                &new_form(&[&[], &[0x1E01, 0x0401, 0x0904, 0xE101]]),
            )
            .with(
                GlobalBindings,
                GLOBAL_FN,
                &new_form(&[&[], &[0x3A01, heart, 0x0904, 0xE101]]),
            );
        assert_eq!(
            read_uses(&mut board).unwrap(),
            [
                ((1, 0), FnUse::Function),
                ((1, 1), FnUse::Text),
                ((1, 2), FnUse::Arrow)
            ]
        );
    }

    #[test]
    fn the_keys_of_a_profile_are_read_without_fn() {
        use Command::*;
        // The bottom row of a profile that has the arrows on WASD, and one that uses the map for all.
        let own: &[&[Binding]] = &[&[0x5201, 0], &[0x6501, 0x0904, 0x02_0401]];
        let mut board = Board::default()
            .with(ActiveProfile, 0, &[3, 0])
            .with(ProfileBindings, 3, &new_form(own))
            .with(
                ProfileBindings,
                3 | 1 << 16,
                &new_form(&[&[0x3A01, 0x0604]]),
            );
        let named = KeyUse::Named;
        let setup = read_keys(&mut board).unwrap();
        let (keys, with_fn) = setup.keys.unwrap();
        assert_eq!(
            keys,
            [
                ((0, 0), KeyUse::Key(0x52)),
                ((1, 0), KeyUse::Key(0x65)),
                ((1, 1), named("Fn")),
                ((1, 2), named("Combo")),
            ]
        );
        // The number that tells a changed profile is the same however it is asked for.
        assert_eq!(read_profile(&mut board).unwrap(), setup.profile);
        assert_eq!(
            with_fn,
            [((0, 0), KeyUse::Key(0x3A)), ((0, 1), KeyUse::Profile(0))]
        );
        let mut board = Board::default()
            .with(ActiveProfile, 0, &[0, 0])
            .with(ProfileBindings, 0, &[])
            .with(ProfileBindings, PROFILE_FN, &[])
            .with(GlobalBindings, GLOBAL, &new_form(&[&[0x0401]]));
        let setup = read_keys(&mut board).unwrap();
        assert_eq!(setup.keys.unwrap().0, [((0, 0), KeyUse::Key(4))]);
        assert!(read_keys(&mut Board::default()).is_err());
    }

    /// The settings of a profile that a 60HE V2 answered: rapid trigger and Tachyon mode on.
    const RT_AND_TACHYON: [u8; 22] = [
        0x0A, 0x14, 0x08, 0x9A, 0x83, 0x01, 0x10, 0x01, 0x18, 0x01, 0x20, 0x9A, 0x83, 0x01, 0x28,
        0x01, 0x30, 0x02, 0x38, 0x00, 0x48, 0x01,
    ];
    /// The same with neither.
    const PLAIN: [u8; 8] = [0x0A, 0x06, 0x18, 0x00, 0x28, 0x00, 0x48, 0x00];
    /// From that board: SOCD on A and D, Rappy Snappy on Tab and Alt.
    const SOCD_AND_SNAPPY: [u8; 29] = [
        0x0A, 0x0C, 0x2A, 0x06, 0x08, 0x63, 0x10, 0x04, 0x18, 0x00, 0x40, 0x61, 0x48, 0x00, 0x0A,
        0x0B, 0x22, 0x05, 0x08, 0xA2, 0x01, 0x10, 0x00, 0x40, 0x40, 0x48, 0x00, 0x10, 0x00,
    ];
    /// One key mapped to a gamepad button, packed as the firmware sends the list: the button (A) in the high byte, the
    /// place of the key in the low one.
    const MAPPED: [u8; 11] = [
        0x0A, 0x07, 0x12, 0x05, 0x0A, 0x03, 0xA0, 0xF0, 0x01, 0x10, 0x01,
    ];

    /// The light of a profile as a 60HE V2 answered it, turned down to 179 of 255.
    const SEVENTY_PERCENT: [u8; 13] = [
        0x0A, 0x0B, 0x08, 0xB3, 0x01, 0x10, 0xFF, 0xFF, 0x03, 0x18, 0xFF, 0xFF, 0x03,
    ];

    /// A board on profile 1 with a key map and everything a profile can have.
    fn full_board() -> Board {
        use Command::*;
        Board::default()
            .with(ActiveProfile, 0, &[1, 0])
            .with(ProfileBindings, 1, &new_form(&[&[0x0401]]))
            .with(ProfileLooks, 1, b"\x0a\x05Setas\x12\x02\x08\x01")
            .with(ProfileSettings, 1, &RT_AND_TACHYON)
            .with(GamepadKeys, 1, &MAPPED)
            .with(AdvancedKeys, 1, &SOCD_AND_SNAPPY)
            .with(ProfileLight, 1, &SEVENTY_PERCENT)
    }

    fn details(mut board: Board) -> BoardProfile {
        read_keys(&mut board).unwrap().details.unwrap()
    }

    #[test]
    fn the_details_of_a_profile_are_read_by_commands_that_only_read() {
        let mut board = full_board();
        let expected = BoardProfile {
            id: 1,
            name: "Setas".into(),
            rapid_trigger: RapidTrigger::On,
            socd: true,
            gamepad: true,
            tachyon: true,
            brightness: Some(179),
        };
        assert_eq!(read_keys(&mut board).unwrap().details, Some(expected));
        let commands: std::collections::BTreeSet<u8> = board.asked.iter().map(|a| a.0).collect();
        assert_eq!(
            commands,
            [11, 39, 40, 50, 52, 55, 90].into(),
            "no command 82"
        );
    }

    #[test]
    fn the_maps_alone_are_read_with_no_question_about_the_rest() {
        let mut board = full_board();
        let setup = read_maps(&mut board).unwrap();
        assert!(setup.keys.is_some() && setup.details.is_none());
        let commands: std::collections::BTreeSet<u8> = board.asked.iter().map(|a| a.0).collect();
        assert_eq!(commands, [11, 90].into());
    }

    #[test]
    fn what_fails_of_the_keys_or_of_the_details_leaves_the_other() {
        use Command::*;
        let late = io::ErrorKind::TimedOut;
        let failing = |command: Command| Board {
            fails: Some((command as u8, late)),
            ..full_board()
        };
        for command in [
            ProfileLooks,
            ProfileSettings,
            GamepadKeys,
            ProfileLight,
            AdvancedKeys,
        ] {
            let setup = read_keys(&mut failing(command)).unwrap();
            assert!(setup.keys.is_some(), "{command:?}");
            assert!(setup.details.is_some(), "{command:?}");
            assert!(setup.missed, "{command:?}: worth another try");
        }
        // What the board does not have is not: it has no map at all here.
        let mut board = Board::default().with(ActiveProfile, 0, &[0, 0]);
        let setup = read_keys(&mut board).unwrap();
        assert!(setup.keys.is_none() && !setup.missed);
        // Each leaves out its own fact alone.
        assert_eq!(details(failing(ProfileLooks)).name, "P2");
        let without = details(failing(ProfileSettings));
        assert_eq!(without.rapid_trigger, RapidTrigger::Off);
        assert!(!without.tachyon && without.socd && without.gamepad);
        assert!(!details(failing(GamepadKeys)).gamepad);
        assert!(!details(failing(AdvancedKeys)).socd);
        assert_eq!(details(failing(ProfileLight)).brightness, None);
        // A key map that is not read leaves the details.
        let setup = read_keys(&mut failing(ProfileBindings)).unwrap();
        assert_eq!(setup.keys, None);
        assert_eq!(setup.details.map(|d| d.name), Some("Setas".into()));
        // Called off ends it all.
        let mut off = Board {
            fails: Some((ProfileLooks as u8, io::ErrorKind::Interrupted)),
            ..full_board()
        };
        assert!(read_keys(&mut off).is_err());
    }

    #[test]
    fn what_was_read_stays_when_the_time_runs_out_on_a_later_fact() {
        use Command::*;
        let stopped = |command: Command| {
            details(Board {
                stops_at: Some(command as u8),
                ..full_board()
            })
        };
        let late = stopped(GamepadKeys);
        assert_eq!((late.name.as_str(), late.tachyon), ("Setas", true));
        assert_eq!(late.rapid_trigger, RapidTrigger::On);
        assert!(!late.gamepad && !late.socd && late.brightness.is_none());
        let later = stopped(AdvancedKeys);
        assert!(later.gamepad && !later.socd && later.brightness.is_none());
        let last = stopped(ProfileLight);
        assert!(last.gamepad && last.socd && last.brightness.is_none());
    }

    #[test]
    fn a_slow_board_loses_the_light_before_a_fact_that_was_there_before_it() {
        const V2: (u16, u16) = (0x31E3, 0x1340);
        // Each answer takes its share of the exchange's one deadline, which leaves too little for the last question.
        let usb = Usb {
            board: Board {
                takes: Duration::from_millis(190),
                ..full_board()
            },
            ..plugged(&[V2])
        };
        let (mut unsettled, called_off) = (Unsettled::default(), AtomicBool::new(false));
        let hid = &FN_INTERFACE.hid;
        let usb = Plugged(Rc::new(usb));
        let setup = exchange(&usb, &mut unsettled, hid, V2, &called_off, read_keys).unwrap();
        let told = setup.details.unwrap();
        assert!(told.gamepad && told.socd, "{told:?}");
        assert!(told.brightness.is_none() && setup.missed, "{told:?}");
    }

    #[test]
    fn a_read_during_which_the_profile_changes_is_made_once_more() {
        use Command::*;
        // On profile 1 while its maps are read, on 2 from then on.
        let mut board = full_board()
            .with(ActiveProfile, 0, &[1, 0])
            .with(ActiveProfile, 0, &[2, 0])
            .with(ProfileBindings, 2, &new_form(&[&[0x0501]]))
            .with(ProfileLooks, 2, b"\x0a\x04Wasd");
        let setup = read_keys(&mut board).unwrap();
        assert_eq!(setup.profile, 2);
        assert_eq!(setup.keys.unwrap().0, [((0, 0), KeyUse::Key(5))]);
        assert_eq!(setup.details.map(|d| d.name), Some("Wasd".into()));
        assert!(!setup.missed);
        // One that changes again has nothing to tell this time.
        let mut board = full_board()
            .with(ActiveProfile, 0, &[1, 0])
            .with(ActiveProfile, 0, &[2, 0])
            .with(ActiveProfile, 0, &[2, 0])
            .with(ActiveProfile, 0, &[3, 0]);
        assert!(read_keys(&mut board).is_err());
    }

    #[test]
    fn only_what_holds_is_said_of_a_profile() {
        use Command::*;
        let on = || {
            Board::default()
                .with(ActiveProfile, 0, &[0, 0])
                .with(ProfileSettings, 0, &PLAIN)
        };
        let nothing = details(on());
        assert_eq!(nothing.rapid_trigger, RapidTrigger::Off);
        assert!(!nothing.socd && !nothing.gamepad && !nothing.tachyon);
        // A group of rapid trigger counts only with a key in it.
        let groups = |body: &[u8]| details(on().with(OwnRapidTrigger, 0, body)).rapid_trigger;
        assert_eq!(groups(&[0x0A, 2, 0x18, 1]), RapidTrigger::Off);
        assert_eq!(groups(&[0x0A, 4, 0x0A, 0, 0x18, 1]), RapidTrigger::Off);
        assert_eq!(groups(&[0x0A, 3, 0x0A, 1, 0x41]), RapidTrigger::SomeKeys);
        assert_eq!(groups(&[0x0A, 2, 0x08, 0x42]), RapidTrigger::SomeKeys);
        // A list that ends inside a number, or names no place, has no key.
        assert_eq!(groups(&[0x0A, 3, 0x0A, 1, 0x80]), RapidTrigger::Off);
        assert_eq!(groups(&[0x0A, 3, 0x0A, 1, 0x7F]), RapidTrigger::Off);
        // A mapping with no key in it, or only its switch, holds nothing; nor does a list that ends inside a number,
        // or a key with no button.
        for empty in [
            &[0x10, 1][..],
            &[0x0A, 0],
            &[0x0A, 4, 0x12, 2, 0x0A, 0],
            &[0x0A, 5, 0x12, 3, 0x0A, 1, 0x80],
            &[0x0A, 5, 0x12, 3, 0x0A, 1, 0x20],
        ] {
            assert!(
                !details(on().with(GamepadKeys, 0, empty)).gamepad,
                "{empty:?}"
            );
        }
        // SOCD that names its own key, or a place no board has, is no pair.
        let socd = |other: u8, own: u8| {
            let body = [0x0A, 6, 0x2A, 2, 0x08, other, 0x40, own];
            details(on().with(AdvancedKeys, 0, &body)).socd
        };
        assert!(socd(0x63, 0x61));
        assert!(!socd(0x61, 0x61) && !socd(0x1F, 0x61) && !socd(0x63, 0x7F));
        // Both ends have to be there: the board writes a place 0 out too.
        for one_end in [
            &[0x0A, 4, 0x2A, 0, 0x40, 0x61][..],
            &[0x0A, 4, 0x2A, 2, 0x08, 0x63],
        ] {
            assert!(
                !details(on().with(AdvancedKeys, 0, one_end)).socd,
                "{one_end:?}"
            );
        }
    }

    #[test]
    fn a_light_that_is_not_told_in_full_is_not_known() {
        let light = |body: &[u8]| {
            details(
                Board::default()
                    .with(Command::ActiveProfile, 0, &[0, 0])
                    .with(Command::ProfileSettings, 0, &PLAIN)
                    .with(Command::ProfileLight, 0, body),
            )
            .brightness
        };
        assert_eq!(light(&[0x0A, 2, 0x08, 0]), Some(0));
        assert_eq!(light(&[0x0A, 3, 0x08, 0xFF, 0x01]), Some(255));
        for unknown in [
            // Empty, without its message or its number, past 255, cut short, and a message that is a number.
            &[][..],
            &[0x10, 1],
            &[0x0A, 2, 0x10, 1],
            &[0x0A, 3, 0x08, 0x80, 0x02],
            &[0x0A, 4, 0x08, 0xB3],
            &[0x08, 0xB3, 0x01],
        ] {
            assert_eq!(light(unknown), None, "{unknown:?}");
        }
    }

    #[test]
    fn advanced_keys_are_paged_no_further_than_a_board_has_places() {
        use Command::*;
        // Each page has one key and claims far more than there are.
        let page = [0x0A, 2, 0x40, 0x40, 0x18, 0xFF, 0x7F];
        let mut board = Board::default();
        for seen in 0..300 {
            board = board.with(AdvancedKeys, seen << 16, &page);
        }
        assert!(!has_socd(&mut board, 0).unwrap());
        assert_eq!(board.asked.len(), ROWS * COLUMNS);
        // A pair ends the paging, however many keys the board says are still to come.
        let pair = [0x0A, 6, 0x2A, 2, 0x08, 0x63, 0x40, 0x61, 0x18, 0xFF, 0x7F];
        let mut board = Board::default().with(AdvancedKeys, 0, &pair);
        assert!(has_socd(&mut board, 0).unwrap());
        assert_eq!(board.asked.len(), 1);
        // SOCD on a later page is found.
        let first = [0x0A, 2, 0x40, 0x40, 0x18, 3];
        let mut board = Board::default().with(AdvancedKeys, 0, &first).with(
            AdvancedKeys,
            1 << 16,
            &SOCD_AND_SNAPPY,
        );
        assert!(has_socd(&mut board, 0).unwrap());
    }

    #[test]
    fn a_name_that_may_not_be_shown_is_not_taken() {
        let looks = |name: &str| {
            let mut body = vec![0x0A, name.len() as u8];
            body.extend(name.as_bytes());
            body
        };
        let named = |name: &str, profile| profile_name(Some(&looks(name)), profile);
        assert_eq!(named(" Arrows ", 0), "Arrows");
        let long = "x".repeat(MAX_NAME_CHARS + 1);
        for bad in ["", "  ", "a\nb", "a\u{202E}b", &long] {
            assert_eq!(named(bad, 3), "P4", "{bad:?}");
        }
        // Only a profile that has a key is called after it.
        assert_eq!(named("", 4), "");
        assert_eq!(named("", 0x100), "");
        assert_eq!(profile_name(None, 0), "P1");
    }

    #[test]
    fn a_cap_never_says_what_text_a_key_types_nor_the_key_under_a_shortcut() {
        let named = |name| Some(KeyUse::Named(name));
        // A key that types "hunter2".
        let text = u64::from_le_bytes(*b"\x07hunter2");
        assert_eq!(key_use(text), named("Text"));
        // Shift + Insert, a key bound to no key, and one of a kind that is not known.
        assert_eq!(key_use(0x02_4901), named("Combo"));
        assert_eq!(key_use(0x0001), named("Off"));
        assert_eq!(key_use(0x1234_5608), named("?"));
        assert_eq!(key_use(0x2E_0203), named("Media"));
        // Bound to nothing of its own: the layer below holds.
        assert_eq!(key_use(0), None);
    }

    #[test]
    fn each_profile_key_says_which_profile() {
        // `P2`, `P3`, `P4` and `P1`, counted from 0 as the board's own number is.
        let number = |code: u64| key_use(code << 8 | u64::from(BOARD));
        let expected = [1, 2, 3, 0].map(|n| Some(KeyUse::Profile(n)));
        assert_eq!([3, 4, 5, 6].map(number), expected);
    }

    /// What a 60HE V2 with firmware 2.15 answered.
    const REAL: [&str; 2] = [
        "0A170A150000000000000000000000000000000000000000000A250A238152813C813E8140814281 \
        4481468148814A814C814E815A815C8154000000000000000A250A238156812881348110812A812E \
        81388130811881248126815E81608162000000000000000A250A2381728108812C810E8112811481 \
        16811A811C811E8166816881628150000000000000000A270A2581C20381C801813A8136810C8132 \
        810A81228120816C816E81700081CA03000000000000000A270A2581C00381C60381C40300815800 \
        81580081580081CC03841281C80381C80300000000000000",
        "0A170A150000000000000000000000000000000000000000000A2C0A2A816A817481768178817A81 \
        7C817E818001818201818401818601818801818A01819801000000000000000A290A27818C018194 \
        0181A401819A01819601000000819201840C84068408840A819209000000000000000A2F0A2D0081 \
        A00181A201819E01819C010087C4F7A4FA9DEE4783EC02839A0383EA028404840200841C00000000 \
        0000000A230A2181C2030000000000000083C40383D40383D20381A4010081CA0300000000000000 \
        0A240A2281C003841481C4030081580081580081580081A0018412819E010000000000000000",
    ];

    /// The colours of the same layer of the same board.
    const REAL_COLOURS: [&str; 2] = [
        "0A170A150000000000000000000000000000000000000000000A330A3195F0039FF0019FF0019FF0 \
        019FF0019FF0019FF0019FF0019FF0019FF0019FF0019FF0019FF00195F003000000000000000A2A \
        0A2895F00380FB03FC0F80FB0380FB0300000095F003E0FF03E0FF03E0FF03E0FF03000000000000 \
        0000",
        "0A220A2000FC0FFC0FFC0F80FB0300001F1F1FFFFF03FFFF0300E0FF03000000000000000A1F0A1D \
        AAA50100000000000000E00FE00FE00FFC0F00AAA501000000000000000A300A2EAAA50180F003AA \
        A501AAA501AAA501AAA501AAA501AAA501AAA501AAA501FC0FFC0FFC0FAAA50100000000000000",
    ];

    fn body(hex: &str) -> Vec<u8> {
        let digits: Vec<u32> = hex.chars().filter_map(|c| c.to_digit(16)).collect();
        let bytes = digits.as_chunks::<2>().0.iter();
        bytes.map(|[a, b]| (a << 4 | b) as u8).collect()
    }

    /// A board with the captured colours and map, on profile 0.
    fn real_board() -> Board {
        use Command::*;
        Board::default()
            .with(ActiveProfile, 0, &[0, 0])
            .with(LayerColours, UPPER, &body(REAL_COLOURS[0]))
            .with(LayerColours, LOWER, &body(REAL_COLOURS[1]))
            .with(ProfileBindings, 0, &[])
            .with(ProfileBindings, PROFILE_FN, &[])
            .with(GlobalBindings, GLOBAL, &body(REAL[0]))
            .with(GlobalBindings, GLOBAL_FN, &body(REAL[1]))
    }

    #[test]
    fn a_key_with_a_colour_gets_it_and_another_bound_one_that_of_what_it_does() {
        let layer = read(&mut real_board()).unwrap();
        let at = |cell| layer.iter().find(|l| l.0 == cell).map(|l| l.1);
        let colour = |r, g, b| Some(FnLight::Colour(Rgb::new(r, g, b)));
        assert_eq!(at((2, 9)), colour(255, 255, 0), "profile 1");
        assert_eq!(at((3, 7)), colour(0, 0, 255), "previous track");
        assert_eq!(at((4, 8)), colour(0, 255, 0), "mute");
        assert_eq!(at((5, 1)), colour(255, 0, 0), "the key lock");
        assert_eq!(at((3, 6)), Some(FnLight::Use(FnUse::Text)), "a heart");
        assert_eq!(
            at((2, 13)),
            Some(FnLight::Use(FnUse::Other)),
            "Shift + Insert"
        );
    }

    #[test]
    fn both_halves_of_the_colours_are_read_and_a_profile_without_any_keeps_its_keys() {
        use Command::*;
        // Profile 2, one linked to a program; its maps are those for all.
        let (colours, map) = (2 | 1 << 24, 2 | 1 << 8);
        let board = |upper: &[u8], lower: &[u8]| {
            Board::default()
                .with(ActiveProfile, 0, &[2, 1])
                .with(LayerColours, colours | UPPER, upper)
                .with(LayerColours, colours | LOWER, lower)
                .with(ProfileBindings, map, &[])
                .with(ProfileBindings, map | PROFILE_FN, &[])
                .with(GlobalBindings, GLOBAL, &body(REAL[0]))
                .with(GlobalBindings, GLOBAL_FN, &body(REAL[1]))
        };
        assert_eq!(read_uses(&mut board(&[], &[])).unwrap().len(), 44);
        let green = colour_form(&[&[0x07E0]]);
        let layer = read(&mut board(&[], &green)).unwrap();
        assert!(layer.contains(&((3, 0), FnLight::Colour(Rgb::new(0, 255, 0)))));
    }

    #[test]
    fn the_map_of_a_real_board() {
        use Command::*;
        use FnUse::*;
        let mut board = Board::default()
            .with(ActiveProfile, 0, &[0, 0])
            .with(ProfileBindings, 0, &[])
            .with(ProfileBindings, PROFILE_FN, &[])
            .with(GlobalBindings, GLOBAL, &body(REAL[0]))
            .with(GlobalBindings, GLOBAL_FN, &body(REAL[1]));
        let row = |of: u8| -> Vec<(u8, FnUse)> {
            let layer = read_uses(&mut Board {
                answers: board.answers.clone(),
                ..Board::default()
            });
            let keys = layer.unwrap().into_iter();
            keys.filter(|k| k.0.0 == of).map(|k| (k.0.1, k.1)).collect()
        };
        assert!(row(0).is_empty());
        let mut digits = vec![(0, Other)];
        digits.extend((1..=12).map(|col| (col, Function)));
        digits.push((13, Other));
        assert_eq!(row(1), digits);
        assert_eq!(
            row(3),
            [
                (1, Arrow),
                (2, Arrow),
                (3, Arrow),
                (4, Navigate),
                (6, Text),
                (7, Media),
                (8, Media),
                (9, Media),
                (10, Brightness),
                (11, Brightness),
                (13, Profile)
            ]
        );
        // Left Ctrl and the space bar do the same with `Fn`.
        assert_eq!(row(5), [(1, Lock), (10, Arrow), (11, Arrow), (12, Arrow)]);
        assert_eq!(read_uses(&mut board).unwrap().len(), 14 + 11 + 11 + 4 + 4);
    }

    #[test]
    fn the_active_profile_goes_before_the_layer_for_all() {
        use Command::*;
        let profile = 2 | 1 << 8;
        let mut board = Board::default()
            .with(ActiveProfile, 0, &[2, 1])
            .with(ProfileBindings, profile, &new_form(&[&[0x0401]]))
            .with(
                ProfileBindings,
                profile | PROFILE_FN,
                &new_form(&[&[0x4C01]]),
            );
        assert_eq!(read_uses(&mut board).unwrap(), [((0, 0), FnUse::Other)]);
        assert!(!board.asked.iter().any(|a| a.0 == GlobalBindings as u8));
    }

    #[test]
    fn older_firmware_is_asked_in_the_older_form() {
        use Command::*;
        let mut board = Board::default()
            .with(ActiveProfile, 0, &[0])
            .with(ProfileBytes, 0, &old_form(&[&[27, 1, 255]]))
            .with(ProfileBytes, PROFILE_FN, &old_form(&[&[55, 196, 255]]));
        assert_eq!(
            read_uses(&mut board).unwrap(),
            [((0, 0), FnUse::Function), ((0, 1), FnUse::Volume)]
        );
    }

    #[test]
    fn a_map_that_is_not_there_is_not_an_empty_one() {
        use Command::*;
        let fn_map = new_form(&[&[0x3A01]]);
        let on_profile = || Board::default().with(ActiveProfile, 0, &[0, 0]);
        for mut board in [
            on_profile(),
            // The profile has none of its own, and the one for all is not supported, or empty.
            on_profile().with(ProfileBindings, PROFILE_FN, &[]),
            on_profile().with(ProfileBindings, PROFILE_FN, &[]).with(
                GlobalBindings,
                GLOBAL_FN,
                &[],
            ),
            // Nor is there one of the layer without `Fn`.
            on_profile().with(ProfileBindings, PROFILE_FN, &fn_map),
        ] {
            let error = read(&mut board).map_err(|e| e.kind());
            assert_eq!(error, Err(io::ErrorKind::Unsupported));
        }
    }

    #[test]
    fn two_answers_that_are_the_same_are_not_taken_at_once() {
        use Command::*;
        let (with_fn, without) = (new_form(&[&[0x3A01]]), new_form(&[&[0x0401]]));
        let red = colour_form(&[&[0xF800]]);
        let blue = colour_form(&[&[0x001F]]);
        let mut board = Board::default()
            .with(ActiveProfile, 0, &[0, 0])
            .with(LayerColours, UPPER, &red)
            // The upper half once more, then the lower one.
            .with(LayerColours, LOWER, &red)
            .with(LayerColours, LOWER, &blue)
            .with(ProfileBindings, PROFILE_FN, &with_fn)
            .with(ProfileBindings, 0, &with_fn)
            .with(ProfileBindings, 0, &without);
        let colour = |r, b| FnLight::Colour(Rgb::new(r, 0, b));
        assert_eq!(
            read(&mut board).unwrap(),
            [((0, 0), colour(255, 0)), ((3, 0), colour(0, 255))]
        );
    }

    #[test]
    fn a_part_that_is_not_answered_leaves_the_other() {
        use Command::*;
        let failing = |command: Command, kind| Board {
            fails: Some((command as u8, kind)),
            ..real_board()
        };
        let late = io::ErrorKind::TimedOut;
        let layer = read(&mut failing(LayerColours, late)).unwrap();
        assert!(layer.iter().all(|l| matches!(l.1, FnLight::Use(_))));
        assert_eq!(layer.len(), 44, "the bindings");
        let layer = read(&mut failing(ProfileBindings, late)).unwrap();
        assert!(layer.iter().all(|l| matches!(l.1, FnLight::Colour(_))));
        assert!(!layer.is_empty(), "the colours");
        // Called off is no such failure.
        for command in [LayerColours, ProfileBindings] {
            let off = read(&mut failing(command, io::ErrorKind::Interrupted));
            assert_eq!(off.map_err(|e| e.kind()), Err(io::ErrorKind::Interrupted));
        }
    }

    #[test]
    fn a_layer_read_while_the_profile_changes_is_dropped() {
        use Command::*;
        let mut board = real_board().with(ActiveProfile, 0, &[1, 0]);
        assert!(read(&mut board).is_err());
    }

    #[test]
    fn a_board_that_answers_nonsense_is_an_error() {
        use Command::*;
        let board = |body: &[u8]| {
            Board::default()
                .with(ActiveProfile, 0, &[0, 0])
                .with(ProfileBindings, PROFILE_FN, body)
        };
        assert!(read(&mut board(&[0x0A, 200, 1])).is_err());
        let busy = Board {
            status: Some(0x77),
            ..real_board()
        };
        assert!(read(&mut { busy }).is_err());
        let cut = Board {
            cut: 1,
            ..real_board()
        };
        assert!(read(&mut { cut }).is_err());
        // No profile to ask for: nothing else is asked.
        for active in [&[][..], &[PROFILES, 0], &[0, 2], &[0, 0, 0]] {
            let mut board = Board::default().with(ActiveProfile, 0, active);
            assert!(read(&mut board).is_err(), "{active:?}");
            assert_eq!(board.asked.len(), 1);
        }
        let none = read(&mut Board::default()).map_err(|e| e.kind());
        assert_eq!(none, Err(io::ErrorKind::Unsupported));
    }

    #[test]
    fn only_the_sizes_of_the_firmware_are_taken() {
        use Command::*;
        assert!(fits(ProfileBindings, &new_form(&[])));
        assert!(fits(LayerColours, &colour_form(&[&[0xFFFF]])));
        for (command, body) in [
            (ProfileBindings, sized_form(&[], ROWS - 1, COLUMNS)),
            (GlobalBindings, sized_form(&[], ROWS, COLUMNS - 1)),
            (ProfileBytes, message(&vec![vec![255; COLUMNS + 1]; ROWS])),
            (LayerColours, new_form(&[])),
            (LayerColours, colour_form(&[&[0x1_0000]])),
            // A field 0.
            (ProfileBindings, [&new_form(&[])[..], &[0, 0]].concat()),
        ] {
            assert!(!fits(command, &body), "{command:?} {body:?}");
        }
        let largest = [&[0xFF; 9][..], &[1]].concat();
        assert_eq!(varint(&mut &largest[..]), Some(u64::MAX));
        let too_large = [&[0xFF; 9][..], &[2]].concat();
        assert_eq!(varint(&mut &too_large[..]), None);
    }

    /// USB devices and their HID collections, a board that answers on all of them, and what was sent.
    #[derive(Default)]
    struct Usb {
        devices: Vec<(u16, u16)>,
        collections: Vec<Collection>,
        board: Board,
        sent: RefCell<Vec<Vec<u8>>>,
    }

    /// The system with these devices plugged in.
    struct Plugged(Rc<Usb>);

    struct Cable {
        usb: Rc<Usb>,
        board: Board,
        queued: Option<Vec<u8>>,
        now: Duration,
    }

    impl Wire for Cable {
        fn now(&self) -> Duration {
            self.now
        }

        fn drain(&mut self) -> io::Result<()> {
            self.queued = None;
            Ok(())
        }

        fn send(&mut self, report: &[u8], _: Duration) -> io::Result<()> {
            self.usb.sent.borrow_mut().push(report.to_vec());
            self.queued = Some(self.board.report(report));
            Ok(())
        }

        fn receive(&mut self, limit: Duration) -> io::Result<Option<Vec<u8>>> {
            let takes = self.board.takes;
            let report = self.queued.take_if(|_| takes <= limit);
            self.now += if report.is_some() { takes } else { limit };
            Ok(report)
        }
    }

    impl Bus for Plugged {
        type Wire = Cable;

        fn devices(&self) -> io::Result<Vec<(u16, u16)>> {
            Ok(self.0.devices.clone())
        }

        fn collections(&self, ids: &[(u16, u16)]) -> io::Result<Vec<Collection>> {
            let of = self.0.collections.iter().filter(|c| ids.contains(&c.usb));
            Ok(of.cloned().collect())
        }

        fn open(&self, _: &Collection) -> io::Result<Cable> {
            Ok(Cable {
                usb: Rc::clone(&self.0),
                board: self.0.board.clone(),
                queued: None,
                now: Duration::ZERO,
            })
        }
    }

    /// Devices with these ids, each with a collection of the shape a Wooting takes questions on.
    fn plugged(ids: &[(u16, u16)]) -> Usb {
        let hid = FN_INTERFACE.hid;
        let collection = |&usb: &(u16, u16)| Collection {
            path: format!("{usb:04x?}"),
            usb,
            usage_page: hid.usage_page,
            usage: hid.usage,
            input_report: hid.input_report,
            feature_report: hid.feature_report,
        };
        Usb {
            devices: ids.to_vec(),
            collections: ids.iter().map(collection).collect(),
            board: real_board(),
            ..Usb::default()
        }
    }

    /// Reads the layer of the board `asked` names. Whether it worked, and what was sent.
    fn attempt(usb: Usb, asked: (u16, u16), called_off: bool) -> (bool, Vec<Vec<u8>>) {
        let usb = Plugged(Rc::new(usb));
        let called_off = AtomicBool::new(called_off);
        let mut unsettled = Unsettled::default();
        let hid = &FN_INTERFACE.hid;
        let out = exchange(&usb, &mut unsettled, hid, asked, &called_off, read);
        let sent = usb.0.sent.borrow().clone();
        (out.is_ok(), sent)
    }

    #[test]
    fn only_reads_are_sent_and_only_to_the_one_board_asked_for() {
        const V2: (u16, u16) = (0x31E3, 0x1340);
        // The board in a gamepad mode, asked for by the id of its model.
        let (read, sent) = attempt(plugged(&[(0x31E3, 0x1341)]), V2, false);
        assert!(read && !sent.is_empty());
        for report in sent {
            assert_eq!((report.len(), &report[..3]), (8, &[1, 0xD1, 0xDA][..]));
            assert!([11, 48, 57, 89, 90, 91].contains(&report[3]), "{report:?}");
        }

        let none = (false, Vec::<Vec<u8>>::new());
        let other_vendor = (0x1234, 0x1340);
        let unknown = (0x31E3, 0x1600);
        for (ids, asked) in [
            (vec![other_vendor], other_vendor),
            (vec![other_vendor], V2),
            (vec![unknown], unknown),
            // In firmware update mode.
            (vec![(0x31E3, 0x134F)], (0x31E3, 0x134F)),
            (vec![(0x31E3, 0x134F)], V2),
            (vec![(0x31E3, 0x121F)], (0x31E3, 0x1210)),
            (vec![(0x03EB, 0x2402)], (0x31E3, 0x1100)),
            // Two boards of one model.
            (vec![V2, V2], V2),
            (vec![V2, (0x31E3, 0x1341)], V2),
        ] {
            assert_eq!(attempt(plugged(&ids), asked, false), none, "{ids:04x?}");
        }
        for change in [
            (|c| c.usage_page = 0x1337) as fn(&mut Collection),
            |c| c.usage = 2,
            |c| c.input_report = 65,
            |c| c.feature_report = 9,
        ] {
            let mut usb = plugged(&[V2]);
            change(&mut usb.collections[0]);
            assert_eq!(attempt(usb, V2, false), none);
        }
        assert_eq!(attempt(plugged(&[V2]), V2, true), none, "called off");
    }

    #[test]
    fn every_kind_of_binding_has_its_use() {
        for (binding, expected) in [
            (0x4501, FnUse::Function),
            (0x5201, FnUse::Arrow),
            (0x4E01, FnUse::Navigate),
            (0x02_4901, FnUse::Other), // Shift + Insert
            (0xCD03, FnUse::Media),
            (0xE203, FnUse::Volume),
            (0x0104, FnUse::Brightness),
            (0x0804, FnUse::Profile),
            (0x0E04, FnUse::Profile),
            (0x0A04, FnUse::Lock),
            (0x0105, FnUse::Navigate),
            (0x1234_5608, FnUse::Other), // an action of Wooting's background service
        ] {
            assert_eq!(use_of(binding), expected, "{binding:#x}");
        }
    }

    #[test]
    fn the_older_bytes_mean_the_same_keys() {
        for (byte, binding) in [
            (1, 0x0401),
            (46, 0x3101),
            (48, 0x3301),
            (66, 0x4501),
            (79, 0x5201),
            (81, 0x5401),
            (83, 0x5501),
            (96, 0x6201),
            (99, 0xE001),
            (106, 0xE701),
            (118, 0x7301),
            (224, 0x0104),
            (228, 0x0504),
            (229, 0x0604),
            (230, 0x0804),
            (231, 0x0904),
            (232, 0x0A04),
            (236, 0x0E04),
            (255, 0),
        ] {
            assert_eq!(binding_of_byte(byte), binding, "{byte}");
        }
    }
}
