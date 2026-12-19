//! Byte stream between daemon and GUI: a per-user named pipe on Windows whose DACL admits only the current user
//! (the default pipe DACL lets Everyone read).

use std::io;

#[cfg(windows)]
pub use imp::{IpcListener, IpcStream};

/// Daemon side: bind once, then accept clients.
#[cfg(windows)]
pub fn bind() -> io::Result<IpcListener> {
    imp::bind_at(&imp::pipe_name()?)
}

/// GUI or second-launch side. `NotFound` means no daemon is listening.
#[cfg(windows)]
pub fn connect() -> io::Result<IpcStream> {
    imp::connect_at(&imp::pipe_name()?)
}

#[cfg(not(windows))]
pub use unsupported::{IpcListener, IpcStream};

#[cfg(not(windows))]
pub fn bind() -> io::Result<IpcListener> {
    crate::unsupported()
}

#[cfg(not(windows))]
pub fn connect() -> io::Result<IpcStream> {
    crate::unsupported()
}

#[cfg(not(windows))]
mod unsupported {
    use std::io::{self, Read, Write};

    pub struct IpcStream;
    pub struct IpcListener;

    impl IpcListener {
        pub fn accept(&self) -> io::Result<IpcStream> {
            crate::unsupported()
        }
    }

    impl Read for IpcStream {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            crate::unsupported()
        }
    }

    impl Write for IpcStream {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            crate::unsupported()
        }
        fn flush(&mut self) -> io::Result<()> {
            crate::unsupported()
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::{io, ptr};

    use interprocess::{
        local_socket::{GenericNamespaced, ListenerOptions, ToNsName, prelude::*},
        os::windows::{local_socket::ListenerOptionsExt, security_descriptor::SecurityDescriptor},
    };
    use widestring::{U16CStr, U16CString};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE, LocalFree},
        Security::{
            Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER,
            TokenUser,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };

    pub type IpcStream = interprocess::local_socket::Stream;

    pub struct IpcListener(interprocess::local_socket::Listener);

    impl IpcListener {
        pub fn accept(&self) -> io::Result<IpcStream> {
            self.0.accept()
        }
    }

    /// The SID is in the name because pipe names are machine-wide, not per session.
    pub fn pipe_name() -> io::Result<String> {
        Ok(format!("led-setter-{}", current_user_sid()?))
    }

    pub fn bind_at(name: &str) -> io::Result<IpcListener> {
        // Protected DACL: full access for the current user only.
        let sddl = U16CString::from_str(format!("D:P(A;;GA;;;{})", current_user_sid()?))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let listener = ListenerOptions::new()
            .name(name.to_ns_name::<GenericNamespaced>()?)
            .security_descriptor(SecurityDescriptor::deserialize(&sddl)?)
            .create_sync()?;
        Ok(IpcListener(listener))
    }

    pub fn connect_at(name: &str) -> io::Result<IpcStream> {
        IpcStream::connect(name.to_ns_name::<GenericNamespaced>()?)
    }

    struct OwnedHandle(HANDLE);

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            // SAFETY: the handle came from OpenProcessToken and is closed once.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn current_user_sid() -> io::Result<String> {
        // SAFETY: plain Win32 calls; every pointer passed is valid for the call, and the buffer is 8-byte aligned
        // as TOKEN_USER requires. The string from ConvertSidToStringSidW is copied, then freed with LocalFree.
        unsafe {
            let mut token: HANDLE = ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
            let token = OwnedHandle(token);

            let mut len = 0u32;
            GetTokenInformation(token.0, TokenUser, ptr::null_mut(), 0, &mut len); // fails and reports the size
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            if GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr().cast(), len, &mut len) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let user = &*buf.as_ptr().cast::<TOKEN_USER>();

            let mut text: *mut u16 = ptr::null_mut();
            if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
                return Err(io::Error::last_os_error());
            }
            let sid = U16CStr::from_ptr_str(text).to_string_lossy();
            LocalFree(text.cast());
            Ok(sid)
        }
    }

    #[cfg(test)]
    mod tests {
        use std::{
            io::{Read, Write},
            thread,
        };

        use super::*;

        #[test]
        fn sid_looks_like_a_sid() {
            let sid = current_user_sid().unwrap();
            assert!(sid.starts_with("S-1-"), "{sid}");
        }

        #[test]
        fn user_only_pipe_carries_bytes_both_ways() {
            let name = format!("led-setter-test-{}", std::process::id());
            let listener = bind_at(&name).unwrap();
            let server = thread::spawn(move || {
                let mut s = listener.accept().unwrap();
                let mut buf = [0u8; 4];
                s.read_exact(&mut buf).unwrap();
                s.write_all(&buf.map(|b| b + 1)).unwrap();
            });
            let mut c = connect_at(&name).unwrap();
            c.write_all(&[1, 2, 3, 4]).unwrap();
            let mut got = [0u8; 4];
            c.read_exact(&mut got).unwrap();
            assert_eq!(got, [2, 3, 4, 5]);
            server.join().unwrap();
        }

        #[test]
        fn connect_without_daemon_is_not_found() {
            let err = connect_at("led-setter-test-nobody-home").err().unwrap();
            assert_eq!(err.kind(), io::ErrorKind::NotFound);
        }
    }
}
