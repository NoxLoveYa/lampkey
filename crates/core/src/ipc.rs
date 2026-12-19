//! GUI <-> daemon messages and framing: `u32` LE length, then a JSON body.

use std::io::{self, Read, Write};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// Bump when a message changes shape. A mismatch makes the GUI ask for a restart.
pub const PROTOCOL: u32 = 1;
/// Frames above this size are rejected before any allocation.
pub const MAX_FRAME: u32 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    Hello {
        protocol: u32,
        app_version: String,
    },
    /// Open the GUI, or bring it forward when it already runs.
    OpenGui,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Response {
    Hello { protocol: u32, app_version: String },
    Ok,
    Error(String),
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
    Unexpected(Response),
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
        other => Err(IpcError::Unexpected(other)),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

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

    #[test]
    fn handshake_rejects_other_reply() {
        let mut s = Fake {
            input: Cursor::new(frame_of(&Response::Ok)),
            output: Vec::new(),
        };
        assert!(matches!(
            handshake(&mut s, "0.1.0"),
            Err(IpcError::Unexpected(Response::Ok))
        ));
    }
}
