//! Private one-shot panel sheet transport.
use nix::sys::socket::{getsockopt, sockopt::PeerPidfd};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::net::{
    self, AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags,
    SocketAddrUnix, SocketFlags, SocketType,
};
use std::{
    io::{self, IoSliceMut},
    mem::MaybeUninit,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::Path,
};

/// Pending sheet delivery tied to a live 9P connection.
pub struct Receiver {
    role: (u64, u64),
    session: OwnedFd,
    socket: Option<OwnedFd>,
}

fn identity(fd: &OwnedFd) -> io::Result<(u64, u64)> {
    const PID_FS_MAGIC: u64 = 0x50494446;
    if rustix::fs::fstatfs(fd)?.f_type as u64 != PID_FS_MAGIC {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let stat = rustix::fs::fstat(fd)?;
    Ok((stat.st_dev, stat.st_ino))
}

fn require_peer(session: &OwnedFd, stream: BorrowedFd<'_>) -> io::Result<()> {
    let peer = getsockopt(&stream, PeerPidfd)?;
    if identity(&peer)? != identity(session)? {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

/// Require the launch relay and restricted role to reach the same live Session.
/// This only checks continuity. The login owner must establish authority separately.
/// Call before moving either stream into the SDK. No protocol bytes are consumed.
pub fn check_launch_peer(role: BorrowedFd<'_>, relay: BorrowedFd<'_>) -> io::Result<()> {
    launch_session(role, relay).map(drop)
}

/// Pin the Session behind the actual launch relay and restricted role.
pub fn launch_session(role: BorrowedFd<'_>, relay: BorrowedFd<'_>) -> io::Result<OwnedFd> {
    for fd in [role, relay] {
        if net::sockopt::socket_type(fd)? != SocketType::STREAM {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    let session = getsockopt(&relay, PeerPidfd)?;
    require_peer(&session, role)?;
    let mut watch = [
        PollFd::new(&session, PollFlags::IN),
        PollFd::from_borrowed_fd(role, PollFlags::RDHUP),
        PollFd::from_borrowed_fd(relay, PollFlags::RDHUP),
    ];
    if poll(&mut watch, Some(&Timespec::default()))? != 0 {
        return Err(io::ErrorKind::NotConnected.into());
    }
    Ok(session)
}

impl Receiver {
    /// Connect beside the protected role path using its connected 9P socket.
    pub fn connect(path: &Path, role: BorrowedFd<'_>) -> io::Result<Self> {
        if net::sockopt::socket_type(role)? != SocketType::STREAM {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let session = getsockopt(&role, PeerPidfd)?;
        let socket = net::socket_with(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            None,
        )?;
        net::connect(
            &socket,
            &SocketAddrUnix::new(path.with_file_name("t533.sheet"))?,
        )?;
        // Session can be outside the panel's PID namespace, where numeric PIDs vanish.
        require_peer(&session, socket.as_fd())?;
        let stat = rustix::fs::fstat(role)?;
        let receiver = Self {
            role: (stat.st_dev, stat.st_ino),
            session,
            socket: Some(socket),
        };
        receiver.check_live(role)?;
        Ok(receiver)
    }

    /// Borrow the pending sheet socket for readiness polling.
    pub fn socket(&self) -> Option<BorrowedFd<'_>> {
        self.socket.as_ref().map(AsFd::as_fd)
    }

    /// Revalidate the same role and live Session even after delivery.
    pub fn check_live(&self, role: BorrowedFd<'_>) -> io::Result<()> {
        let stat = rustix::fs::fstat(role)?;
        if self.role != (stat.st_dev, stat.st_ino) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut watch = [
            PollFd::new(&self.session, PollFlags::IN),
            PollFd::from_borrowed_fd(role, PollFlags::RDHUP),
        ];
        if poll(&mut watch, Some(&Timespec::default()))? != 0 {
            return Err(io::ErrorKind::NotConnected.into());
        }
        Ok(())
    }

    /// Return None while pending. Success and errors both retire the socket.
    /// Borrow the same control socket anew so the SDK can advance 9P
    /// between polls. The receiver does not keep a second control handle.
    pub fn receive(&mut self, role: BorrowedFd<'_>) -> io::Result<Option<OwnedFd>> {
        let socket = self.socket.take().ok_or(io::ErrorKind::NotConnected)?;
        let mut byte = [0];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let result = net::recvmsg(
            &socket,
            &mut [IoSliceMut::new(&mut byte)],
            &mut control,
            RecvFlags::CMSG_CLOEXEC | RecvFlags::DONTWAIT,
        );
        self.check_live(role)?;
        let packet = match result {
            Err(rustix::io::Errno::AGAIN) => {
                self.socket = Some(socket);
                return Ok(None);
            }
            other => other?,
        };
        if packet.bytes != 1
            || byte != *b"S"
            || packet
                .flags
                .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC)
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut messages = control.drain();
        let Some(RecvAncillaryMessage::ScmRights(mut rights)) = messages.next() else {
            return Err(io::ErrorKind::InvalidData.into());
        };
        let fd = rights.next().ok_or(io::ErrorKind::InvalidData)?;
        if rights.next().is_some() || messages.next().is_some() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Some(fd))
    }
}

#[cfg(test)]
#[path = "../tests/support/panel_sheet.rs"]
mod tests;
