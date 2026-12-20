//! GUI <-> daemon messages and framing: `u32` LE length, then a JSON body.

use std::io::{self, Read, Write};

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    color::{Frame, Rgb},
    device::{DeviceEntry, Event, LayoutCheckState, Topic},
    key::KeyId,
    layout::Layout,
    provider::DeviceId,
};

/// Bump when a message changes shape. A mismatch makes the GUI ask for a restart.
pub const PROTOCOL: u32 = 2;
/// Frames above this size are rejected before any allocation.
pub const MAX_FRAME: u32 = 1024 * 1024;

/// One connection per GUI. The first request must be `Hello`; the daemon refuses anything else
/// with `Response::Error` until then. Each request gets one reply, except `Hello` (a `Hello` reply)
/// and that `Event`s may arrive at any time after `Subscribe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Every key one color. Applied live, not saved. Reply: `Ok`.
    SetStaticColor {
        device: DeviceId,
        color: Rgb,
    },
    /// Sparse paint: the listed keys change, the others keep their color. Keys the layout lacks are
    /// ignored. Reply: `Ok`.
    SetKeyColors {
        device: DeviceId,
        keys: BTreeMap<KeyId, Rgb>,
    },
    /// Full frame, one color per key of the device's layout (else `Error`). Reply: `Ok`.
    SetFrame {
        device: DeviceId,
        frame: Frame,
    },
    /// The frame last sent to the device. Reply: `Frame`.
    GetFrame {
        device: DeviceId,
    },

    /// `Some(id)` makes the user's choice and remembers it in `devices.json`; `None` clears it
    /// and returns to the detected layout. Reply: `Ok`; the new state arrives as `Event::DeviceChanged`.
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Response {
    Hello {
        protocol: u32,
        app_version: String,
    },
    Ok,
    Error(String),
    Devices(Vec<DeviceEntry>),
    Layout(Layout),
    Frame(Frame),
    LayoutCheck(LayoutCheckState),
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
            r#"{"Subscribe":"Preview"}"#,
            r#"{"LayoutCheckAnswer":{"device":"d","pressed":"KeyAA"}}"#,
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
