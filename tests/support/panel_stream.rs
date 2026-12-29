use rustix::io::Errno;
use std::io::{ErrorKind, IoSlice, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::net::UnixListener;

#[test]
fn panel_receives_only_bytes_or_refuses_before_connect() {
    let dir = std::env::temp_dir().join(format!("panel-stream-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    for name in ["t533.9p", "t533.sock"] {
        let path = dir.join(name);
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        match super::connect(&path) {
            Err(e) => {
                assert_eq!(e.raw_os_error(), Some(Errno::NOPROTOOPT.raw_os_error()));
                assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
                assert!(std::env::var_os("SOPHIA_T533_REQUIRE_PASSRIGHTS").is_none());
                eprintln!("{name} refused before connect");
            }
            Ok(mut panel) => {
                assert!(
                    rustix::io::fcntl_getfd(&panel)
                        .unwrap()
                        .contains(rustix::io::FdFlags::CLOEXEC)
                );
                let (mut session, _) = listener.accept().unwrap();
                let file = std::fs::File::open("/dev/null").unwrap();
                let rights = [file.as_fd()];
                let mut space =
                    [std::mem::MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
                let mut control = rustix::net::SendAncillaryBuffer::new(&mut space);
                assert!(control.push(rustix::net::SendAncillaryMessage::ScmRights(&rights)));
                assert_eq!(
                    rustix::net::sendmsg(
                        &session,
                        &[IoSlice::new(b"x")],
                        &mut control,
                        rustix::net::SendFlags::NOSIGNAL
                    ),
                    Err(Errno::PERM)
                );
                session.write_all(b"a").unwrap();
                let mut byte = [0];
                panel.read_exact(&mut byte).unwrap();
                assert_eq!(&byte, b"a");
                eprintln!("{name} rejected a descriptor and received plain bytes");
            }
        }
        std::fs::remove_file(path).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
}
