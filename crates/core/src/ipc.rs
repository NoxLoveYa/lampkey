//! GUI <-> daemon messages and framing: `u32` LE length, then a JSON body.

use std::io::{self, Read, Write};

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    color::{Frame, Rgb},
    device::{DeviceEntry, Event, LayoutCheckState, Topic},
    key::KeyId,
    layout::Layout,
    profile::{Profile, ProfileId, ProfileList},
    provider::DeviceId,
    settings::Settings,
    switches::{CalibrationPattern, SwitchSetting},
};

/// Bump when a message changes shape. A mismatch makes the GUI ask for a restart.
/// 3: profiles, settings, drafts, `Topic::{Preview, Profiles}`.
/// 4: vendor SDK install flow: `DeviceEntry::sdk_offer`, `Request::{ReloadProvider, UnloadProvider}`,
/// `Event::{ProviderChanged, OpenInstall}`.
/// 5: `EffectSpec` colors are a list (`colors`) on every effect but Paint.
/// 6: 4 and 5 merged.
/// 7: switch colour correction: `DeviceEntry::switch`, `Request::{SetSwitch, ShowCalibration, EndCalibration}`.
/// 8: the space bar is five slots `Space.1..5` on 60 / 80 % boards: frames grow by 4 and messages carry `Space.n` key text.
/// 9: `EffectSpec::Scene`, `Layer::blend`; `ShowCalibration::plain`, the keys left out of the correction (left out when empty).
/// 10: `settings` in `EffectSpec`.
/// 11: `Response::Applied`.
/// 12: `Settings::{caps_light, caps_color}`.
/// 13: the sleep mode in `Settings`.
/// 14: `Settings::{lock_light, lock_color}`.
/// 15: `Settings::fn_layer`.
/// 16: `Request::ShowLabels` and `Event::Labels`.
/// 17: `Event::Labels::profile`.
/// 18: `Settings::profile_light`.
/// 19: `BoardProfile::brightness`.
/// 20: `Request::SetLight` and `Event::Light`.
/// 21: `DeviceStatus::Refused`.
pub const PROTOCOL: u32 = 21;
/// Frames above this size are rejected before any allocation.
pub const MAX_FRAME: u32 = 1024 * 1024;

/// What the daemon says (`Response::Error`) when it refuses a calibration request. The GUI shows these words as they
/// are and tells them from other errors by comparing, so both sides use these constants.
pub const CAL_CHECK_RUNNING: &str = "Finish the layout check first.";
pub const CAL_OTHER_WINDOW: &str = "Calibration is already running from another window.";
pub const CAL_NO_LETTERS: &str = "This keyboard has no letter keys to calibrate on.";

/// One connection per GUI. The first request must be `Hello`; the daemon refuses anything else
/// with `Response::Error` until then. After a `Hello` of another [`PROTOCOL`] it refuses everything but `Hello` and
/// `OpenGui` the same way. Each request gets one reply, except `Hello` (a `Hello` reply)
/// and that `Event`s may arrive at any time after `Subscribe`.
///
/// # Profiles and drafts (protocol 3)
///
/// The daemon keeps every profile on disk and one active profile, rendered on all keyboards.
/// There is always at least one profile (the daemon makes "Default" on first start).
///
/// **Draft.** The Lighting screen edits a copy of the active profile. With "Apply live" on, each edit
/// is sent as `PreviewProfile(draft)`: the daemon validates it and renders it instead of the saved
/// profile, without writing anything. `SaveProfile` writes it, `RevertProfile` drops it. A draft
/// ends on `SaveProfile`, `RevertProfile`, `SetActiveProfile`, `DeleteProfile` of its profile, or
/// when the connection that sent it closes. `ActiveProfile::unsaved` says a draft is live.
/// The GUI keeps its own "differs from saved" comparison for the Save button; the flag matters to
/// the tray and to a second GUI connection.
///
/// **M1 painting.** `SetStaticColor`, `SetKeyColors` and `SetFrame` stay and edit the active
/// *draft*, then apply it live like `PreviewProfile` (so `unsaved` becomes true and they are
/// saved with `SaveProfile`, dropped with `RevertProfile`):
/// - `SetKeyColors`: merges the keys into the draft's top-most enabled Paint layer; adds a Paint
///   layer on top when there is none. Over `MAX_PAINT_KEYS` keys: `Error`.
/// - `SetStaticColor`: replaces the draft's layers with one Static layer.
/// - `SetFrame`: replaces the draft's layers with one Paint layer holding every key of the
///   device's layout.
///
/// `device` selects the layout to check against, but the profile (and so the paint) applies to
/// every keyboard. `GetFrame` returns the profile's frame as authored: before brightness and the switch
/// correction, so a client that paints from it does not correct twice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Hello {
        protocol: u32,
        app_version: String,
    },
    /// Open the GUI, or bring it forward when it already runs.
    OpenGui,

    /// Reply: `Devices`.
    ListDevices,
    /// Start `Event`s for `topic`. Reply: `Ok`. Send `ListDevices` after it for the current state.
    Subscribe(Topic),
    /// Reply: `Ok`.
    Unsubscribe(Topic),

    /// The layout of a device. `layout_id: None` is the layout in use; `Some(id)` is another
    /// layout of that device's provider (the layout check and the manual list draw those).
    /// Reply: `Layout`.
    GetLayout {
        device: DeviceId,
        layout_id: Option<String>,
    },
    /// Every key one color. Edits the draft (see above), applied live, not saved. Reply: `Ok`.
    SetStaticColor {
        device: DeviceId,
        color: Rgb,
    },
    /// Sparse paint: the listed keys change, the others keep their color. Keys the layout lacks are
    /// kept in the profile and ignored when rendering. Edits the draft. Reply: `Ok`.
    SetKeyColors {
        device: DeviceId,
        keys: BTreeMap<KeyId, Rgb>,
    },
    /// Full frame, one color per key of the device's layout (else `Error`). Edits the draft. Reply: `Ok`.
    SetFrame {
        device: DeviceId,
        frame: Frame,
    },
    /// The profile's current frame for the device's layout, uncorrected (see above). `Error` while it has none.
    /// Only for Lampkey's own window, as is `Topic::Preview`: anyone else gets `Error`. Reply: `Frame`.
    GetFrame {
        device: DeviceId,
    },

    /// The window shows the picture of `device`, or has become the active window while it does: its keys are asked
    /// for, and `Event::Labels` follows, until another device is named or the preview is unsubscribed. Only for
    /// Lampkey's own window, after `Subscribe(Topic::Preview)`, else `Error`. Reply: `Ok`.
    ShowLabels {
        device: DeviceId,
    },

    /// `Some(id)` makes the user's choice and remembers it in `devices.json`; `None` clears it
    /// and returns to the detected layout. Reply: `Ok`, `Applied` or `Error` as for `SetSwitch`; the new state arrives
    /// as `Event::DeviceChanged`.
    SetLayoutOverride {
        device: DeviceId,
        layout_id: Option<String>,
    },
    /// Light the first telltale key. Reply: `LayoutCheck`.
    StartLayoutCheck {
        device: DeviceId,
    },
    /// The user pressed `pressed` for the key shown by the last step; `None` skips that step.
    /// Reply: `LayoutCheck` (next step or result).
    LayoutCheckAnswer {
        device: DeviceId,
        pressed: Option<KeyId>,
    },
    /// Stop the check and restore the frame. Reply: `Ok`.
    CancelLayoutCheck {
        device: DeviceId,
    },

    /// Reply: `Profiles`.
    ListProfiles,
    /// The saved profile. Reply: `Profile`.
    GetProfile {
        id: ProfileId,
    },
    /// Reply: `Ok`. A draft of that profile keeps its edits and takes the new name.
    RenameProfile {
        id: ProfileId,
        name: String,
    },
    /// Deleting the active profile activates the first remaining one (list order); deleting the
    /// last profile is `Error`. Reply: `Ok`.
    DeleteProfile {
        id: ProfileId,
    },
    /// `DeleteProfile` for a profile nothing uses: `Error` when it is the active one, which the tray may have made it
    /// meanwhile. Reply: `Ok`.
    DeleteUnused {
        id: ProfileId,
    },
    /// Drops any draft. Reply: `Ok`; `ActiveProfile` follows.
    SetActiveProfile {
        id: ProfileId,
    },
    /// A profile file's JSON (`ProfileFile`, at most `PROFILE_JSON_LIMIT` bytes), saved as a new
    /// profile with a new id (a name clash gets a " 2" suffix). Reply: `Profile`, or `Error` with
    /// the reason (bad JSON, newer schema, failed validation). The file dialog is GUI-side.
    ImportProfile {
        json: String,
    },
    /// Writes the profile, which must already exist (`ImportProfile` makes new ones), after
    /// `Profile::validate`. Ends a draft of it. Reply: `Ok`; `ProfilesChanged` follows.
    SaveProfile(Profile),
    /// Renders the draft instead of the saved profile; nothing is written. `draft.id` must be the
    /// active profile (else `Error`). Reply: `Ok`, or `Error` with the validation failure.
    /// Sent on every edit: the daemon rebuilds the compositor, so a slider drag is a stream of these.
    PreviewProfile(Profile),
    /// Drops the draft and renders the saved active profile again. Reply: `Profile` (the saved
    /// one, for the GUI to reload its draft from).
    RevertProfile,

    /// Reply: `Settings`.
    GetSettings,
    /// Validates, applies and stores. Reply: `Ok`, or `Error` for an invalid value.
    SetSettings(Settings),

    /// Switches the light of every keyboard off or on, as the tray's "Light on" does. Nothing else brings it back but
    /// this and a new start of the daemon, which begins with the light on. Reply: `Ok`, or `Applied` when it holds
    /// but a keyboard did not get it; `Event::Light` follows a change.
    SetLight(bool),

    /// Vendor SDK install flow (protocol 4). Order of the GUI, which owns the download (the daemon code path never
    /// builds the HTTP client): `UnloadProvider` (when updating or removing a loaded SDK), install or delete the files with the
    /// `catalog` crate, then `ReloadProvider`. After a new version loads fine the GUI calls `Installs::commit`
    /// (deletes the old version), after a failed load `Installs::rollback` and `ReloadProvider` again.
    ///
    /// Loads (or loads again) the SDK of provider `id` from `installed.json` and re-lists its boards. The daemon
    /// checks the file's SHA-256 against the entry before it loads. Reply: `Ok` when the provider is loaded, or
    /// `Error` with the reason (not installed, hash mismatch, load failure). `Event::ProviderChanged` and
    /// `DeviceChanged` follow either way.
    ReloadProvider {
        id: String,
    },
    /// Restores the lighting of the boards of provider `id`, releases its SDK and unloads the library, so its
    /// files can be replaced or deleted. The boards stay listed as `SdkMissing`. Reply: `Ok`, also when it was
    /// not loaded; `Error` for an unknown provider id.
    UnloadProvider {
        id: String,
    },

    /// Switch colour correction (protocol 7, `docs/SWITCHES.md`). The daemon scales each channel of every frame it
    /// sends to the board by the gains; the preview and the profile stay as authored.
    ///
    /// `Some(setting)` sets the board's correction, `None` clears it. The daemon calls `SwitchSetting::validate`
    /// (gains finite, `0.25..=1.0`, largest 1.0, id and name formats, at most `MAX_OVERRIDE_KEYS` per-key entries)
    /// and answers `Error` for an invalid one. It is saved in `devices.json` and applies from the next frame, also
    /// while the board is unplugged (it applies on replug). Reply: `Ok`, `Applied` when it holds but was not saved or
    /// did not reach the board, or `Error` when it is refused and nothing changed; `Event::DeviceChanged` follows a
    /// change.
    SetSwitch {
        device: DeviceId,
        switch: Option<SwitchSetting>,
    },
    /// Shows `pattern` on the keyboard, on the blocks of `core::switches::cal_blocks`, and nothing else: the first
    /// call starts the calibration override, later calls cross-fade to the new pattern. Test whites ignore the
    /// brightness and the stored correction. `Error` when `CalibrationPattern::validate` fails, a layout check runs
    /// on the device, or a calibration of another connection does (there is no separate busy reply). The calibration
    /// ends with `EndCalibration` or when the connection that started it closes, the board is unplugged, or it
    /// has been idle for 10 minutes. Reply: `Ok`.
    ShowCalibration {
        device: DeviceId,
        pattern: CalibrationPattern,
        /// Keys that show the test white without a correction, to compare with; `Space` is the whole bar. Keys the
        /// layout lacks are ignored, more than [`crate::switches::MAX_OVERRIDE_KEYS`] are refused.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        plain: Vec<KeyId>,
    },
    /// Ends the calibration and restores the active profile with the stored correction. Reply: `Ok`, also when
    /// none runs.
    EndCalibration {
        device: DeviceId,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Response {
    Hello {
        protocol: u32,
        app_version: String,
    },
    Ok,
    Error(String),
    /// The change holds, but something after it failed: the words say what, as the end of "..., but {words}".
    Applied(String),
    Devices(Vec<DeviceEntry>),
    Layout(Layout),
    Frame(Frame),
    LayoutCheck(LayoutCheckState),
    Profiles(ProfileList),
    Profile(Profile),
    Settings(Settings),
    /// Daemon-initiated; not a reply to any request.
    Event(Event),
}

impl Response {
    /// True for daemon pushes. A client keeps these apart from the reply it waits for.
    pub fn is_event(&self) -> bool {
        matches!(self, Response::Event(_))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    #[error("pipe error: {0}")]
    Io(#[from] io::Error),
    #[error("bad message: {0}")]
    Json(#[from] serde_json::Error),
    #[error("frame of {0} bytes is over the {MAX_FRAME} byte limit")]
    FrameTooLarge(u32),
    #[error("unexpected reply: {0:?}")]
    Unexpected(Box<Response>),
}

pub fn write_frame<W: Write, T: Serialize>(w: &mut W, msg: &T) -> Result<(), IpcError> {
    let body = serde_json::to_vec(msg)?;
    let len = u32::try_from(body.len()).map_err(|_| IpcError::FrameTooLarge(u32::MAX))?;
    if len > MAX_FRAME {
        return Err(IpcError::FrameTooLarge(len));
    }
    // The pipe is byte mode, so a read may return half a frame (`read_exact` joins it). One write call still
    // sends the frame whole, so it never interleaves with another writer's bytes.
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(&body);
    w.write_all(&frame)?;
    w.flush()?;
    Ok(())
}

pub fn read_frame<R: Read, T: DeserializeOwned>(r: &mut R) -> Result<T, IpcError> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len);
    if len > MAX_FRAME {
        return Err(IpcError::FrameTooLarge(len));
    }
    let mut body = vec![0u8; len as usize];
    r.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body)?)
}

/// What the daemon said about itself in its `Hello` reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonInfo {
    pub protocol: u32,
    pub app_version: String,
}

impl DaemonInfo {
    /// Both sides come from one exe, so equal versions are expected.
    pub fn is_compatible(&self, app_version: &str) -> bool {
        self.protocol == PROTOCOL && self.app_version == app_version
    }
}

/// Client side of the first exchange: send `Hello`, read the daemon's `Hello`.
pub fn handshake<S: Read + Write>(
    stream: &mut S,
    app_version: &str,
) -> Result<DaemonInfo, IpcError> {
    write_frame(
        stream,
        &Request::Hello {
            protocol: PROTOCOL,
            app_version: app_version.to_owned(),
        },
    )?;
    match read_frame(stream)? {
        Response::Hello {
            protocol,
            app_version,
        } => Ok(DaemonInfo {
            protocol,
            app_version,
        }),
        other => Err(IpcError::Unexpected(Box::new(other))),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;
    use crate::{
        device::{DeviceLayout, DeviceStatus},
        layout::LayoutVariant,
        provider::{Capabilities, LayoutChoice, LayoutStatus, Lighting},
    };

    /// A stream that reads canned bytes and records what is written.
    struct Fake {
        input: Cursor<Vec<u8>>,
        output: Vec<u8>,
    }

    impl Read for Fake {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.input.read(buf)
        }
    }

    impl Write for Fake {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.output.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn frame_of(msg: &impl Serialize) -> Vec<u8> {
        let mut v = Vec::new();
        write_frame(&mut v, msg).unwrap();
        v
    }

    #[test]
    fn frame_roundtrip() {
        let req = Request::Hello {
            protocol: PROTOCOL,
            app_version: "1.2.3".into(),
        };
        let bytes = frame_of(&req);
        let len = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        assert_eq!(len, bytes.len() - 4);
        let back: Request = read_frame(&mut Cursor::new(bytes)).unwrap();
        assert_eq!(back, req);
    }

    #[test]
    fn two_frames_in_a_row() {
        let mut bytes = frame_of(&Request::OpenGui);
        bytes.extend(frame_of(&Request::OpenGui));
        let mut r = Cursor::new(bytes);
        assert_eq!(read_frame::<_, Request>(&mut r).unwrap(), Request::OpenGui);
        assert_eq!(read_frame::<_, Request>(&mut r).unwrap(), Request::OpenGui);
        assert!(matches!(
            read_frame::<_, Request>(&mut r),
            Err(IpcError::Io(_))
        ));
    }

    #[test]
    fn oversized_frame_is_rejected_without_reading_body() {
        let bytes = (MAX_FRAME + 1).to_le_bytes().to_vec();
        let err = read_frame::<_, Request>(&mut Cursor::new(bytes)).unwrap_err();
        assert!(matches!(err, IpcError::FrameTooLarge(n) if n == MAX_FRAME + 1));
    }

    #[test]
    fn truncated_body_is_an_io_error() {
        let mut bytes = frame_of(&Request::OpenGui);
        bytes.pop();
        let err = read_frame::<_, Request>(&mut Cursor::new(bytes)).unwrap_err();
        assert!(matches!(err, IpcError::Io(_)));
    }

    #[test]
    fn garbage_body_is_a_json_error() {
        let mut bytes = 3u32.to_le_bytes().to_vec();
        bytes.extend_from_slice(b"{x}");
        let err = read_frame::<_, Request>(&mut Cursor::new(bytes)).unwrap_err();
        assert!(matches!(err, IpcError::Json(_)));
    }

    #[test]
    fn handshake_sends_hello_and_reads_reply() {
        let reply = Response::Hello {
            protocol: PROTOCOL,
            app_version: "0.1.0".into(),
        };
        let mut s = Fake {
            input: Cursor::new(frame_of(&reply)),
            output: Vec::new(),
        };
        let info = handshake(&mut s, "0.1.0").unwrap();
        assert!(info.is_compatible("0.1.0"));
        assert!(!info.is_compatible("0.2.0"));
        let sent: Request = read_frame(&mut Cursor::new(s.output)).unwrap();
        assert_eq!(
            sent,
            Request::Hello {
                protocol: PROTOCOL,
                app_version: "0.1.0".into()
            }
        );
    }

    #[test]
    fn handshake_flags_protocol_mismatch() {
        let reply = Response::Hello {
            protocol: PROTOCOL + 1,
            app_version: "0.1.0".into(),
        };
        let mut s = Fake {
            input: Cursor::new(frame_of(&reply)),
            output: Vec::new(),
        };
        assert!(!handshake(&mut s, "0.1.0").unwrap().is_compatible("0.1.0"));
    }

    fn roundtrip<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(msg: T) {
        let back: T = read_frame(&mut Cursor::new(frame_of(&msg))).unwrap();
        assert_eq!(back, msg);
    }

    fn dev() -> DeviceId {
        DeviceId("wooting:31e3:1400:0".into())
    }

    fn entry(status: DeviceStatus) -> DeviceEntry {
        DeviceEntry {
            id: dev(),
            provider: "wooting-rgb".into(),
            name: "Wooting 80HE".into(),
            usb: (0x31E3, 0x1400),
            status,
            layout: Some(DeviceLayout {
                id: "generic-6x21".into(),
                status: LayoutStatus::Unknown,
                verified: true,
                choices: vec![LayoutChoice {
                    id: "wooting-80he-iso".into(),
                    name: "Wooting 80HE ISO".into(),
                    variant: LayoutVariant::Iso,
                    verified: false,
                }],
            }),
            caps: Some(Capabilities {
                lighting: Lighting::PerKey,
                max_fps: 60,
            }),
            sdk_offer: None,
            switch: None,
        }
    }

    #[test]
    fn every_new_request_roundtrips() {
        let keys = BTreeMap::from([
            (KeyId::KeyW, Rgb::new(0, 255, 0)),
            (KeyId::Grid(4), Rgb::WHITE),
        ]);
        let requests = [
            Request::ListDevices,
            Request::Subscribe(Topic::Devices),
            Request::Unsubscribe(Topic::Devices),
            Request::GetLayout {
                device: dev(),
                layout_id: None,
            },
            Request::GetLayout {
                device: dev(),
                layout_id: Some("wooting-80he-iso".into()),
            },
            Request::SetStaticColor {
                device: dev(),
                color: Rgb::new(9, 8, 7),
            },
            Request::SetKeyColors {
                device: dev(),
                keys,
            },
            Request::SetFrame {
                device: dev(),
                frame: Frame::filled(126, Rgb::WHITE),
            },
            Request::GetFrame { device: dev() },
            Request::SetLayoutOverride {
                device: dev(),
                layout_id: Some("x".into()),
            },
            Request::SetLayoutOverride {
                device: dev(),
                layout_id: None,
            },
            Request::StartLayoutCheck { device: dev() },
            Request::LayoutCheckAnswer {
                device: dev(),
                pressed: Some(KeyId::IntlBackslash),
            },
            Request::LayoutCheckAnswer {
                device: dev(),
                pressed: None,
            },
            Request::CancelLayoutCheck { device: dev() },
        ];
        for r in requests {
            roundtrip(r);
        }
    }

    #[test]
    fn every_new_response_roundtrips() {
        let responses = [
            Response::Devices(vec![
                entry(DeviceStatus::Ready),
                entry(DeviceStatus::SdkMissing),
                entry(DeviceStatus::LayoutGuessed),
                entry(DeviceStatus::UnknownModel),
                entry(DeviceStatus::Disconnected),
                entry(DeviceStatus::Error("hid read failed".into())),
            ]),
            Response::Devices(vec![]),
            Response::Layout(Layout::generic_grid(6, 21)),
            Response::Frame(Frame::filled(126, Rgb::BLACK)),
            Response::LayoutCheck(LayoutCheckState::Step {
                step: 1,
                of: 3,
                key: KeyId::IntlBackslash,
                layout_id: "wooting-80he-iso".into(),
            }),
            Response::LayoutCheck(LayoutCheckState::Done {
                layout_id: "wooting-80he-iso".into(),
                name: "Wooting 80HE ISO".into(),
                variant: LayoutVariant::Iso,
            }),
            Response::LayoutCheck(LayoutCheckState::Inconclusive),
            Response::Event(Event::DeviceChanged(entry(DeviceStatus::Ready))),
            Response::Event(Event::DeviceRemoved(dev())),
        ];
        for r in responses {
            roundtrip(r);
        }
    }

    fn pid(s: &str) -> ProfileId {
        ProfileId::new(s).unwrap()
    }

    fn sample_profile() -> Profile {
        use crate::effect::{EffectKind, EffectSpec, Layer};
        let mut p = Profile::new(pid("p1"), "Gaming");
        p.fps = Some(60);
        p.brightness = 0.75;
        p.layers.push(Layer {
            mask: Some([KeyId::KeyW].into()),
            ..Layer::new(EffectSpec::default_for(EffectKind::Wave))
        });
        p
    }

    #[test]
    fn every_profile_and_settings_request_roundtrips() {
        let p = sample_profile();
        let requests = [
            Request::Subscribe(Topic::Preview),
            Request::Unsubscribe(Topic::Preview),
            Request::Subscribe(Topic::Profiles),
            Request::Unsubscribe(Topic::Profiles),
            Request::ListProfiles,
            Request::GetProfile { id: pid("p1") },
            Request::RenameProfile {
                id: pid("p1"),
                name: "Work".into(),
            },
            Request::DeleteProfile { id: pid("p1") },
            Request::SetActiveProfile { id: pid("p1") },
            Request::ImportProfile {
                json: r#"{"schema":1}"#.into(),
            },
            Request::DeleteUnused { id: pid("p1") },
            Request::SaveProfile(p.clone()),
            Request::PreviewProfile(p),
            Request::RevertProfile,
            Request::GetSettings,
            Request::SetSettings(Settings::default()),
            Request::SetLight(false),
        ];
        for r in requests {
            roundtrip(r);
        }
    }

    #[test]
    fn every_profile_and_settings_response_roundtrips() {
        use crate::profile::ActiveProfile;
        let p = sample_profile();
        let responses = [
            Response::Profiles(ProfileList {
                skipped: vec![pid("p3")],
                unread: true,
                profiles: vec![p.summary()],
                active: ActiveProfile {
                    id: pid("p1"),
                    unsaved: true,
                },
            }),
            Response::Profile(p),
            Response::Settings(Settings::default()),
            Response::Event(Event::Preview {
                device: dev(),
                frame: Frame::filled(3, Rgb::WHITE),
                keys_down: vec![KeyId::KeyW, KeyId::Grid(3)],
            }),
            Response::Event(Event::Preview {
                device: dev(),
                frame: Frame::default(),
                keys_down: vec![],
            }),
            Response::Event(Event::ProfilesChanged),
            Response::Event(Event::Light(false)),
            Response::Event(Event::ActiveProfile(ActiveProfile {
                id: pid("p2"),
                unsaved: false,
            })),
        ];
        for r in responses {
            assert_eq!(r.is_event(), matches!(r, Response::Event(_)));
            roundtrip(r);
        }
    }

    #[test]
    fn profile_wire_shape_is_stable() {
        assert_eq!(
            serde_json::to_string(&Request::RevertProfile).unwrap(),
            "\"RevertProfile\""
        );
        assert_eq!(
            serde_json::to_string(&Request::SetActiveProfile { id: pid("p1") }).unwrap(),
            r#"{"SetActiveProfile":{"id":"p1"}}"#
        );
        assert_eq!(
            serde_json::to_string(&Request::Subscribe(Topic::Preview)).unwrap(),
            r#"{"Subscribe":"Preview"}"#
        );
        assert_eq!(
            serde_json::to_string(&Response::Event(Event::ProfilesChanged)).unwrap(),
            r#"{"Event":"ProfilesChanged"}"#
        );
    }

    #[test]
    fn protocol_is_21() {
        // A GUI built for protocol 3, or 7 (before the space bar slots), must be told to restart.
        assert_eq!(PROTOCOL, 21);
        let seven = DaemonInfo {
            protocol: 7,
            app_version: "0.1.0".into(),
        };
        assert!(!seven.is_compatible("0.1.0"));
        let old = DaemonInfo {
            protocol: 3,
            app_version: "0.1.0".into(),
        };
        assert!(!old.is_compatible("0.1.0"));
    }

    #[test]
    fn the_sdk_install_messages_roundtrip() {
        use crate::device::SdkOffer;
        for r in [
            Request::ReloadProvider {
                id: "wooting-rgb".into(),
            },
            Request::UnloadProvider {
                id: "wooting-rgb".into(),
            },
        ] {
            roundtrip(r);
        }
        roundtrip(Response::Event(Event::ProviderChanged {
            provider: "wooting-rgb".into(),
        }));
        roundtrip(Response::Event(Event::OpenInstall {
            provider: "wooting-rgb".into(),
        }));
        let mut e = entry(DeviceStatus::SdkMissing);
        e.sdk_offer = Some(Box::new(SdkOffer {
            provider: "wooting-rgb".into(),
            name: "Wooting RGB SDK".into(),
            vendor: "Wooting".into(),
            version: "1.8.0".into(),
            license: "MPL-2.0".into(),
            license_url: "https://example.com/LICENSE".into(),
            download_host: "github.com".into(),
            size: 179_800,
            sha256: "0".repeat(64),
            requires: None,
        }));
        roundtrip(Response::Devices(vec![e]));
        // A reply from an older daemon has no offer: the field defaults.
        let old = r#"{"id":"a","provider":"p","name":"n","usb":[1,2],"status":"Ready","layout":null,"caps":null}"#;
        assert_eq!(
            serde_json::from_str::<DeviceEntry>(old).unwrap().sdk_offer,
            None
        );
    }

    #[test]
    fn the_switch_messages_roundtrip() {
        let mut setting =
            SwitchSetting::new("gateron/magnetic-jade", "Magnetic Jade", [1.0, 0.78, 0.76]);
        setting.keys.insert(
            KeyId::KeyW,
            crate::switches::KeySwitch::new("tikken/other", "Other", [0.5, 1.0, 1.0]),
        );
        for r in [
            Request::SetSwitch {
                device: dev(),
                switch: Some(setting.clone()),
            },
            Request::SetSwitch {
                device: dev(),
                switch: None,
            },
            Request::ShowCalibration {
                device: dev(),
                pattern: CalibrationPattern::Grid {
                    center: [0.25, -0.5],
                    step: 0.4,
                },
                plain: vec![],
            },
            Request::ShowCalibration {
                device: dev(),
                pattern: CalibrationPattern::Uniform { uv: [0.3, 0.3] },
                plain: vec![KeyId::Space, KeyId::SpaceLed(2)],
            },
            Request::EndCalibration { device: dev() },
        ] {
            roundtrip(r);
        }
        roundtrip(Response::Applied("it was not saved: disk full".into()));
        let mut e = entry(DeviceStatus::Ready);
        let shared = std::sync::Arc::new(setting.clone());
        e.switch = Some(shared);
        roundtrip(Response::Devices(vec![e.clone()]));
        roundtrip(Response::Event(Event::DeviceChanged(e.clone())));
        // The shared value is written and read as a plain setting: the wire did not change with the type.
        let json = serde_json::to_value(&e).unwrap();
        assert_eq!(json["switch"], serde_json::to_value(&setting).unwrap());
        assert_eq!(serde_json::from_value::<DeviceEntry>(json).unwrap(), e);
        // A reply from an older daemon has no switch: the field defaults.
        let old = r#"{"id":"a","provider":"p","name":"n","usb":[1,2],"status":"Ready","layout":null,"caps":null}"#;
        assert_eq!(
            serde_json::from_str::<DeviceEntry>(old).unwrap().switch,
            None
        );
        // Wire shape the GUI and daemon sessions rely on.
        assert_eq!(
            serde_json::to_string(&Request::EndCalibration { device: dev() }).unwrap(),
            r#"{"EndCalibration":{"device":"wooting:31e3:1400:0"}}"#
        );
        assert_eq!(
            serde_json::to_string(&Request::ShowCalibration {
                device: dev(),
                pattern: CalibrationPattern::Uniform { uv: [0.5, -0.5] },
                plain: vec![],
            })
            .unwrap(),
            r#"{"ShowCalibration":{"device":"wooting:31e3:1400:0","pattern":{"Uniform":{"uv":[0.5,-0.5]}}}}"#
        );
        assert_eq!(
            serde_json::to_string(&Request::ShowCalibration {
                device: dev(),
                pattern: CalibrationPattern::Uniform { uv: [0.5, -0.5] },
                plain: vec![KeyId::Space],
            })
            .unwrap(),
            r#"{"ShowCalibration":{"device":"wooting:31e3:1400:0","pattern":{"Uniform":{"uv":[0.5,-0.5]}},"plain":["Space"]}}"#
        );
    }

    #[test]
    fn wire_shape_is_stable() {
        let json = serde_json::to_string(&Request::SetStaticColor {
            device: dev(),
            color: Rgb::new(255, 0, 16),
        })
        .unwrap();
        assert_eq!(
            json,
            r##"{"SetStaticColor":{"device":"wooting:31e3:1400:0","color":"#ff0010"}}"##
        );
        let json = serde_json::to_string(&Request::ListDevices).unwrap();
        assert_eq!(json, "\"ListDevices\"");
    }

    #[test]
    fn only_events_are_events() {
        assert!(Response::Event(Event::DeviceRemoved(dev())).is_event());
        assert!(!Response::Ok.is_event());
        assert!(!Response::Devices(vec![]).is_event());
    }

    #[test]
    fn a_full_board_frame_and_layout_fit_the_size_limit() {
        // Largest real matrix: 6 x 21.
        let layout = Layout::generic_grid(6, 21);
        assert!(frame_of(&Response::Layout(layout)).len() < MAX_FRAME as usize);
        assert!(
            frame_of(&Request::SetFrame {
                device: dev(),
                frame: Frame::filled(126, Rgb::WHITE)
            })
            .len()
                < MAX_FRAME as usize
        );
    }

    #[test]
    fn an_oversized_frame_is_refused_on_write_and_read() {
        // 10 bytes per color: 110_000 colors is over 1 MiB.
        let big = Request::SetFrame {
            device: dev(),
            frame: Frame::filled(110_000, Rgb::WHITE),
        };
        let mut out = Vec::new();
        assert!(matches!(
            write_frame(&mut out, &big),
            Err(IpcError::FrameTooLarge(_))
        ));
        assert!(out.is_empty(), "nothing is written for a refused frame");

        let bytes = (MAX_FRAME + 1).to_le_bytes().to_vec();
        assert!(matches!(
            read_frame::<_, Request>(&mut Cursor::new(bytes)),
            Err(IpcError::FrameTooLarge(_))
        ));
    }

    #[test]
    fn bad_new_message_bodies_are_json_errors() {
        for body in [
            r##"{"SetStaticColor":{"device":"d","color":"red"}}"##,
            r##"{"SetKeyColors":{"device":"d","keys":{"NoSuchKey":"#000000"}}}"##,
            r#"{"Subscribe":"Keys"}"#,
            r#"{"LayoutCheckAnswer":{"device":"d","pressed":"KeyAA"}}"#,
            r#"{"GetProfile":{"id":"../etc"}}"#,
            r#"{"SetSettings":{"theme":"neon"}}"#,
            r#"{"PreviewProfile":{"id":"p","name":"x","layers":[{"effect":{"type":"laser"}}],"fps":null,"brightness":1.0}}"#,
        ] {
            let mut bytes = (body.len() as u32).to_le_bytes().to_vec();
            bytes.extend_from_slice(body.as_bytes());
            let err = read_frame::<_, Request>(&mut Cursor::new(bytes)).unwrap_err();
            assert!(matches!(err, IpcError::Json(_)), "{body}");
        }
    }

    #[test]
    fn handshake_rejects_other_reply() {
        let mut s = Fake {
            input: Cursor::new(frame_of(&Response::Ok)),
            output: Vec::new(),
        };
        assert!(matches!(
            handshake(&mut s, "0.1.0"),
            Err(IpcError::Unexpected(r)) if *r == Response::Ok
        ));
    }
}
