use super::*;

#[test]
fn early_redraw_is_consumed_while_waiting_for_descriptor() {
    let (_dir, settings, mut role, mut p, _server) = session("early-redraw");
    provision(&settings, &mut role, &mut p);
    let until = Instant::now() + WAIT;
    while role.delivery.layout.is_none() {
        assert!(Instant::now() < until);
        p.pump();
        role.turn(&settings, Instant::now(), &mut vec![]).unwrap();
    }
    let seq = p.next_sequence();
    let mut bytes = b"SS1N".to_vec();
    bytes.extend(96u32.to_le_bytes());
    for n in [41, 9, 41, seq, 0, 11, 1, 21, 5, 1, 0] {
        bytes.extend(n.to_le_bytes());
    }
    p.event_raw(&bytes);
    while role.connection.panel_sheet_freshness() != Some(1) {
        assert!(Instant::now() < until);
        p.pump();
        role.turn(&settings, Instant::now(), &mut vec![]).unwrap();
    }
    assert!(role.receiver.socket().is_some());
    assert_eq!(role.connection.take_panel_sheet_redraw(), None);
    assert_eq!(role.connection.panel_sheet_freshness(), Some(1));
}

use crate::{ProtectedLaunch, Service, Stage};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
};

#[test]
fn cancellation_preempts_launch_without_consuming_signal() {
    let (_dir, mut settings, ..) = session("owner-cancel");
    settings.config.renderer = lom::config::Renderer::Gpu;
    let (role, mut host, _listener) = launch_pair(&mut settings);
    let (relay, mut supervisor) = UnixStream::pair().unwrap();
    let (lease, mut verifier) = supplied_launch(&role, &relay);
    let launch = ProtectedLaunch {
        lease,
        role,
        relay,
        settings,
    };
    let (mut cancel, mut tx) = UnixStream::pair().unwrap();
    tx.write_all(b"x").unwrap();
    crate::entry::run_admitted(launch, cancel.as_fd(), |_| {
        panic!("work after cancellation")
    })
    .unwrap();
    let mut byte = [0];
    cancel.read_exact(&mut byte).unwrap();
    assert_eq!(byte, *b"x");
    for peer in [&mut host, &mut supervisor, &mut verifier] {
        assert_eq!(peer.read(&mut byte).unwrap(), 0);
    }
}

#[test]
fn owner_observes_input_once_then_stops_on_cancellation_eof() {
    let (_dir, settings, mut role, mut p, _server) = session("owner-input");
    provision(&settings, &mut role, &mut p);
    let until = Instant::now() + WAIT;
    while p.reader.is_none() {
        assert!(Instant::now() < until);
        p.pump();
        role.turn(&settings, Instant::now(), &mut vec![]).unwrap();
    }
    let expected = queue_input(&role, &mut p);
    assert!(p.pump());
    let service = Service {
        settings,
        origin: Instant::now(),
        stage: Some(Stage::Live(Box::new(role))),
    };
    let (cancel, tx) = UnixStream::pair().unwrap();
    let mut tx = Some(tx);
    service
        .run(cancel.as_fd(), |action| {
            assert!(matches!(action, Action::Input(a) if a == expected));
            drop(tx.take().unwrap());
        })
        .unwrap();
    assert!(tx.is_none());
}

#[test]
fn owner_propagates_expiry_without_waiting_or_restarting() {
    let (_dir, settings, mut role, _p, _server) = session("owner-expired");
    role.deadline = Instant::now();
    let service = Service {
        settings,
        origin: Instant::now(),
        stage: Some(Stage::Live(Box::new(role))),
    };
    let (cancel, _tx) = UnixStream::pair().unwrap();
    assert_eq!(
        service.run(cancel.as_fd(), |_| panic!()).unwrap_err(),
        "sheet service deadline expired"
    );
}
