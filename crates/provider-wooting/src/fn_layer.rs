//! What the `Fn` layer of a Wooting holds and the colours its user gave it, asked of the board on its own HID
//! interface (usage page `FF55`) the way Wootility asks when it opens. Learnt by reading what the web Wootility does;
//! no code of it is used.
//!
//! A question is a feature report: report id 1, `D1 DA`, the command, and a parameter of 4 bytes. The answer is an
//! input report: report id, `D1 DA`, the command, a status, the length of the body (2 bytes), the body. Numbers are
//! little endian. Only the commands of [`Command`] exist here, and each of them only reads.

use std::io;

use led_core::{
    BoardProfile, FnInterface, FnLayer, FnLight, FnUse, HidPort, KeySetup, KeyUse, RapidTrigger,
    Rgb,
};

pub const FN_INTERFACE: FnInterface = FnInterface {
    usage_page: 0xFF55,
    read,
    read_keys,
};

const MAGIC: [u8; 2] = [0xD1, 0xDA];
/// Report id, magic, command, status, length.
const HEADER: usize = 7;

/// The layer `Fn 1` opens. 0 is the one without `Fn`.
const FN_LAYER: u32 = 1;

/// Stands for "no profile": the maps for all of them.
const ALL_PROFILES: u32 = 0xFFFF;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Command {
    ActiveProfile = 11,
    /// The actuation point and rapid trigger of a profile.
    ProfileKeys = 39,
    /// What the keys of a profile do on a gamepad: empty when it has none.
    GamepadKeys = 40,
    /// The light of a profile: its brightness and its effect.
    ProfileLight = 50,
    /// The keys of a profile that do more than one thing, from the one with the number in the third byte on.
    AdvancedKeys = 52,
    /// The keys of a profile whose rapid trigger is not that of the profile: empty when there are none.
    OwnRapidTrigger = 61,
    /// The switches in the board.
    Switches = 82,
    /// The name, the colour and the icon of a profile of the board.
    ProfileLooks = 55,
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
    let active = ask(port, Command::ActiveProfile, 0)?.unwrap_or_default();
    let byte = |at: usize| u32::from(active.get(at).copied().unwrap_or(0));
    Ok((byte(0) | byte(1) << 8, byte(0) | byte(1) << 24))
}

/// Reads the active profile and what its keys do without `Fn`.
fn read_keys(port: &mut dyn HidPort) -> io::Result<KeySetup> {
    let (id, _) = active_profile(port)?;
    for form in FORMS {
        if let Some(rows) = layer(port, form, id, 0)? {
            let with_fn = layer(port, form, id, FN_LAYER)?.unwrap_or_default();
            let uses = |rows: &[Vec<Binding>]| cells(rows, |_, _, &binding| key_use(binding));
            return Ok(KeySetup {
                profile: read_profile(port, id)?,
                keys: uses(&rows),
                with_fn: uses(&with_fn),
            });
        }
    }
    Err(io::ErrorKind::Unsupported.into())
}

fn read_profile(port: &mut dyn HidPort, id: u32) -> io::Result<BoardProfile> {
    let name = profile_name(port, id)?;
    let keys = ask(port, Command::ProfileKeys, id)?.unwrap_or_default();
    let base = message(&keys, 1).unwrap_or_default();
    let (depth, rapid) = (number(base, 1), number(base, 3));
    let travel = travel(port)?;
    let way = |field| hundredths(number(base, field)?, travel?);
    let actuation = way(1);
    // The second one is there, and not 0, when a key goes up another way than down.
    let (press, release) = (way(4), way(8).filter(|&up| up > 0));
    let rapid_trigger = match (depth, rapid) {
        (None, _) => None,
        (_, Some(1..)) => Some(RapidTrigger::On),
        _ => {
            let own = ask(port, Command::OwnRapidTrigger, id)?;
            Some(if own.is_none_or(|keys| keys.is_empty()) {
                RapidTrigger::Off
            } else {
                RapidTrigger::SomeKeys
            })
        }
    };
    Ok(BoardProfile {
        id,
        name,
        actuation,
        rapid_trigger,
        rapid_press: press,
        rapid_release: release,
        socd: has_socd(port, id)?,
        analog: is_analog(port, id)?,
        tachyon: number(base, 5).is_some_and(|on| on != 0),
        brightness: brightness(port, id)?,
    })
}

/// How bright the profile is: field 1 of its base, field 1. Wootility turns it down with Tachyon mode.
fn brightness(port: &mut dyn HidPort, id: u32) -> io::Result<Option<u8>> {
    let light = ask(port, Command::ProfileLight, id)?.unwrap_or_default();
    let value = message(&light, 1).and_then(|base| number(base, 1));
    Ok(value.and_then(|value| u8::try_from(value).ok()))
}

/// Whether keys of the profile are set to move or press something on a gamepad (field 1).
fn is_analog(port: &mut dyn HidPort, id: u32) -> io::Result<bool> {
    let body = ask(port, Command::GamepadKeys, id)?.unwrap_or_default();
    Ok(message(&body, 1).is_some_and(|keys| !keys.is_empty()))
}

/// Whether a pair of keys has SOCD: an item (field 1) with that kind of setup (field 5).
fn has_socd(port: &mut dyn HidPort, id: u32) -> io::Result<bool> {
    let mut seen = 0;
    // The board tells them a few at a time, and how many there are.
    loop {
        let body = ask(port, Command::AdvancedKeys, id | seen << 16)?.unwrap_or_default();
        let items = rows(&body).ok_or_else(nonsense)?;
        if items.iter().any(|item| message(item, 5).is_some()) {
            return Ok(true);
        }
        let total = number(&body, 3).unwrap_or(0);
        seen += items.len() as u32;
        if items.is_empty() || u64::from(seen) >= total || seen > 0xFF {
            return Ok(false);
        }
    }
}

/// How far the switches of the board go, in hundredths of a millimetre. `None`: firmware that does not tell its
/// switches, or a switch that came later than this list.
fn travel(port: &mut dyn HidPort) -> io::Result<Option<u32>> {
    /// By the number the firmware has for the switch, in twentieths of a millimetre.
    const TRAVEL: [u8; 51] = [
        80, 80, 66, 68, 68, 68, 70, 68, 68, 66, 68, 64, 68, 66, 70, 70, 64, 68, 66, 68, 68, 70, 69,
        64, 70, 68, 68, 70, 68, 68, 66, 64, 66, 70, 80, 76, 68, 70, 64, 70, 64, 80, 68, 68, 68, 70,
        70, 68, 68, 40, 66,
    ];
    let switches = ask(port, Command::Switches, 0)?.unwrap_or_default();
    let base = message(&switches, 2);
    let kind = base.map(|base| number(base, 1).unwrap_or(0));
    let travel = kind.and_then(|kind| TRAVEL.get(usize::try_from(kind).ok()?));
    Ok(travel.map(|&t| u32::from(t) * 5))
}

/// A depth as the board has it, a part of the whole way: of 255 in older firmware, or of 14 bits, with bit 14 set.
fn hundredths(depth: u64, travel: u32) -> Option<u16> {
    let (part, whole) = match depth {
        0..=0xFF => (depth, 0xFF),
        0x4000..=0x7FFF => (depth & 0x3FFF, 0x3FFF),
        _ => return None,
    };
    u16::try_from((part * u64::from(travel) + whole / 2) / whole).ok()
}

/// The message in this field.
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

/// The name of a profile: field 1 of its looks. One of the board without a name is called after its key, `P1` to
/// `P4`; one that is linked to a program has no key.
fn profile_name(port: &mut dyn HidPort, id: u32) -> io::Result<String> {
    let looks = ask(port, Command::ProfileLooks, id)?.unwrap_or_default();
    let name = message(&looks, 1).and_then(|name| std::str::from_utf8(name).ok());
    Ok(match name.map(str::trim) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ if id <= 0xFF => format!("P{}", id + 1),
        _ => String::new(),
    })
}

/// Reads the colours of the layer. Firmware without them is asked for the key map, in the newer form or else in the
/// older one.
fn read(port: &mut dyn HidPort) -> io::Result<FnLayer> {
    let (profile, for_colours) = active_profile(port)?;
    if let Some(colours) = colours(port, for_colours)? {
        return Ok(colours);
    }
    for form in FORMS {
        if let Some(with_fn) = layer(port, form, profile, FN_LAYER)? {
            let without = layer(port, form, profile, 0)?.unwrap_or_default();
            return Ok(uses(&with_fn, &without));
        }
    }
    Err(io::ErrorKind::Unsupported.into())
}

type Decode = fn(&[u8]) -> Option<Vec<Vec<Binding>>>;

/// The two forms of a key map, the newer one first: how to ask for that of a profile and that for all, and how the
/// answer is read.
const FORMS: [(Command, Command, Decode); 2] = [
    (Command::ProfileBindings, Command::GlobalBindings, bindings),
    (Command::ProfileBytes, Command::GlobalBytes, bytes),
];

/// The bindings of a layer of a profile. `None`: the firmware does not know this form.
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
        ask(port, global, ALL_PROFILES | layer << 16)?.unwrap_or_default()
    } else {
        own
    };
    decode(&body).map(Some).ok_or_else(nonsense)
}

fn nonsense() -> io::Error {
    io::Error::other("the Fn layer of the keyboard makes no sense")
}

/// The keys with a colour; black is how the board says none. `None`: the firmware keeps no colours for its layers.
fn colours(port: &mut dyn HidPort, profile: u32) -> io::Result<Option<FnLayer>> {
    let mut rows = Vec::new();
    for half in 0..2 {
        let param = profile | FN_LAYER << 8 | half << 16;
        let Some(body) = ask(port, Command::LayerColours, param)? else {
            return Ok(None);
        };
        if body.is_empty() {
            return Ok(Some(FnLayer::new()));
        }
        rows.extend(bindings(&body).ok_or_else(nonsense)?);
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
    const OK: u8 = 0x88;
    const UNKNOWN: u8 = 0x66;
    const UNSUPPORTED: u8 = 0xAA;
    let mut question = vec![1, MAGIC[0], MAGIC[1], command as u8];
    question.extend(param.to_le_bytes());
    let answer = port.ask(&question, &|report| {
        report.len() >= HEADER && report[1..3] == MAGIC && report[3] == command as u8
    })?;
    match answer[4] {
        OK => {}
        UNKNOWN | UNSUPPORTED => return Ok(None),
        status => {
            return Err(io::Error::other(format!(
                "{command:?}: the keyboard answered {status:#04x}"
            )));
        }
    }
    let len = usize::from(u16::from_le_bytes([answer[5], answer[6]]));
    let body = answer.get(HEADER..HEADER + len);
    body.map(|b| Some(b.to_vec()))
        .ok_or_else(|| io::Error::other(format!("{command:?}: the answer is cut short")))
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

/// What goes on the cap of a key with this binding.
fn key_use(binding: Binding) -> Option<KeyUse> {
    let [kind, low, high, text @ ..] = binding.to_le_bytes();
    let name = match kind {
        // With modifiers it is a shortcut, for which a cap has no room.
        KEY if low != 0 && high == 0 => return Some(KeyUse::Key(low)),
        CONSUMER => match u16::from_le_bytes([low, high]) {
            0xB5 => "Next",
            0xB6 => "Prev",
            0xB7 => "Stop",
            0xCD => "Play",
            0xE2 => "Mute",
            0xE9 => "Vol+",
            0xEA => "Vol-",
            _ => return None,
        },
        BOARD => match low {
            1 => "Bri+",
            2 => "Bri-",
            3 => "P2",
            4 => "P3",
            5 => "P4",
            6 => "P1",
            8 => "Mode",
            9 => "Fn",
            10 => "Lock",
            12 => "Fn2",
            13 => "Fn3",
            14 => "Cycle",
            _ => return None,
        },
        TEXT => {
            let mut bytes = vec![low, high];
            bytes.extend(text);
            let text = String::from_utf8(bytes).ok()?;
            let text = text.trim_end_matches('\0');
            return (!text.is_empty()).then(|| KeyUse::Named(text.to_owned()));
        }
        _ => return None,
    };
    Some(KeyUse::Named(name.to_owned()))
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
                    Value::Bytes(mut packed) if field == 1 => {
                        while !packed.is_empty() {
                            out.push(varint(&mut packed)?);
                        }
                    }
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
        out.push((tag >> 3, value));
    }
    Some(out)
}

fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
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
    use std::collections::HashMap;

    use super::*;

    /// A board that answers from a table; what it does not have it does not support.
    #[derive(Default)]
    struct Board {
        answers: HashMap<(u8, u32), Vec<u8>>,
        asked: Vec<(u8, u32)>,
        status: Option<u8>,
        cut: usize,
    }

    impl Board {
        fn with(mut self, command: Command, param: u32, body: &[u8]) -> Self {
            self.answers.insert((command as u8, param), body.to_vec());
            self
        }
    }

    impl HidPort for Board {
        fn ask(
            &mut self,
            question: &[u8],
            is_answer: &dyn Fn(&[u8]) -> bool,
        ) -> io::Result<Vec<u8>> {
            let [1, 0xD1, 0xDA, command, a, b, c, d] = *question else {
                panic!("not a question: {question:?}");
            };
            let param = u32::from_le_bytes([a, b, c, d]);
            self.asked.push((command, param));
            let body = self.answers.get(&(command, param));
            let status = self
                .status
                .unwrap_or(if body.is_some() { 0x88 } else { 0xAA });
            let body = body.cloned().unwrap_or_default();
            let len = (body.len() as u16).to_le_bytes();
            let mut report = vec![3, 0xD1, 0xDA, command, status, len[0], len[1]];
            report.extend(body);
            report.truncate(report.len() - self.cut);
            let mut other = report.clone();
            other[3] ^= 1;
            assert!(!is_answer(&other), "the answer to another program");
            assert!(is_answer(&report));
            Ok(report)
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

    fn new_form(rows: &[&[Binding]]) -> Vec<u8> {
        let packed = |row: &&[Binding]| {
            let mut out = Vec::new();
            row.iter().for_each(|&n| put_varint(&mut out, n));
            out
        };
        message(&rows.iter().map(packed).collect::<Vec<_>>())
    }

    const PROFILE_FN: u32 = 1 << 16;
    const GLOBAL: u32 = 0xFFFF;
    const GLOBAL_FN: u32 = 0x1_FFFF;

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
            )
            .with(ProfileLooks, 3, b"\x0a\x05Setas\x12\x02\x08\x01")
            .with(ProfileKeys, 3, &TENTH_WITH_RT)
            .with(Switches, 0, &[0x12, 2, 8, 1])
            .with(AdvancedKeys, 3, &SOCD_AND_SNAPPY)
            .with(ProfileLight, 3, &SEVENTY_PERCENT);
        let named = |name: &str| KeyUse::Named(name.into());
        let setup = read_keys(&mut board).unwrap();
        assert_eq!(setup.profile.id, 3);
        assert_eq!(
            setup.profile.summary(),
            "Setas \u{b7} 0.1 mm \u{b7} RT 0.1 mm \u{b7} SOCD \u{b7} Tachyon \u{b7} Light 70%"
        );
        assert_eq!(setup.profile.brightness, Some(179));
        assert_eq!(
            setup.keys,
            [
                ((0, 0), KeyUse::Key(0x52)),
                ((1, 0), KeyUse::Key(0x65)),
                ((1, 1), named("Fn")),
            ]
        );
        assert_eq!(
            setup.with_fn,
            [((0, 0), KeyUse::Key(0x3A)), ((0, 1), named("P1"))]
        );
        let mut board = Board::default()
            .with(ActiveProfile, 0, &[0, 0])
            .with(ProfileBindings, 0, &[])
            .with(ProfileBindings, PROFILE_FN, &[])
            .with(GlobalBindings, GLOBAL, &new_form(&[&[0x0401]]));
        let setup = read_keys(&mut board).unwrap();
        assert_eq!(setup.profile.name, "P1", "firmware without names");
        assert_eq!(setup.keys, [((0, 0), KeyUse::Key(4))]);
        assert!(read_keys(&mut Board::default()).is_err());
        assert_eq!(key_use(0xE903), Some(named("Vol+")));
        assert_eq!(key_use(0), None);
        let heart = u64::from_le_bytes([7, 0xE2, 0x9D, 0xA4, 0xEF, 0xB8, 0x8F, 0]);
        assert_eq!(key_use(heart), Some(named("\u{2764}\u{fe0f}")));
    }

    /// What a 60HE V2 answered for a profile that Wootility turned down for Tachyon mode.
    const SEVENTY_PERCENT: [u8; 13] = [
        0x0A, 0x0B, 0x08, 0xB3, 0x01, 0x10, 0xFF, 0xFF, 0x03, 0x18, 0xFF, 0xFF, 0x03,
    ];

    /// What a 60HE V2 answered for a profile that actuates at 0.1 mm and has rapid trigger and Tachyon mode.
    const TENTH_WITH_RT: [u8; 22] = [
        0x0A, 0x14, 0x08, 0x9A, 0x83, 0x01, 0x10, 0x01, 0x18, 0x01, 0x20, 0x9A, 0x83, 0x01, 0x28,
        0x01, 0x30, 0x02, 0x38, 0x00, 0x48, 0x01,
    ];

    /// From the same profile: SOCD on A and D, Rappy Snappy on Tab and Alt.
    const SOCD_AND_SNAPPY: [u8; 29] = [
        0x0A, 0x0C, 0x2A, 0x06, 0x08, 0x63, 0x10, 0x04, 0x18, 0x00, 0x40, 0x61, 0x48, 0x00, 0x0A,
        0x0B, 0x22, 0x05, 0x08, 0xA2, 0x01, 0x10, 0x00, 0x40, 0x40, 0x48, 0x00, 0x10, 0x00,
    ];

    #[test]
    fn a_profile_with_keys_on_a_gamepad_is_analog() {
        // The start of what a 60HE V2 answered for a profile with a gamepad, and one with the switch but no keys.
        let mapped = [0x0A, 0x05, 0x12, 0x03, 0x0A, 0x01, 0x20, 0x10, 0x01];
        let mut board = Board::default()
            .with(Command::GamepadKeys, 2, &mapped)
            .with(Command::GamepadKeys, 1, &[0x10, 1])
            .with(Command::GamepadKeys, 0, &[]);
        assert!(is_analog(&mut board, 2).unwrap());
        assert!(!is_analog(&mut board, 1).unwrap());
        assert!(!is_analog(&mut board, 0).unwrap());
    }

    #[test]
    fn socd_is_found_on_the_second_page_too() {
        use Command::*;
        let snappy = [
            0x0A, 0x0B, 0x22, 5, 8, 0xA2, 1, 0x10, 0, 0x40, 0x40, 0x48, 0,
        ];
        let first = [&snappy[..], &[0x18, 3]].concat();
        let mut board = Board::default().with(AdvancedKeys, 0, &first);
        assert!(!has_socd(&mut board, 0).unwrap());
        let mut board = Board::default().with(AdvancedKeys, 0, &first).with(
            AdvancedKeys,
            1 << 16,
            &SOCD_AND_SNAPPY,
        );
        assert!(has_socd(&mut board, 0).unwrap());
    }

    #[test]
    fn a_profile_tells_its_actuation_point_and_rapid_trigger() {
        use Command::*;
        // 1.0 mm without rapid trigger, from the same board.
        let one = [0x0A, 8, 0x08, 0x80, 0xA0, 0x01, 0x10, 0x01, 0x18, 0x00];
        let board = || {
            Board::default()
                .with(ProfileLooks, 1, b"\x0a\x04Work")
                .with(ProfileKeys, 1, &one)
        };
        let told = |mut board: Board| read_profile(&mut board, 1).unwrap().summary();
        let tikken = [0x12, 2, 8, 1];
        assert_eq!(
            told(board().with(Switches, 0, &tikken)),
            "Work \u{b7} 1.0 mm"
        );
        // Rapid trigger with another way up than down: 0.1 mm and 0.4 mm.
        let two = [
            0x0A, 14, 0x08, 0x80, 0xA0, 0x01, 0x18, 0x01, 0x20, 0x9A, 0x83, 0x01, 0x40, 0xE6, 0x8C,
            0x01,
        ];
        let two = board().with(ProfileKeys, 1, &two);
        assert_eq!(
            told(two.with(Switches, 0, &tikken)),
            "Work \u{b7} 1.0 mm \u{b7} RT \u{2193}0.1 \u{2191}0.4 mm"
        );
        let some = board().with(OwnRapidTrigger, 1, &[0x0A, 2, 0x18, 1]);
        assert_eq!(told(some), "Work \u{b7} RT some keys", "unknown switches");
        assert_eq!(told(Board::default()), "P2");
        assert_eq!(hundredths(128, 400), Some(201), "older firmware");
        assert_eq!(hundredths(0x99B3, 400), None);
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

    #[test]
    fn the_colours_of_the_user_go_before_what_the_keys_do() {
        use Command::*;
        let mut board = Board::default()
            .with(ActiveProfile, 0, &[0, 0])
            .with(LayerColours, 0x100, &body(REAL_COLOURS[0]))
            .with(LayerColours, 0x1_0100, &body(REAL_COLOURS[1]))
            .with(GlobalBindings, GLOBAL_FN, &body(REAL[1]));
        let layer = read(&mut board).unwrap();
        assert_eq!(board.asked.len(), 3, "the key map is not needed");
        let at = |cell| layer.iter().find(|l| l.0 == cell).map(|l| l.1);
        let colour = |r, g, b| Some(FnLight::Colour(Rgb::new(r, g, b)));
        assert_eq!(at((2, 9)), colour(255, 255, 0), "profile 1");
        assert_eq!(at((3, 7)), colour(0, 0, 255), "previous track");
        assert_eq!(at((4, 8)), colour(0, 255, 0), "mute");
        assert_eq!(at((5, 1)), colour(255, 0, 0), "the key lock");
        assert_eq!(at((3, 6)), None, "a heart, without a colour");
        assert_eq!(at((2, 13)), None, "Shift + Insert, without one");
    }

    #[test]
    fn a_profile_without_colours_lights_nothing() {
        use Command::*;
        let profile = 2 | 1 << 24;
        let mut board = Board::default()
            .with(ActiveProfile, 0, &[2, 1])
            .with(LayerColours, profile | 0x100, &[])
            .with(GlobalBindings, GLOBAL_FN, &body(REAL[1]));
        assert_eq!(read(&mut board).unwrap(), []);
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
            .with(ProfileBytes, 0, &message(&[vec![27, 1, 255]]))
            .with(ProfileBytes, PROFILE_FN, &message(&[vec![55, 196, 255]]));
        assert_eq!(
            read_uses(&mut board).unwrap(),
            [((0, 0), FnUse::Function), ((0, 1), FnUse::Volume)]
        );
    }

    #[test]
    fn a_board_that_knows_neither_form_or_answers_nonsense_is_an_error() {
        use Command::*;
        let kind = |e: io::Error| e.kind();
        assert_eq!(
            read(&mut Board::default()).map_err(kind),
            Err(io::ErrorKind::Unsupported)
        );
        let board = |body: &[u8]| {
            Board::default()
                .with(ActiveProfile, 0, &[0, 0])
                .with(ProfileBindings, PROFILE_FN, body)
        };
        assert!(read(&mut board(&[0x0A, 200, 1])).is_err());
        let busy = Board {
            status: Some(0x77),
            ..board(&[])
        };
        assert!(read(&mut { busy }).is_err());
        let cut = Board {
            cut: 1,
            ..board(&new_form(&[&[0x3A01]]))
        };
        assert!(read(&mut { cut }).is_err());
    }

    #[test]
    fn only_questions_are_ever_sent() {
        use Command::*;
        let all = [
            ActiveProfile,
            LayerColours,
            ProfileBytes,
            GlobalBytes,
            ProfileBindings,
            GlobalBindings,
        ];
        assert_eq!(all.map(|c| c as u8), [11, 57, 48, 89, 90, 91]);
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
