//! Where a vendor library is. Until the install flow (M3) exists, the owner points to it by hand.
// shortcut: env variable only, replace with the providers folder lookup in M3.

use std::path::PathBuf;

/// Name of the variable that holds the library path of provider `id`, e.g. `wooting-rgb` is
/// `LED_SETTER_SDK_WOOTING_RGB`.
fn variable(id: &str) -> String {
    let id: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    format!("LED_SETTER_SDK_{id}")
}

pub fn locate(id: &str) -> Option<PathBuf> {
    std::env::var_os(variable(id))
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_names() {
        assert_eq!(variable("wooting-rgb"), "LED_SETTER_SDK_WOOTING_RGB");
        assert_eq!(variable("fake"), "LED_SETTER_SDK_FAKE");
    }

    #[test]
    fn unset_variable_is_none() {
        assert_eq!(locate("surely-not-set-xyz"), None);
    }
}
