//! Shared types: key model, layouts, frames, the `Provider` trait, device state, `devices.json`,
//! effect parameters and their dials, profiles and settings (with their files), presets (files, online index,
//! key mapping), switch colour correction (`switches`, `switch_index`), and the IPC messages with their framing.
//! The code that renders effects is in the `effects` crate, which depends on this one.

pub mod brand;
pub mod color;
pub mod device;
pub mod devices_file;
pub mod dial;
pub mod effect;
pub mod fn_layer;
pub mod hid;
pub mod hid_provider;
pub mod index_file;
pub mod input;
pub mod ipc;
pub mod key;
pub mod layout;
pub mod preset;
pub mod preset_builtin;
pub mod preset_index;
pub mod preset_map;
pub mod preset_motion;
pub mod preset_share;
pub mod profile;
pub mod profile_file;
pub mod provider;
pub mod scene;
pub mod settings;
pub mod switch_index;
pub mod switches;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod text;

pub use brand::{Brand, KnownOddity, Layouts};
pub use color::{Frame, Rgb};
pub use dial::{Dial, Dials, Unit};
pub use effect::{BlendMode, Direction, EffectKind, EffectSpec, Layer, Role};
pub use fn_layer::{
    Answered, BoardProfile, FnInterface, FnLayer, FnLight, FnUse, KeyMap, KeySetup, KeyUse,
    Pending, RapidTrigger,
};
pub use hid::{
    AnswerBy, AppId, BoardId, HidAsking, HidBoard, HidBus, HidLight, HidLink, HidPort, HidTurns,
    LightHid, SendBy, VendorHid,
};
pub use hid_provider::{Greeting, HidBrand, HidProvider, Model};
pub use input::{BoardEvent, Cells, KeyEvent, KeyInterface, KeyPress, KeyState, Place, Usages};
pub use key::KeyId;
pub use layout::{KeyDef, Layout, LayoutVariant};
pub use profile::{Profile, ProfileId};
pub use provider::{DeviceId, DeviceInfo, LayoutStatus, Provider, ProviderError, RefusedBoard};
pub use scene::Scene;
pub use settings::Settings;

/// Every crate in the workspace shares one version, and daemon and GUI are one exe.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
