use super::Receiver;
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use std::io::{ErrorKind, IoSlice, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;

struct Host {
    path: PathBuf,
    listener: OwnedFd,
}

impl Host {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("lom61-{}-{name}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let listener = net::socket_with(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            None,
        )
        .unwrap();
        net::bind(
            &listener,
            &SocketAddrUnix::new(dir.join("t533.sheet")).unwrap(),
        )
        .unwrap();
        net::listen(&listener, 4).unwrap();
        Self {
            path: dir.join("t533.9p"),
            listener,
        }
    }

    fn role(&self) -> (UnixStream, UnixStream) {
        let listener = UnixListener::bind(&self.path).unwrap();
        let role = UnixStream::connect(&self.path).unwrap();
        (role, listener.accept().unwrap().0)
    }

    fn open(&self, role: &UnixStream) -> (Receiver, OwnedFd) {
        let receiver = Receiver::connect(&self.path, role.as_fd()).unwrap();
        (receiver, net::accept(&self.listener).unwrap())
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        std::fs::remove_dir_all(self.path.parent().unwrap()).unwrap();
    }
}

fn send(server: &OwnedFd, bytes: &[u8], count: usize) -> UnixStream {
    let (marker, observer) = UnixStream::pair().unwrap();
    observer
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .unwrap();
    let fds = vec![marker.as_fd(); count];
    let mut space = [std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(16))];
    let mut control = net::SendAncillaryBuffer::new(&mut space);
    if count > 0 {
        assert!(control.push(net::SendAncillaryMessage::ScmRights(&fds)));
    }
    assert_eq!(
        net::sendmsg(
            server,
            &[IoSlice::new(bytes)],
            &mut control,
            net::SendFlags::NOSIGNAL
        )
        .unwrap(),
        bytes.len()
    );
    observer
}

#[test]
fn pending_silent_then_one_cloexec_marker() {
    let host = Host::new("once");
    let (role, _session) = host.role();
    let (mut rx, server) = host.open(&role);
    let socket = rx.socket().unwrap();
    assert!(
        rustix::fs::fcntl_getfl(socket)
            .unwrap()
            .contains(rustix::fs::OFlags::NONBLOCK)
    );
    assert!(
        rustix::io::fcntl_getfd(socket)
            .unwrap()
            .contains(rustix::io::FdFlags::CLOEXEC)
    );
    assert!(rx.receive(role.as_fd()).unwrap().is_none());
    assert!(rx.socket().is_some());
    assert_eq!(
        net::recv(&server, &mut [0u8; 1], net::RecvFlags::DONTWAIT),
        Err(rustix::io::Errno::AGAIN)
    );
    let mut marker = send(&server, b"S", 1);
    let mut extra = send(&server, b"S", 1);
    let fd = rx.receive(role.as_fd()).unwrap().unwrap();
    assert!(
        rustix::io::fcntl_getfd(&fd)
            .unwrap()
            .contains(rustix::io::FdFlags::CLOEXEC)
    );
    UnixStream::from(fd).write_all(b"x").unwrap();
    let mut b = [0];
    marker.read_exact(&mut b).unwrap();
    assert_eq!(b, *b"x");
    assert!(rx.socket().is_none());
    assert!(rx.receive(role.as_fd()).is_err());
    assert!(rx.socket().is_none());
    assert_eq!(extra.read(&mut b).unwrap(), 0);
}

#[test]
fn rejects_bad_packets_and_closes_all_rights() {
    let host = Host::new("bad");
    let (role, _session) = host.role();
    for (bytes, count) in [
        (b"S".as_slice(), 0),
        (b"X", 1),
        (b"SS", 1),
        (b"", 1),
        (b"S", 2),
        (b"S", 16),
    ] {
        let (mut rx, server) = host.open(&role);
        let mut marker = send(&server, bytes, count);
        assert!(rx.receive(role.as_fd()).is_err());
        assert!(rx.socket().is_none());
        assert!(rx.receive(role.as_fd()).is_err());
        assert!(rx.socket().is_none());
        assert_eq!(marker.read(&mut [0]).unwrap(), 0);
    }
    let (mut rx, server) = host.open(&role);
    net::shutdown(&server, net::Shutdown::Both).unwrap();
    assert!(rx.receive(role.as_fd()).is_err());
    assert!(rx.socket().is_none());
}

#[test]
fn refuses_disconnected_role_at_delivery() {
    let host = Host::new("dead");
    let (role, session) = host.role();
    let (mut rx, server) = host.open(&role);
    let mut marker = send(&server, b"S", 1);
    session.shutdown(std::net::Shutdown::Both).unwrap();
    assert!(rx.receive(role.as_fd()).is_err());
    assert!(rx.socket().is_none());
    assert_eq!(marker.read(&mut [0]).unwrap(), 0);
}

#[test]
fn refuses_another_live_process() {
    use std::process::{Command, Stdio};
    if let Some(path) = std::env::var_os("LOM_TEST_ROLE_SOCKET") {
        let mut socket = UnixStream::connect(path).unwrap();
        assert_eq!(socket.read(&mut [0]).unwrap(), 0);
        return;
    }
    let host = Host::new("wrong");
    let listener = UnixListener::bind(&host.path).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "panel_sheet::tests::refuses_another_live_process",
        ])
        .env("LOM_TEST_ROLE_SOCKET", &host.path)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let role = listener.accept().unwrap().0;
    let result = Receiver::connect(&host.path, role.as_fd()).err();
    drop(role);
    assert!(child.wait().unwrap().success());
    assert_eq!(result.unwrap().kind(), ErrorKind::PermissionDenied);
}

#[test]
fn refuses_non_stream_role() {
    let host = Host::new("kind");
    let (role, _peer) = net::socketpair(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC,
        None,
    )
    .unwrap();
    assert!(Receiver::connect(&host.path, role.as_fd()).is_err());
}

#[test]
fn refuses_identity_outside_pidfs() {
    let (socket, _) = UnixStream::pair().unwrap();
    assert!(super::identity(&socket.into()).is_err());
}

#[test]
fn a_new_connection_to_the_same_server_cannot_collect_the_sheet() {
    let host = Host::new("changed");
    let (role, _session) = host.role();
    let other = Host::new("replacement");
    let (replacement, _server) = other.role();
    let (mut rx, server) = host.open(&role);
    let mut marker = send(&server, b"S", 1);
    assert_eq!(
        rx.receive(replacement.as_fd()).unwrap_err().kind(),
        ErrorKind::PermissionDenied
    );
    assert!(rx.socket().is_none());
    assert!(rx.receive(role.as_fd()).is_err());
    assert_eq!(marker.read(&mut [0]).unwrap(), 0);
}

#[test]
fn launch_check_preserves_bytes_and_rejects_either_closed_channel() {
    use std::io::{Read, Write};
    for close_role in [false, true] {
        let (mut role, mut host) = UnixStream::pair().unwrap();
        let (mut relay, mut supervisor) = UnixStream::pair().unwrap();
        host.write_all(b"r").unwrap();
        supervisor.write_all(b"s").unwrap();
        super::check_launch_peer(role.as_fd(), relay.as_fd()).unwrap();
        let mut b = [0; 1];
        role.read_exact(&mut b).unwrap();
        assert_eq!(&b, b"r");
        relay.read_exact(&mut b).unwrap();
        assert_eq!(&b, b"s");
        if close_role {
            drop(host);
        } else {
            drop(supervisor);
        }
        assert!(super::check_launch_peer(role.as_fd(), relay.as_fd()).is_err());
    }
}
