//! What is checked about each file of the `switches/` folder (`docs/SWITCHES.md` A4.1).

use led_core::switches::{SwitchFile, is_reserved_maker, valid_switch_id};

use crate::folder::SourceFile;

/// One refused file: `path` is empty for a problem with the folder as a whole.
#[derive(Debug, PartialEq, Eq)]
pub struct Problem {
    pub path: String,
    pub reason: String,
}

/// The valid switch files, in path order, and a [`Problem`] for every other file.
pub fn check(files: &[SourceFile]) -> (Vec<SwitchFile>, Vec<Problem>) {
    let (mut good, mut problems) = (Vec::new(), Vec::new());
    for file in files {
        match check_one(file) {
            Ok(switch) => good.push(switch),
            Err(reason) => problems.push(Problem {
                path: file.path.clone(),
                reason,
            }),
        }
    }
    (good, problems)
}

fn check_one(file: &SourceFile) -> Result<SwitchFile, String> {
    let id = file
        .path
        .strip_suffix(".json")
        .filter(|id| valid_switch_id(id))
        .ok_or("a switch goes in <maker>/<slug>.json, each part 1 to 48 characters of a-z, 0-9 and '-'")?;
    // The app reads `yours/<slug>` as a file on the user's computer.
    if is_reserved_maker(id) {
        return Err("the maker `yours` is reserved for files on your computer".into());
    }
    let text = std::str::from_utf8(&file.bytes).map_err(|_| "the file is not UTF-8 text")?;
    let switch = SwitchFile::parse(text).map_err(|e| e.to_string())?;
    if switch.id != id {
        return Err(format!(
            "`id` is \"{}\" but the file is switches/{}: they must match",
            switch.id, file.path
        ));
    }
    Ok(switch)
}
