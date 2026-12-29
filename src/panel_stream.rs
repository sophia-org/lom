//! Only the disposable entry's two receive queues. The launch relay
//! and ordinary shell negotiation keep their original descriptor rules.
use std::{io, os::unix::net::UnixStream, path::Path};

#[cfg(not(target_os = "linux"))]
pub(crate) fn connect(_: &Path) -> io::Result<UnixStream> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(target_os = "linux", feature = "experimental-panel-transfer"))]
pub(crate) fn connect(path: &Path) -> io::Result<UnixStream> {
    open(path, rustix::net::SocketFlags::empty())
}

/// Open a nonblocking metadata-only role stream.
#[cfg(all(target_os = "linux", feature = "experimental-panel-sheet"))]
pub fn sheet_stream(path: &Path) -> io::Result<UnixStream> {
    open(path, rustix::net::SocketFlags::NONBLOCK)
}

#[cfg(target_os = "linux")]
fn open(path: &Path, extra: rustix::net::SocketFlags) -> io::Result<UnixStream> {
    use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
    use std::os::fd::AsRawFd;
    const RIGHTS: libc::c_int = linux_raw_sys::net::SO_PASSRIGHTS as libc::c_int;
    const SIZE: libc::socklen_t = size_of::<libc::c_int>() as libc::socklen_t;
    let socket = net::socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC | extra,
        None,
    )?;
    let fd = socket.as_raw_fd();
    let off: libc::c_int = 0;
    // SAFETY: socket and the SIZE bytes at off outlive setsockopt.
    if unsafe { libc::setsockopt(fd, libc::SOL_SOCKET, RIGHTS, (&raw const off).cast(), SIZE) }
        == -1
    {
        return Err(io::Error::last_os_error());
    }
    let verify = || -> io::Result<()> {
        let mut value: libc::c_int = -1;
        let mut len = SIZE;
        // SAFETY: socket is live and both buffers are writable for the full lengths.
        if unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                RIGHTS,
                (&raw mut value).cast(),
                &mut len,
            )
        } == -1
        {
            return Err(io::Error::last_os_error());
        }
        if len != SIZE || value != 0 {
            return Err(io::Error::other("incoming descriptors not disabled"));
        }
        Ok(())
    };
    verify()?;
    net::connect(&socket, &SocketAddrUnix::new(path)?)?;
    verify()?;
    Ok(UnixStream::from(socket))
}

#[cfg(all(test, target_os = "linux", feature = "experimental-panel-transfer"))]
#[path = "../tests/support/panel_stream.rs"]
mod tests;
