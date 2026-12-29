use super::*;
use crate::{Service, Stage};
use std::{
    cell::Cell,
    io::{Read, Write},
    os::unix::net::UnixStream,
    rc::Rc,
};

fn probe(host: &mut UnixStream, service: &mut Service) -> [u8; 144] {
    let mut bytes = [0; 144];
    host.read_exact(&mut bytes).unwrap();
    host.write_all(b"P").unwrap();
    service.dispatch().unwrap();
    service.wait(WAIT).unwrap();
    service.dispatch().unwrap();
    let mut reply = [0];
    host.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b"W");
    bytes
}

pub(super) fn approve(host: &mut UnixStream, service: &mut Service) {
    probe(host, service);
    host.write_all(&[b'Y'; 65]).unwrap();
}

#[test]
fn one_confirmation_retains_the_original_image_or_stops() {
    for case in [
        "confirmed",
        "replace",
        "change",
        "shorten",
        "refuse",
        "expire",
        "stop",
        "lost",
    ] {
        let (mut dir, settings, mut role, mut peer, server) = session(case);
        let host = &mut dir.verifier;
        provision(&settings, &mut role, &mut peer);
        let expected = peer.objects["sheet"].bytes.clone();
        let identity = Rc::new(Cell::new(None));
        let sent = identity.clone();
        let invoked = Rc::new(Cell::new(false));
        let called = invoked.clone();
        role.lease.issue = Some(Issuer::Supplied(Box::new(move |_, _, fd, _, _| {
            assert_eq!(case, "confirmed");
            assert!(!called.replace(true));
            let stat = rustix::fs::fstat(fd).unwrap();
            assert_eq!(sent.get(), Some((stat.st_dev, stat.st_ino)));
            Err("test handoff complete".into())
        })));
        marker(&server, 40960);
        let deadline = role.deadline;
        let mut service = Service {
            settings,
            origin: Instant::now(),
            stage: Some(Stage::Live(Box::new(role))),
        };
        while !matches!(&service.stage, Some(Stage::Live(r)) if r.pending.is_some()) {
            assert!(Instant::now() < deadline);
            peer.pump();
            assert!(service.dispatch().unwrap().is_empty());
        }
        let bytes = probe(host, &mut service);
        assert_eq!(&bytes[16..], expected);
        identity.set(Some((
            u64::from_le_bytes(bytes[..8].try_into().unwrap()),
            u64::from_le_bytes(bytes[8..16].try_into().unwrap()),
        )));
        let before = deadline - Duration::from_millis(1);
        assert!(service.dispatch_at(before).unwrap().is_empty());
        let Some(Stage::Live(role)) = &mut service.stage else {
            panic!()
        };
        assert_eq!(role.expiry(), Some(deadline));
        assert!(role.pending.is_some() && role.lease.issue.is_some() && role.running.is_none());
        assert!(peer.offers.is_empty() && !invoked.get());
        let fd = role.delivery.object.as_ref().unwrap();
        let stat = rustix::fs::fstat(fd).unwrap();
        assert_eq!(identity.get(), Some((stat.st_dev, stat.st_ino)));
        let expected = match case {
            "replace" => {
                let replacement =
                    rustix::fs::memfd_create(c"other", rustix::fs::MemfdFlags::CLOEXEC).unwrap();
                rustix::fs::ftruncate(&replacement, 40960).unwrap();
                role.delivery.object = Some(replacement);
                "initial sheet changed"
            }
            "change" => {
                role.delivery.layout.as_mut().unwrap().render_minor += 1;
                "initial sheet changed"
            }
            "shorten" => {
                rustix::fs::ftruncate(fd, 40959).unwrap();
                "sheet length differs from discovery"
            }
            "lost" => "verifier closed",
            "refuse" => "initial confirmation refused",
            "expire" => "sheet service deadline expired",
            "stop" => {
                service.stop();
                "sheet service stopped"
            }
            _ => "test handoff complete",
        };
        match case {
            "lost" => host.shutdown(std::net::Shutdown::Write).unwrap(),
            "stop" | "expire" => (),
            "refuse" => {
                host.write_all(b"N").unwrap();
                service.dispatch_at(before).unwrap();
            }
            _ => host.write_all(&[b'Y'; 65]).unwrap(),
        }
        let now = if case == "expire" { deadline } else { before };
        assert_eq!(service.dispatch_at(now).unwrap_err(), expected, "{case}");
        let mut reply = Vec::new();
        host.read_to_end(&mut reply).unwrap();
        assert_eq!(
            reply,
            if case == "refuse" {
                b"R".as_slice()
            } else {
                b""
            }
        );
        assert_eq!(invoked.get(), case == "confirmed");
        assert!(service.stage.is_none());
        assert_eq!(service.dispatch().unwrap_err(), "sheet service stopped");
        assert!(peer.offers.is_empty());
    }
}

fn exchange() -> confirmation::Exchange<u8> {
    confirmation::Exchange::new(&InitialClaim {
        dev: 7,
        ino: 9,
        discovery: [42; 128],
    })
}

#[test]
fn backpressure_never_reissues_or_publishes_before_i() {
    let (socket, mut host) = UnixStream::pair().unwrap();
    host.set_read_timeout(Some(WAIT)).unwrap();
    let fd = socket.as_fd();
    let mut exchange = exchange();
    let issued = Cell::new(false);
    let issue = |_: &[u8; 64]| {
        assert!(!issued.replace(true));
        Ok(7)
    };
    for (expected, reply) in [(144, b'P'), (1, b'Y'), (1, 0)] {
        assert!(exchange.writing());
        let mut filled = 0;
        loop {
            match net::send(fd, &[0; 4096], net::SendFlags::DONTWAIT) {
                Ok(n) => filled += n,
                Err(rustix::io::Errno::AGAIN) => break,
                Err(e) => panic!("{e}"),
            }
        }
        assert!(exchange.poll(fd, issue).unwrap().is_pending());
        assert!(exchange.writing());
        host.read_exact(&mut vec![0; filled]).unwrap();
        let result = exchange.poll(fd, issue).unwrap();
        let mut bytes = vec![0; expected];
        host.read_exact(&mut bytes).unwrap();
        if reply == 0 {
            assert_eq!(result, std::task::Poll::Ready(7));
            assert_eq!(bytes, b"I");
            assert_eq!(exchange.poll(fd, issue).unwrap_err(), "confirmation spent");
            assert!(confirmation::quiet(host.as_fd()).is_ok());
            break;
        }
        assert!(!issued.get());
        if reply == b'Y' {
            assert_eq!(bytes, b"W");
        }
        assert!(!exchange.writing());
        assert!(exchange.poll(fd, issue).unwrap().is_pending());
        host.write_all(&[reply]).unwrap();
        if reply == b'Y' {
            for _ in 0..64 {
                assert!(exchange.poll(fd, issue).unwrap().is_pending());
                assert!(!issued.get());
                assert!(!exchange.writing());
                host.write_all(&[1]).unwrap();
            }
        }
        assert!(exchange.poll(fd, issue).unwrap().is_pending());
    }
    assert!(issued.get());
}

#[test]
fn malformed_or_closed_verifier_is_terminal() {
    for (probe, data) in [
        (false, b"Y".as_slice()),
        (false, b"PY"),
        (true, b"P"),
        (true, b"NN"),
        (true, b""),
        (true, b"?"),
    ] {
        let (socket, mut host) = UnixStream::pair().unwrap();
        let fd = socket.as_fd();
        let mut exchange = exchange();
        let issue = |_: &[u8; 64]| panic!("unexpected issue");
        assert!(exchange.poll(fd, issue).unwrap().is_pending());
        host.read_exact(&mut [0; 144]).unwrap();
        if probe {
            host.write_all(b"P").unwrap();
            for _ in 0..2 {
                assert!(exchange.poll(fd, issue).unwrap().is_pending());
            }
            host.read_exact(&mut [0]).unwrap();
        }
        if data.is_empty() {
            host.shutdown(std::net::Shutdown::Write).unwrap();
        } else {
            host.write_all(data).unwrap();
        }
        assert!(exchange.poll(fd, issue).is_err());
        assert_eq!(exchange.poll(fd, issue).unwrap_err(), "confirmation spent");
        confirmation::quiet(host.as_fd()).unwrap();
    }
}

#[test]
fn owner_loss_before_delivery_stops_the_service() {
    let (dir, settings, role, _peer, _server) = session("owner-loss");
    let mut service = Service {
        settings,
        origin: Instant::now(),
        stage: Some(Stage::Live(Box::new(role))),
    };
    dir.verifier.shutdown(std::net::Shutdown::Write).unwrap();
    service.wait(WAIT).unwrap();
    assert_eq!(service.dispatch().unwrap_err(), "verifier closed");
    assert!(service.stage.is_none());
}

#[test]
fn verifier_cannot_be_either_protected_socket() {
    let (_dir, _, role, _peer, _server) = session("owner-alias");
    let (verifier, _host) = UnixStream::pair().unwrap();
    let id = crate::SocketId::read(verifier.as_fd()).unwrap();
    for (a, b) in [
        (id, role.lease.relay),
        (
            role.lease.role,
            crate::SocketId::read(verifier.as_fd()).unwrap(),
        ),
    ] {
        assert_eq!(
            Lease::new(
                a,
                b,
                role.lease.grant.clone(),
                Issuer::Supplied(Box::new(|_, _, _, _, _| panic!())),
                verifier.try_clone().unwrap()
            )
            .err()
            .unwrap(),
            "verifier must be a separate channel"
        );
    }
}

#[test]
fn incomplete_signature_cannot_issue_or_announce_success() {
    for len in [1, 2, 64, 66] {
        let (socket, mut host) = UnixStream::pair().unwrap();
        let fd = socket.as_fd();
        let mut x = exchange();
        let issue = |_: &[u8; 64]| panic!("unexpected issue");
        assert!(x.poll(fd, issue).unwrap().is_pending());
        host.read_exact(&mut [0; 144]).unwrap();
        host.write_all(b"P").unwrap();
        for _ in 0..2 {
            assert!(x.poll(fd, issue).unwrap().is_pending());
        }
        host.read_exact(&mut [0]).unwrap();
        host.write_all(&vec![b'Y'; len]).unwrap();
        if len < 65 {
            assert!(x.poll(fd, issue).unwrap().is_pending());
            assert!(!x.writing());
            host.shutdown(std::net::Shutdown::Write).unwrap();
        }
        assert!(x.poll(fd, issue).is_err());
        assert_eq!(x.poll(fd, issue).unwrap_err(), "confirmation spent");
        confirmation::quiet(host.as_fd()).unwrap();
    }
}
