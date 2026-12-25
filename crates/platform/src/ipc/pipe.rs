//! Windows named pipe: owner-only DACL on the server, and a client that checks who owns the server.

use std::{
    io,
    os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle},
    ptr,
    sync::Arc,
};

use interprocess::{
    local_socket::{GenericNamespaced, ListenerOptions, ToNsName, prelude::*},
    os::windows::{
        local_socket::ListenerOptionsExt, named_pipe::local_socket::Stream as PipeStream,
        security_descriptor::SecurityDescriptor,
    },
};
use widestring::U16CString;
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    },
    System::{
        Pipes::{GetNamedPipeServerProcessId, WaitNamedPipeW},
        RemoteDesktop::ProcessIdToSessionId,
        Threading::GetCurrentProcessId,
    },
};

use crate::user_sid;

pub type IpcStream = interprocess::local_socket::Stream;

pub struct IpcListener(interprocess::local_socket::Listener);

impl IpcListener {
    pub fn accept(&self) -> io::Result<IpcStream> {
        self.0.accept()
    }
}

/// One end of a stream shared by two threads: the pipe is overlapped, so a read in one thread does not block a
/// write in the other. Use one half to read and the other to write.
pub struct IpcHalf(Arc<IpcStream>);

pub fn split(stream: IpcStream) -> (IpcHalf, IpcHalf) {
    let shared = Arc::new(stream);
    (IpcHalf(Arc::clone(&shared)), IpcHalf(shared))
}

impl io::Read for IpcHalf {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buf)
    }
}

impl io::Write for IpcHalf {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&*self.0).write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        (&*self.0).flush()
    }
}

/// How often a busy pipe (every instance in use) is waited for before giving up.
const BUSY_TRIES: u32 = 5;
const BUSY_WAIT_MS: u32 = 1000;

/// Pipe names are machine-wide, but the instance mutex is per session, so the name carries the user SID and
/// the session id: one daemon per user and session, and no clash between two logged-in users. A `label` (debug
/// aid, see `instance`) adds a suffix so a second daemon can run beside the first.
/// The old name on purpose: an old and a new version must never drive the keyboard together.
pub fn pipe_name(sid: &str, label: Option<&str>) -> io::Result<String> {
    let mut session = 0u32;
    // SAFETY: `session` is a valid out pointer.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(match label {
        Some(label) => format!("led-setter-{sid}-{session}-{label}"),
        None => format!("led-setter-{sid}-{session}"),
    })
}

/// `sid` is the user the pipe is open to.
pub fn bind_at(name: &str, sid: &str) -> io::Result<IpcListener> {
    // Protected DACL: full access for the current user only.
    let sddl = U16CString::from_str(format!("D:P(A;;GA;;;{sid})"))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let listener = ListenerOptions::new()
        .name(name.to_ns_name::<GenericNamespaced>()?)
        .security_descriptor(SecurityDescriptor::deserialize(&sddl)?)
        .create_sync()
        .map_err(|e| {
            // The first instance is created with FILE_FLAG_FIRST_PIPE_INSTANCE: a name that exists is refused.
            if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32) {
                log::error!("pipe name {name} is held by another process: {e}");
                io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "the pipe name is held by another process",
                )
            } else {
                e
            }
        })?;
    Ok(IpcListener(listener))
}

/// Opens the pipe, then refuses to talk unless its server runs as `expected_sid`. The pipe is opened at the
/// identification impersonation level, so a server that squats the name can not act as the caller.
pub fn connect_at(name: &str, expected_sid: &str) -> io::Result<IpcStream> {
    let handle = open_client(&pipe_path(name)?)?;
    check_server_owner(handle.as_handle(), expected_sid)?;
    // Pipe flags are read back from the handle; the client opened it byte mode, like the server.
    let stream = PipeStream::try_from(handle)?;
    Ok(stream.into())
}

fn pipe_path(name: &str) -> io::Result<U16CString> {
    U16CString::from_str(format!(r"\\.\pipe\{name}"))
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
}

fn open_client(path: &U16CString) -> io::Result<OwnedHandle> {
    let mut busy = 0;
    loop {
        // SAFETY: `path` is NUL-terminated; null security attributes and template are allowed.
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                // Overlapped, because interprocess' synchronous stream drives its pipe that way.
                FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                ptr::null_mut(),
            )
        };
        if handle != INVALID_HANDLE_VALUE {
            // SAFETY: just created, owned by nobody else.
            return Ok(unsafe { OwnedHandle::from_raw_handle(handle) });
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && busy < BUSY_TRIES {
            busy += 1;
            // SAFETY: `path` is NUL-terminated.
            unsafe { WaitNamedPipeW(path.as_ptr(), BUSY_WAIT_MS) };
            continue;
        }
        return Err(error);
    }
}

/// `PermissionDenied` unless the process serving `pipe` runs as `expected_sid`.
fn check_server_owner(pipe: BorrowedHandle<'_>, expected_sid: &str) -> io::Result<()> {
    let mut pid = 0u32;
    // SAFETY: `pipe` is a live client pipe handle; `pid` is a valid out pointer.
    if unsafe { GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let owner = user_sid::of_process(pid).map_err(|e| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("cannot tell who runs the pipe server (pid {pid}): {e}"),
        )
    })?;
    if owner != expected_sid {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("the pipe server (pid {pid}) runs as {owner}, not as the current user"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::c_void,
        io::{Read, Write},
        mem, thread,
    };

    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            ACCESS_ALLOWED_ACE, ACL, ACL_SIZE_INFORMATION, AclSizeInformation,
            Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT},
            DACL_SECURITY_INFORMATION, GetAce, GetAclInformation, PSID,
        },
    };

    use super::*;

    fn test_name(what: &str) -> String {
        format!("led-setter-test-{what}-{}", std::process::id())
    }

    fn me() -> String {
        user_sid::current().unwrap()
    }

    #[test]
    fn name_has_user_and_session() {
        let name = pipe_name("S-1-5-21-1", None).unwrap();
        assert!(name.starts_with("led-setter-S-1-5-21-1-"), "{name}");
        assert!(name.rsplit('-').next().unwrap().parse::<u32>().is_ok());
        let labeled = pipe_name("S-1-5-21-1", Some("dev")).unwrap();
        assert_eq!(labeled, format!("{name}-dev"));
    }

    #[test]
    fn user_only_pipe_carries_bytes_both_ways() {
        let (name, sid) = (test_name("bytes"), me());
        let listener = bind_at(&name, &sid).unwrap();
        let server = thread::spawn(move || {
            let mut s = listener.accept().unwrap();
            let mut buf = [0u8; 4];
            s.read_exact(&mut buf).unwrap();
            s.write_all(&buf.map(|b| b + 1)).unwrap();
        });
        let mut c = connect_at(&name, &sid).unwrap();
        c.write_all(&[1, 2, 3, 4]).unwrap();
        let mut got = [0u8; 4];
        c.read_exact(&mut got).unwrap();
        assert_eq!(got, [2, 3, 4, 5]);
        server.join().unwrap();
    }

    #[test]
    fn connect_without_daemon_is_not_found() {
        let err = connect_at(&test_name("nobody"), &me()).err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn server_owned_by_another_sid_is_refused() {
        let (name, sid) = (test_name("squat"), me());
        let _listener = bind_at(&name, &sid).unwrap();
        // The local system account stands in for "someone else": the real server runs as the current user.
        let err = connect_at(&name, "S-1-5-18").err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{err}");
        assert!(err.to_string().contains("not as the current user"), "{err}");
    }

    #[test]
    fn second_bind_of_a_held_name_is_permission_denied() {
        let (name, sid) = (test_name("held"), me());
        let _first = bind_at(&name, &sid).unwrap();
        let err = bind_at(&name, &sid).err().unwrap();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{err}");
    }

    #[test]
    fn pipe_dacl_is_one_ace_for_the_current_user() {
        let (name, sid) = (test_name("dacl"), me());
        let _listener = bind_at(&name, &sid).unwrap();
        let client = open_client(&pipe_path(&name).unwrap()).unwrap();

        // SAFETY: the handle is a live pipe; the out pointers are valid; the ACL belongs to `descriptor`,
        // which is freed only after the last read.
        unsafe {
            let mut dacl: *mut ACL = ptr::null_mut();
            let mut descriptor = ptr::null_mut();
            let status = GetSecurityInfo(
                client.as_raw_handle(),
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut dacl,
                ptr::null_mut(),
                &mut descriptor,
            );
            assert_eq!(status, 0, "GetSecurityInfo failed");

            let mut info: ACL_SIZE_INFORMATION = mem::zeroed();
            let ok = GetAclInformation(
                dacl,
                (&mut info as *mut ACL_SIZE_INFORMATION).cast::<c_void>(),
                mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
                AclSizeInformation,
            );
            assert_ne!(ok, 0);
            assert_eq!(info.AceCount, 1, "exactly one ACE");

            let mut ace: *mut c_void = ptr::null_mut();
            assert_ne!(GetAce(dacl, 0, &mut ace), 0);
            let ace = &*ace.cast::<ACCESS_ALLOWED_ACE>();
            let ace_sid = user_sid::sid_to_string(ptr::addr_of!(ace.SidStart) as PSID).unwrap();
            LocalFree(descriptor);
            assert_eq!(ace_sid, sid);
        }
    }
}
