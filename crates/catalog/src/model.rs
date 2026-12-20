//! The catalog file: types, parsing and the checks that every value passes before anything uses it.

use led_core::provider::UsbMatch;
use serde::Deserialize;
#[cfg(test)]
use serde::Serialize;

use crate::{CatalogError, SCHEMA};

// Nothing in the app writes a catalog (`xtask` edits the text), so only the tests serialize these types.

/// `catalog.json`. `serial` only goes up.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub struct Catalog {
    pub schema: u32,
    pub serial: u64,
    pub providers: Vec<ProviderEntry>,
}

/// One vendor SDK, keyed by the id of the built-in provider factory that loads it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub struct ProviderEntry {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub license: String,
    pub license_url: String,
    pub source_url: String,
    /// USB ids of the boards this SDK drives.
    #[serde(rename = "match")]
    pub usb: Vec<CatalogMatch>,
    /// A vendor service that must run for the SDK to work (shown in the UI).
    #[serde(default)]
    pub requires: Option<String>,
    pub artifacts: Vec<Artifact>,
}

/// A downloadable (or, later, system-provided) build of the SDK for one OS and architecture.
/// Unknown `kind`s and their missing fields parse, so a newer catalog does not break an older app: such entries
/// are skipped when an artifact is picked.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub struct Artifact {
    pub os: String,
    pub arch: String,
    pub version: String,
    /// `"download"` is the only kind this build installs.
    pub kind: String,
    #[serde(default)]
    pub url: String,
    /// SHA-256 of the archive, lower-case hex.
    #[serde(default)]
    pub sha256: String,
    /// Archive size in bytes; a download may be 10 % larger, no more.
    #[serde(default)]
    pub size: u64,
    /// The one file unpacked from the archive: the vendor library.
    #[serde(default)]
    pub entry: String,
    /// SHA-256 of that file, lower-case hex. The daemon checks it again on every load.
    #[serde(default)]
    pub entry_sha256: String,
    #[serde(default)]
    pub authenticode_subject: Option<String>,
    #[serde(default)]
    pub min_app_version: Option<String>,
}

/// `{ "vid": "0x31E3", "pid": "0x1400", "pid_mask": "0xFFF0" }`; the mask defaults to `0xFFFF`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(Serialize))]
pub struct CatalogMatch {
    #[serde(deserialize_with = "hex_u16::deserialize")]
    #[cfg_attr(test, serde(serialize_with = "hex_u16::serialize"))]
    pub vid: u16,
    #[serde(deserialize_with = "hex_u16::deserialize")]
    #[cfg_attr(test, serde(serialize_with = "hex_u16::serialize"))]
    pub pid: u16,
    #[serde(deserialize_with = "hex_u16::deserialize", default = "full_mask")]
    #[cfg_attr(test, serde(serialize_with = "hex_u16::serialize"))]
    pub pid_mask: u16,
}

fn full_mask() -> u16 {
    0xFFFF
}

impl From<CatalogMatch> for UsbMatch {
    fn from(m: CatalogMatch) -> Self {
        UsbMatch {
            vid: m.vid,
            pid: m.pid,
            pid_mask: m.pid_mask,
        }
    }
}

mod hex_u16 {
    use serde::{Deserialize, Deserializer, de::Error};

    #[cfg(test)]
    pub fn serialize<S: serde::Serializer>(v: &u16, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("0x{v:04X}"))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
        let text = String::deserialize(d)?;
        let digits = text
            .strip_prefix("0x")
            .or_else(|| text.strip_prefix("0X"))
            .ok_or_else(|| D::Error::custom(format!("{text:?} is not a 0x… hex number")))?;
        u16::from_str_radix(digits, 16)
            .map_err(|e| D::Error::custom(format!("{text:?} is not a 16-bit hex number: {e}")))
    }
}

impl Catalog {
    /// Parses and checks a catalog. Reads only the schema first: a newer file whose other fields changed shape is
    /// `UnknownSchema`, not a parse error.
    pub fn parse(json: &str) -> Result<Self, CatalogError> {
        #[derive(Deserialize)]
        struct Head {
            schema: u32,
        }
        let head: Head = serde_json::from_str(json)?;
        if head.schema != SCHEMA {
            return Err(CatalogError::UnknownSchema(head.schema));
        }
        let catalog: Catalog = serde_json::from_str(json)?;
        catalog.validate()?;
        Ok(catalog)
    }

    /// Pretty JSON as `catalog.json` is written, for building test catalogs.
    #[cfg(test)]
    pub fn to_json(&self) -> Result<String, CatalogError> {
        Ok(serde_json::to_string_pretty(self)? + "\n")
    }

    pub fn provider(&self, id: &str) -> Option<&ProviderEntry> {
        self.providers.iter().find(|p| p.id == id)
    }

    /// Every check a value needs before a path, a URL or a hash taken from it is used.
    pub fn validate(&self) -> Result<(), CatalogError> {
        let bad = |what: String| Err(CatalogError::Invalid(what));
        for (i, p) in self.providers.iter().enumerate() {
            if !is_provider_id(&p.id) {
                return bad(format!("provider id {:?} is not 1-64 of a-z 0-9 - _", p.id));
            }
            if self.providers[..i].iter().any(|q| q.id == p.id) {
                return bad(format!("provider id {} appears twice", p.id));
            }
            for (what, url) in [
                ("license_url", &p.license_url),
                ("source_url", &p.source_url),
            ] {
                if !is_https(url) {
                    return bad(format!("{}: {what} {url:?} is not https://", p.id));
                }
            }
            for a in p.artifacts.iter().filter(|a| a.kind == "download") {
                a.validate()
                    .map_err(|e| CatalogError::Invalid(format!("{} {}: {e}", p.id, a.version)))?;
            }
        }
        Ok(())
    }
}

impl ProviderEntry {
    /// The USB matches as the provider factories state them.
    pub fn usb_matches(&self) -> Vec<UsbMatch> {
        self.usb.iter().map(|&m| m.into()).collect()
    }

    /// The newest `download` build for this OS and architecture that `app_version` can install.
    pub fn artifact_for(&self, os: &str, arch: &str, app_version: &str) -> Option<&Artifact> {
        self.artifacts
            .iter()
            .filter(|a| a.kind == "download" && a.os == os && a.arch == arch)
            .filter(|a| {
                a.min_app_version
                    .as_deref()
                    .is_none_or(|min| version_key(app_version) >= version_key(min))
            })
            .max_by_key(|a| version_key(&a.version))
    }
}

impl Artifact {
    /// What an install relies on: an https URL, hashes, a safe version and file name. Run on every artifact before it
    /// is used, whichever file it came from.
    pub fn validate(&self) -> Result<(), String> {
        if !is_https(&self.url) {
            return Err(format!("url {:?} is not https://", self.url));
        }
        if !is_plain_name(&self.version, 32) || self.version.starts_with('.') {
            return Err(format!("version {:?} is not a plain version", self.version));
        }
        for (what, hash) in [
            ("sha256", &self.sha256),
            ("entry_sha256", &self.entry_sha256),
        ] {
            if !is_sha256_hex(hash) {
                return Err(format!("{what} {hash:?} is not 64 hex digits"));
            }
        }
        if self.size == 0 {
            return Err("size is 0".into());
        }
        if !is_safe_relative(&self.entry) {
            return Err(format!(
                "entry {:?} is not a safe relative path",
                self.entry
            ));
        }
        Ok(())
    }

    /// The host name of the download URL, for the consent dialog.
    pub fn host(&self) -> &str {
        let rest = self.url.split_once("://").map_or("", |(_, rest)| rest);
        rest.split(['/', '?', '#']).next().unwrap_or("")
    }

    /// Largest download accepted: `size` plus 10 %.
    pub fn download_limit(&self) -> u64 {
        self.size.saturating_add(self.size / 10)
    }
}

/// `https://` followed by a host without user info.
pub fn is_https(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !host.contains('@') && !host.chars().any(char::is_whitespace)
}

pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A provider id: 1-64 of `A-Za-z0-9_-`. It names a folder, a command-line argument and a catalog entry.
pub fn is_provider_id(id: &str) -> bool {
    is_plain_name(id, 64) && !id.contains('.')
}

/// 1 to `max` of `A-Za-z0-9._-`: safe as one path component (ids and versions become folder names).
pub fn is_plain_name(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s != "."
        && s != ".."
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// `a/b.dll`: forward slashes, no empty, `.` or `..` part, no drive letter, no backslash, no colon.
pub fn is_safe_relative(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 260
        && !path.contains(['\\', ':', '\0'])
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Dotted numbers as a comparable key: `1.10.0` > `1.9.0`. Non-numeric parts count as 0.
pub fn version_key(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| {
            part.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .unwrap_or(0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_only_and_no_user_info() {
        assert!(is_https("https://github.com/x/y.zip"));
        assert!(is_https("HTTPS://github.com"));
        for url in [
            "http://github.com/x",
            "ftp://x/y",
            "https://",
            "https:///x",
            "https://user@evil.example/x",
            "github.com/x",
            "file:///C:/x",
            "",
        ] {
            assert!(!is_https(url), "{url}");
        }
    }

    #[test]
    fn relative_paths_and_names() {
        for ok in ["a.dll", "bin/a.dll"] {
            assert!(is_safe_relative(ok), "{ok}");
        }
        for bad in [
            "", "../a", "a/../b", "/a", "a//b", "C:/a", "a\\b", "./a", "a/",
        ] {
            assert!(!is_safe_relative(bad), "{bad}");
        }
        assert!(is_plain_name("1.8.0", 32));
        assert!(!is_plain_name("..", 32));
        assert!(!is_plain_name("a/b", 32));
        assert!(!is_plain_name("", 32));
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(version_key("1.10.0") > version_key("1.9.9"));
        assert!(version_key("0.3.0") <= version_key("0.3.0"));
        assert!(version_key("0.2.9") < version_key("0.3.0"));
    }

    #[test]
    fn hex_ids_round_trip_and_the_mask_defaults() {
        let m: CatalogMatch = serde_json::from_str(r#"{"vid":"0x31E3","pid":"0x1400"}"#).unwrap();
        assert_eq!(
            (m.vid, m.pid, m.pid_mask),
            (0x31E3, 0x1400, 0xFFFF),
            "no mask means an exact PID"
        );
        let json = serde_json::to_string(&m).unwrap();
        assert!(json.contains("\"0x31E3\""), "{json}");
        assert!(serde_json::from_str::<CatalogMatch>(r#"{"vid":"31E3","pid":"0x1"}"#).is_err());
        assert!(serde_json::from_str::<CatalogMatch>(r#"{"vid":"0x1FFFF","pid":"0x1"}"#).is_err());
    }

    #[test]
    fn a_newer_schema_is_unknown_even_when_its_shape_changed() {
        let err = Catalog::parse(r#"{"schema":2,"serial":"not a number"}"#).unwrap_err();
        assert!(matches!(err, CatalogError::UnknownSchema(2)), "{err}");
    }

    #[test]
    fn artifact_for_picks_the_newest_the_app_can_install() {
        let art = |version: &str, min: Option<&str>, os: &str| Artifact {
            os: os.into(),
            arch: "x86_64".into(),
            version: version.into(),
            kind: "download".into(),
            url: "https://x/y.zip".into(),
            sha256: "0".repeat(64),
            size: 1,
            entry: "a.dll".into(),
            entry_sha256: "0".repeat(64),
            authenticode_subject: None,
            min_app_version: min.map(str::to_owned),
        };
        let p = ProviderEntry {
            id: "x".into(),
            name: "X".into(),
            vendor: "X".into(),
            license: "MIT".into(),
            license_url: "https://x".into(),
            source_url: "https://x".into(),
            usb: vec![],
            requires: None,
            artifacts: vec![
                art("1.0.0", None, "windows"),
                art("1.2.0", Some("0.9.0"), "windows"),
                art("1.1.0", None, "windows"),
                art("9.0.0", None, "linux"),
            ],
        };
        assert_eq!(
            p.artifact_for("windows", "x86_64", "1.0.0")
                .unwrap()
                .version,
            "1.2.0"
        );
        assert_eq!(
            p.artifact_for("windows", "x86_64", "0.3.0")
                .unwrap()
                .version,
            "1.1.0"
        );
        assert!(p.artifact_for("macos", "x86_64", "1.0.0").is_none());
    }
}
