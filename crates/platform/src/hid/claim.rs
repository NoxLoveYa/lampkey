//! Who has a HID interface open in this process: one writer. An interface opened for light is that link's alone, and
//! one that is being asked (`vendor_ask`) is not opened for light meanwhile. Other programs cannot be kept out.

use std::{
    io,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// What an interface is open for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Use {
    Light,
    /// One exchange of questions. Several may hold an interface: one thread asks for the whole process.
    Question,
}

static HELD: Mutex<Vec<(String, Use)>> = Mutex::new(Vec::new());

fn held() -> MutexGuard<'static, Vec<(String, Use)>> {
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Holds an interface until it is dropped.
#[derive(Debug)]
pub(crate) struct Claim {
    path: String,
    used: Use,
}

/// Takes the interface at `path`. An error while it is open for light, and for light while it is open at all.
pub(crate) fn claim(path: &str, used: Use) -> io::Result<Claim> {
    let path = path.to_ascii_lowercase();
    let mut held = held();
    if held
        .iter()
        .any(|(p, other)| *p == path && (used == Use::Light || *other == Use::Light))
    {
        return Err(io::Error::new(
            io::ErrorKind::ResourceBusy,
            "the interface is in use",
        ));
    }
    held.push((path.clone(), used));
    Ok(Claim { path, used })
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut held = held();
        let own = held
            .iter()
            .position(|(p, used)| *p == self.path && *used == self.used);
        if let Some(at) = own {
            held.swap_remove(at);
        }
    }
}
