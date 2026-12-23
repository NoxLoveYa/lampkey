//! Step 1: find the keyboard and decide whether it may be sent anything. Nothing is sent here.

use std::collections::{BTreeMap, BTreeSet};

use provider_redragon::{
    gate::{self, Collection, NoPick},
    hid::{self, Interface},
};

use crate::log::Log;

pub fn keyboard(log: &mut Log) -> Option<Interface> {
    println!("Step 1 of 6: looking for the keyboard. Nothing is sent to it.");
    let all = match hid::interfaces() {
        Ok(all) => all,
        Err(e) => {
            println!("Windows would not list the devices ({e}). Nothing was sent.");
            log.line(format!(
                "gate=list_error error={}",
                e.raw_os_error().unwrap_or(0)
            ));
            return None;
        }
    };
    let (mut ours, others): (Vec<_>, Vec<_>) = all
        .into_iter()
        .partition(|i| (i.collection.vid, i.collection.pid) == (gate::VID, gate::PID));

    let Some(first) = ours.first() else {
        absent(&others, log);
        return None;
    };
    let c = &first.collection;
    // Firmware text: kept to one line so that it cannot break the log format.
    let product: String = c
        .product
        .chars()
        .filter(|c| !c.is_control() && *c != '"')
        .collect();
    println!(
        "Found a keyboard: VID {:04X}, PID {:04X}, version {:04X}, product \"{product}\".",
        c.vid, c.pid, c.version
    );
    log.line(format!(
        "keyboard vid={:04X} pid={:04X} version={:04X} product=\"{product}\"",
        c.vid, c.pid, c.version
    ));
    for interface in &ours {
        let c = &interface.collection;
        println!(
            "  usage page {:04X}, usage {}: {}",
            c.usage_page,
            c.usage,
            reports_in_words(c)
        );
        let refused = match gate::check(c) {
            Ok(()) => "no".into(),
            Err(refusal) => format!("{refusal:?}"),
        };
        log.line(format!("collection {} refused={refused}", fields(c)));
    }

    match gate::pick(ours.iter().map(|i| &i.collection)) {
        Ok(index) => {
            println!("It is the kind this check was made for.");
            log.line("gate=pass");
            Some(ours.swap_remove(index))
        }
        Err(NoPick::Several) => {
            println!(
                "\nMore than one such keyboard is plugged in. Unplug the others and run this program again.\n\
                 Nothing was sent."
            );
            log.line("gate=several");
            None
        }
        Err(NoPick::Differs | NoPick::Absent) => {
            println!(
                "\nThis keyboard is not set up the way this check expects, so nothing was sent to it.\n\
                 Please send us the log: it tells us what is different."
            );
            log.line("gate=differs");
            None
        }
    }
}

/// The keyboard may have another id: list the vendor parts of everything that types.
fn absent(others: &[Interface], log: &mut Log) {
    println!(
        "\nNo keyboard with VID 258A and PID 0049 was found. Nothing was sent.\n\
         Please check that:\n\
         - the keyboard is connected with its USB cable,\n\
         - it is switched to wired (USB) mode, not 2.4 GHz or Bluetooth,\n\
         - the Redragon software is closed.\n\
         Then run this program again. If it still fails, send us the log."
    );
    log.line("gate=absent");
    let typing: BTreeSet<(u16, u16)> = others
        .iter()
        .map(|i| &i.collection)
        .filter(|c| (c.usage_page, c.usage) == (1, 6))
        .map(|c| (c.vid, c.pid))
        .collect();
    // A map, so two of the same device give one line.
    let vendor: BTreeMap<String, String> = others
        .iter()
        .map(|i| &i.collection)
        .filter(|c| c.usage_page >= 0xFF00 && typing.contains(&(c.vid, c.pid)))
        .map(|c| {
            let screen = format!(
                "  VID {:04X}, PID {:04X}, usage page {:04X}, usage {}: {}",
                c.vid,
                c.pid,
                c.usage_page,
                c.usage,
                reports_in_words(c)
            );
            (
                format!("other vid={:04X} pid={:04X} {}", c.vid, c.pid, fields(c)),
                screen,
            )
        })
        .collect();
    if !vendor.is_empty() {
        println!("\nOther keyboards that are connected (also written to the log):");
    }
    for (line, screen) in vendor {
        println!("{screen}");
        log.line(line);
    }
}

fn reports_in_words(c: &Collection) -> String {
    if c.features.is_empty() {
        return "no feature reports".into();
    }
    let reports: Vec<String> = c
        .features
        .iter()
        .map(|(id, bits)| format!("feature report {id} = {} bytes", bits.div_ceil(8)))
        .collect();
    reports.join(", ")
}

/// `usage_page=FF00 usage=0001 feature_length=382 reports=8:381`
fn fields(c: &Collection) -> String {
    let reports: Vec<String> = c
        .features
        .iter()
        .map(|(id, bits)| format!("{id}:{}", bits.div_ceil(8)))
        .collect();
    format!(
        "usage_page={:04X} usage={:04X} feature_length={} reports={}",
        c.usage_page,
        c.usage,
        c.feature_len,
        if reports.is_empty() {
            "none".into()
        } else {
            reports.join(",")
        }
    )
}
