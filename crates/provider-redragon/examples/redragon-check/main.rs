//! `redragon-check`: a tester runs it once on a Redragon K652. It finds out whether the live light works on that
//! keyboard, and which LED slot belongs to which key. It writes `redragon-check.txt` as it goes.

#[cfg(windows)]
mod console;
#[cfg(windows)]
mod find;
#[cfg(windows)]
mod keys;
#[cfg(windows)]
mod light;
#[cfg(windows)]
mod log;
#[cfg(windows)]
mod map;

#[cfg(windows)]
fn main() {
    console::quick_edit(false);
    let mut log = log::Log::open();
    log.line(format!(
        "run program=redragon-check version={} windows={}",
        env!("CARGO_PKG_VERSION"),
        log::windows_build()
    ));
    let wait = check(&mut log);
    console::quick_edit(true);
    if wait {
        close(&log);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("redragon-check runs on Windows only.");
}

/// Runs the steps. `false` when the tester pressed Ctrl+C: then the window closes at once.
#[cfg(windows)]
fn check(log: &mut log::Log) -> bool {
    println!(
        "led-setter: Redragon keyboard check\n\
         \n\
         This program looks for your Redragon K652 and tests whether led-setter can light its keys.\n\
         It takes about 10 minutes. Nothing is installed.\n\
         It writes a log as it goes, with no personal data in it.\n\
         Close the Redragon software first if it is running (also the icon near the clock).\n\
         To stop at any time, press Ctrl+C or close this window.\n"
    );

    let Some(interface) = find::keyboard(log) else {
        return true;
    };

    println!(
        "\nStep 2 of 6: your go-ahead.\n\
         The next steps send lighting commands to the keyboard. Please read this first:\n\
         - This command works on two sibling Redragon keyboards (K631 PRO and K617).\n\
         - Nobody has tried it on your model, so there is a small risk that something goes wrong.\n\
         - It only changes the live light.\n\
         - Unplugging the cable and plugging it back in should bring the normal lighting back.\n\
         Type yes and press Enter to go on. Anything else stops here."
    );
    let consent = console::line().is_some_and(|answer| answer == "yes");
    log.line(format!("consent={}", if consent { "yes" } else { "no" }));
    if !consent {
        println!("Stopped. Nothing was sent to the keyboard.");
        return true;
    }

    let keyboard = match interface.open() {
        Ok(keyboard) => keyboard,
        Err(e) => {
            println!(
                "Windows would not open the keyboard ({e}). Close the Redragon software and try again.\n\
                 Nothing was sent."
            );
            log.line(format!("open_error={}", e.raw_os_error().unwrap_or(0)));
            return true;
        }
    };
    steps(&keyboard, log).unwrap_or_else(|e| {
        // The only errors the steps pass up are from `Keyboard::send`.
        log.line(format!("send_error={}", e.raw_os_error().unwrap_or(0)));
        println!(
            "\n\nThe keyboard stopped answering, or Windows refused the command:\n  {e}\n\
             This check stops here. Unplug the keyboard and plug it back in."
        );
        true
    })
}

#[cfg(windows)]
fn steps(keyboard: &provider_redragon::hid::Keyboard, log: &mut log::Log) -> std::io::Result<bool> {
    if !light::first(keyboard, log)? {
        println!(
            "Then this check stops here.\n\
             Unplug the keyboard and plug it back in to get its own lighting back."
        );
        return Ok(true);
    }
    light::speed(keyboard, log)?;
    if map::run(keyboard, log)? == map::Flow::Quit {
        println!(
            "\nStopped. Unplug the keyboard and plug it back in to get its own lighting back."
        );
        return Ok(false);
    }
    light::finish(keyboard, log)?;
    Ok(true)
}

/// A double-clicked window must not vanish before the tester has read it.
#[cfg(windows)]
fn close(log: &log::Log) {
    match log.path() {
        Some(path) => println!(
            "\nThe log is here:\n  {}\nPlease send us that file.",
            path.display()
        ),
        None => println!(
            "\nNo log file could be written. Please send us a picture or a copy of this window."
        ),
    }
    println!("Press Enter to close.");
    console::line();
}
