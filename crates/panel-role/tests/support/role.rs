use super::*;
#[allow(dead_code)]
#[path = "../../../../tests/support/files_wire.rs"]
mod files_wire;
#[path = "../../../../tests/support/sheet_peer.rs"]
mod scripted;
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};
use scripted::{Peer, WAIT};
use sophia_shell_protocol::{shell_files::*, *};
use std::{io::IoSlice, mem::MaybeUninit, path::PathBuf};

struct Directory {
    verifier: crate::UnixStream,
    path: PathBuf,
    _relay_host: std::os::unix::net::UnixStream,
}
impl Drop for Directory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.path).unwrap()
    }
}

fn lease(role: crate::SocketId, relay: crate::SocketId) -> (Lease, crate::UnixStream) {
    let (client, host) = crate::UnixStream::pair().unwrap();
    host.set_read_timeout(Some(WAIT)).unwrap();
    (
        Lease::new(
            role,
            relay,
            GpuGrant {
                epoch: 41,
                render_node: "/fixture/renderD128".into(),
                device_major: 226,
                device_minor: 128,
                pci_bus_id: None,
                pci_vendor_id: None,
                pci_device_id: None,
            },
            Issuer::Supplied(Box::new(|_, _, _, _, _| panic!("unexpected issue"))),
            client,
        )
        .unwrap(),
        host,
    )
}

fn launch_pair(
    settings: &mut Settings,
) -> (
    crate::RestrictedRole,
    std::os::unix::net::UnixStream,
    std::os::unix::net::UnixListener,
) {
    settings.path.set_file_name("launch");
    let listener = std::os::unix::net::UnixListener::bind(&settings.path).unwrap();
    let role = crate::RestrictedRole::connect(&settings.path).unwrap();
    let (host, _) = listener.accept().unwrap();
    (role, host, listener)
}

fn supplied_launch(
    role: &crate::RestrictedRole,
    relay: &std::os::unix::net::UnixStream,
) -> (Lease, crate::UnixStream) {
    lease(
        crate::SocketId::read(role.as_fd()).unwrap(),
        crate::SocketId::read(relay.as_fd()).unwrap(),
    )
}

fn session(name: &str) -> (Directory, Settings, Role, Peer, OwnedFd) {
    let path = std::env::temp_dir().join(format!("lom-sheet-{}-{name}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let (relay, host, identity) = publication_tests::relay();

    let listener = net::socket_with(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )
    .unwrap();
    net::bind(
        &listener,
        &SocketAddrUnix::new(path.join("t533.sheet")).unwrap(),
    )
    .unwrap();
    net::listen(&listener, 1).unwrap();
    let (config, theme) =
        lom::config::parse_shell_config(include_str!("../../../../examples/minimal/shell.kdl"))
            .unwrap();
    let settings = Settings {
        path: path.join("role"),
        config,
        theme,
        allowance: 32,
    };
    let (c, p) = scripted::connect(&settings.path);
    let (supplied, verifier) = lease(crate::SocketId::read(c.as_fd()).unwrap(), identity);
    let dir = Directory {
        path,
        _relay_host: host,
        verifier,
    };
    let role = Role::new(c, &settings, Instant::now(), supplied, relay).unwrap();
    // No output or allocation yet. The server gets one nonblocking accept.
    let server = net::accept(&listener).unwrap();
    assert_eq!(p.submitted, 0);
    (dir, settings, role, p, server)
}

fn marker(server: &OwnedFd, bytes: u64) {
    let fd = rustix::fs::memfd_create(c"marker", rustix::fs::MemfdFlags::CLOEXEC).unwrap();
    rustix::fs::ftruncate(&fd, bytes).unwrap();
    let fds = [fd.as_fd()];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut c = net::SendAncillaryBuffer::new(&mut space);
    assert!(c.push(net::SendAncillaryMessage::ScmRights(&fds)));
    assert_eq!(
        net::sendmsg(
            server,
            &[IoSlice::new(b"S")],
            &mut c,
            net::SendFlags::NOSIGNAL
        )
        .unwrap(),
        1
    );
}

fn indicators(p: &mut Peer) {
    let bytes = encode_shell_file_indicators(
        ShellFileHeader {
            kind: ShellFileKind::Indicators,
            connection_epoch: 41,
            submission_id: 0,
            sequence: 0,
        },
        &ShellFileIndicators {
            transaction: TransactionId::from_raw(60),
            snapshot: ShellIndicatorSnapshot {
                connection_epoch: 41,
                generation: 7,
                active_output: Some(OutputId::from_raw(21)),
                statuses: vec![],
                indicators: vec![ShellIndicator {
                    output: OutputId::from_raw(21),
                    indicator: 3,
                    action: 5,
                    slot: 0,
                    state_bits: 1,
                    label: "desk".into(),
                }],
            },
        },
    )
    .unwrap();
    p.object("indicators", 52, bytes);
    p.announce(ShellFileKind::Indicators, 7, 52);
}

fn provision(settings: &Settings, role: &mut Role, p: &mut Peer) {
    indicators(p);
    scripted::publish(p);
    let until = Instant::now() + WAIT;
    while role.binding.is_none() || role.indicators.is_none() {
        assert!(Instant::now() < until);
        p.pump();
        role.observe(settings, Instant::now(), &mut vec![]).unwrap();
        if let Some(submit) = p.submissions.pop_front() {
            let request = decode_shell_file_allocation_request(&submit.bytes).unwrap();
            let Record::AllocationRequest(a) = request.record else {
                panic!()
            };
            assert_eq!(
                (a.desired_width, a.desired_height),
                (320, settings.config.height)
            );
            p.accept(&submit, ShellFileKind::AllocationRequest);
            scripted::allocate(p);
        }
    }
    let model = panel::model(
        &settings.config,
        &settings.theme,
        21,
        role.indicators.as_ref(),
    );
    assert_eq!(model.workspaces.entries[0].name, "desk");
    assert_eq!(model.epoch, 41);
    assert_eq!(p.submitted, 1);
}

#[test]
fn descriptor_and_metadata_in_either_order() {
    for first in [true, false] {
        let (_dir, settings, mut role, mut p, server) =
            session(if first { "early" } else { "late" });
        if first {
            marker(&server, 40960);
            assert!(role.delivery().unwrap().is_none());
            assert!(role.receiver.socket().is_none());
        }
        provision(&settings, &mut role, &mut p);
        let until = Instant::now() + WAIT;
        loop {
            assert!(Instant::now() < until);
            p.pump();
            role.observe(&settings, Instant::now(), &mut vec![])
                .unwrap();
            if let Some((binding, claim, layout)) = role.delivery().unwrap() {
                assert_eq!(claim.discovery.as_slice(), p.objects["sheet"].bytes);
                let fd = role.delivery.object.take().unwrap();
                assert_eq!(layout.pixels, binding.pixels);
                assert_eq!((layout.bytes, layout.pitch), (40960, 1280));
                assert!(
                    rustix::io::fcntl_getfd(fd)
                        .unwrap()
                        .contains(rustix::io::FdFlags::CLOEXEC)
                );
                assert!(role.delivery().is_err());
                break;
            }
            if role.delivery.layout.is_some() {
                marker(&server, 40960)
            }
        }
    }
}

#[test]
fn descriptor_does_not_survive_lost_role_authority() {
    let (_dir, settings, mut role, p, server) = session("lost");
    marker(&server, 40960);
    assert!(role.delivery().unwrap().is_none());
    drop(p);
    assert!(
        role.observe(&settings, Instant::now(), &mut vec![])
            .is_err()
    );
}

#[test]
fn wrong_length_or_changed_binding_never_crosses_import_boundary() {
    for wrong_length in [true, false] {
        let (_dir, settings, mut role, mut p, server) =
            session(if wrong_length { "short" } else { "stale" });
        provision(&settings, &mut role, &mut p);
        if !wrong_length {
            role.binding.as_mut().unwrap().topology += 1
        }
        marker(&server, if wrong_length { 40959 } else { 40960 });
        let until = Instant::now() + WAIT;
        loop {
            assert!(Instant::now() < until);
            p.pump();
            role.observe(&settings, Instant::now(), &mut vec![])
                .unwrap();
            match role.delivery() {
                Err(e) => {
                    assert!(e.contains(if wrong_length { "length" } else { "identity" }));
                    break;
                }
                Ok(None) => {}
                Ok(Some(_)) => panic!("accepted bad delivery"),
            }
        }
    }
}

fn queue_input(role: &Role, p: &mut Peer) -> ContentAction {
    let id = role.binding.unwrap().identity;
    let action = ContentAction {
        grant: id.grant,
        output: id.output,
        allocation: id.allocation,
        candidate_generation: 1,
        presentation_epoch: 1,
        interaction_generation: 1,
        target_id: 3,
        target_generation: 1,
        action_id: 5,
        event_id: 1,
        kind: 1,
        reason: 0,
    };
    let (kind, body) = encode_shell_file_transaction_body(&ShellFileTransactionRecord {
        transaction: TransactionId::from_raw(17),
        record: Record::Action(action.clone()),
    })
    .unwrap();
    p.event(kind, &body);
    action
}

#[test]
fn input_is_returned_and_never_activates_unpublished_targets() {
    let (_dir, settings, mut role, mut p, _server) = session("action");
    provision(&settings, &mut role, &mut p);
    let action = queue_input(&role, &mut p);
    let mut actions = vec![];
    let until = Instant::now() + WAIT;
    while p.submitted < 2 {
        assert!(Instant::now() < until);
        p.pump();
        role.observe(&settings, Instant::now(), &mut actions)
            .unwrap();
    }
    assert!(matches!(actions.as_slice(),[Action::Input(a)] if *a==action));
    let response =
        decode_shell_file_transaction(&p.submissions[0].bytes, ShellFileKind::ActionAck).unwrap();
    assert_eq!(
        response.record,
        Record::ActionAck(panel::ack(&action, false))
    );
}

#[test]
fn lost_launch_relay_is_terminal_without_reconnect() {
    let (_dir, mut settings, _role, _peer, _server) = session("relay");
    let (client, _host, _listener) = launch_pair(&mut settings);
    let (relay, other) = std::os::unix::net::UnixStream::pair().unwrap();
    let (lease, _verifier) = supplied_launch(&client, &relay);
    let mut service = crate::Service::from_protected_launch(crate::ProtectedLaunch {
        lease,
        role: client,
        relay,
        settings,
    })
    .unwrap();
    drop(other);
    let until = Instant::now() + WAIT;
    while service.dispatch().is_ok() {
        assert!(Instant::now() < until);
        if service.wait(WAIT).is_err() {
            break;
        }
    }
    assert!(service.stage.is_none());
    assert!(service.dispatch().is_err());
    assert!(service.wait(Duration::ZERO).is_err());
}

#[test]
fn unacknowledged_publication_write_has_a_fixed_deadline() {
    let (_dir, settings, mut role, mut p, _server) = session("deadline");
    provision(&settings, &mut role, &mut p);
    let now = Instant::now();
    role.deadline = now + 3 * TIMEOUT;
    let id = role.binding.unwrap().identity;
    let request = Record::FrameDemand(ContentFrameDemand {
        grant: id.grant,
        output: id.output,
        allocation: id.allocation,
        demand_id: 1,
        reason: 1,
    });
    let tx = role.next().unwrap();
    role.custody.record(
        role.connection
            .enqueue_content_tracked(tx, &request)
            .unwrap(),
    );
    assert!(
        role.observe(
            &settings,
            now + TIMEOUT + Duration::from_secs(1),
            &mut vec![]
        )
        .is_err()
    );
}

#[path = "initial.rs"]
mod initial_tests;

#[path = "owner.rs"]
mod owner_tests;

#[path = "publication.rs"]
mod publication_tests;

#[test]
fn late_coalesces_until_a_single_idle_wake() {
    let now = Instant::now();
    let at = now + Duration::from_millis(100);
    let mut draw = Redraw::default();
    draw.released(Status::Late, true, now);
    assert_eq!(draw.retry, Some(at));
    assert!(!draw.take(now));
    // Two changes before the deadline must not bypass or extend it.
    draw.dirty = true;
    assert!(!draw.take(now + Duration::from_millis(50)));
    draw.dirty = true;
    assert!(!draw.take(at - Duration::from_nanos(1)));
    assert_eq!(draw.retry, Some(at));
    assert!(draw.take(at));
    assert_eq!(draw.retry, None);
    assert!(!draw.take(at + TIMEOUT));
}

#[test]
fn redraw_request_supersedes_late_in_either_order() {
    for before in [true, false] {
        let now = Instant::now();
        let mut draw = Redraw::default();
        if before {
            draw.request();
        }
        draw.released(Status::Late, !before, now);
        if !before {
            draw.request();
        }
        assert_eq!(draw.retry, None);
        assert!(draw.take(now));
        assert!(!draw.take(now + TIMEOUT));
    }
}

#[test]
fn static_late_retries_but_withdrawn_and_copied_stay_idle() {
    let now = Instant::now();
    for status in [Status::Copied, Status::Withdrawn, Status::Late] {
        let mut draw = Redraw::default();
        assert!(!draw.take(now));
        draw.released(status, true, now);
        assert_eq!(draw.retry.is_some(), status == Status::Late);
        assert_eq!(draw.take(now + TIMEOUT), status == Status::Late);
        assert!(!draw.take(now + TIMEOUT * 2));
        assert_eq!(draw.retry, None);
    }
}

#[test]
fn protected_entry_stop_or_invalid_settings_close_both_channels() {
    use std::{io::Read, os::unix::net::UnixStream};
    for valid in [true, false] {
        let (_dir, mut settings, ..) = session(if valid { "stop" } else { "invalid" });
        if !valid {
            settings.allowance = 0;
        }
        let (role, host, _listener) = launch_pair(&mut settings);
        let (relay, supervisor) = UnixStream::pair().unwrap();
        let result = crate::Service::from_protected_launch(crate::ProtectedLaunch {
            lease: supplied_launch(&role, &relay).0,
            role,
            relay,
            settings,
        });
        let mut service = result.ok();
        assert_eq!(service.is_some(), valid);
        if let Some(service) = &mut service {
            service.stop();
            assert!(service.dispatch().is_err());
            assert!(service.wait(Duration::ZERO).is_err());
        }
        for mut peer in [host, supervisor] {
            peer.set_nonblocking(true).unwrap();
            assert_eq!(peer.read(&mut [0]).unwrap(), 0);
        }
    }
}

#[test]
fn issuer_sees_only_the_bound_role_once_and_refusal_is_terminal() {
    for valid in [true, false] {
        let (mut dir, settings, mut role, mut p, server) =
            session(if valid { "deny" } else { "device" });
        provision(&settings, &mut role, &mut p);
        let expected = role.binding.unwrap();
        let inode = rustix::fs::fstat(role.connection.as_fd()).unwrap().st_ino;
        let authority = &mut role.lease;
        if valid {
            authority.issue = Some(Issuer::Supplied(Box::new(
                move |connection, binding, object, layout, grant| {
                    assert_eq!(rustix::fs::fstat(connection.as_fd()).unwrap().st_ino, inode);
                    assert_eq!(binding.identity, expected.identity);
                    assert_eq!(binding.topology, expected.topology);
                    assert_eq!(binding.pixels, expected.pixels);
                    assert_eq!(binding.scale, expected.scale);
                    assert_eq!(grant.epoch, connection.connection_epoch());
                    assert_eq!((grant.device_major, grant.device_minor), layout.render);
                    assert_eq!(rustix::fs::fstat(object).unwrap().st_size, 40960);
                    Err("issuer refused object".into())
                },
            )));
        } else {
            authority.grant.device_minor += 1;
        }
        marker(&server, 40960);
        let mut service = crate::Service {
            settings,
            origin: Instant::now(),
            stage: Some(crate::Stage::Live(Box::new(role))),
        };
        let end = Instant::now() + WAIT;
        let mut handshake = valid;
        let error = loop {
            assert!(Instant::now() < end);
            p.pump();
            if let Err(error) = service.dispatch() {
                break error;
            }
            if handshake
                && matches!(&service.stage, Some(crate::Stage::Live(r)) if r.pending.is_some())
            {
                initial_tests::approve(&mut dir.verifier, &mut service);
                handshake = false;
            }
        };
        assert_eq!(
            error,
            if valid {
                "issuer refused object"
            } else {
                "sheet does not match protected GPU grant"
            }
        );
        assert_eq!(service.dispatch().unwrap_err(), "sheet service stopped");
    }
}

#[test]
fn stale_launch_grant_is_rejected_before_receiver_connect() {
    let (dir, settings, ..) = session("epoch");
    let (connection, _peer) = scripted::connect(&dir.path.join("other"));
    let (relay, _host, identity) = publication_tests::relay();
    let (mut other, _verifier) =
        lease(crate::SocketId::read(connection.as_fd()).unwrap(), identity);
    other.grant.epoch += 1;
    assert_eq!(
        Role::new(connection, &settings, Instant::now(), other, relay)
            .err()
            .unwrap(),
        "protected GPU grant belongs to another connection"
    );
}

#[test]
fn launch_rejects_another_role_socket_from_same_process() {
    changed_channel(true);
}

#[test]
fn launch_rejects_another_relay_socket_from_same_process() {
    changed_channel(false);
}

fn changed_channel(change_role: bool) {
    use std::os::unix::net::UnixStream;
    let (_dir, mut settings, ..) = session(if change_role {
        "other-role"
    } else {
        "other-relay"
    });
    let (mut role, _host, _listener) = launch_pair(&mut settings);
    let (mut relay, _supervisor) = UnixStream::pair().unwrap();
    let (lease, _verifier) = supplied_launch(&role, &relay);
    let (replacement, _peer) = UnixStream::pair().unwrap();
    if change_role {
        role = crate::RestrictedRole::connect(&settings.path).unwrap();
    } else {
        relay = replacement;
    }
    assert_eq!(
        crate::Service::from_protected_launch(crate::ProtectedLaunch {
            role,
            relay,
            settings,
            lease
        })
        .err()
        .as_deref(),
        Some("protected launch channels changed")
    );
}

#[test]
fn live_role_rejects_a_same_epoch_lease_from_another_connection() {
    let (_dir, settings, mut role, mut peer, server) = session("substitute");
    let (_other_dir, _, other, _other_peer, _server) = session("original");
    provision(&settings, &mut role, &mut peer);
    role.lease = other.lease;
    marker(&server, 40960);
    let mut service = crate::Service {
        settings,
        origin: Instant::now(),
        stage: Some(crate::Stage::Live(Box::new(role))),
    };
    let end = Instant::now() + WAIT;
    let result = loop {
        assert!(Instant::now() < end);
        peer.pump();
        if let Err(e) = service.dispatch() {
            break e;
        }
    };
    assert_eq!(result, "protected sheet role changed");
    assert_eq!(service.dispatch().unwrap_err(), "sheet service stopped");
}

#[test]
fn entry_rejects_a_different_role_path() {
    let (_dir, mut settings, ..) = session("changed-path");
    let (role, _host, _listener) = launch_pair(&mut settings);
    let (relay, _supervisor) = std::os::unix::net::UnixStream::pair().unwrap();
    settings.path = settings.path.with_file_name("other");
    assert_eq!(
        crate::Service::from_protected_launch(crate::ProtectedLaunch {
            lease: supplied_launch(&role, &relay).0,
            role,
            relay,
            settings,
        })
        .err()
        .as_deref(),
        Some("protected role path changed")
    );
}

#[test]
fn role_connector_rejects_relative_paths_before_connect() {
    assert_eq!(
        crate::RestrictedRole::connect(std::path::Path::new("bar/t533.9p"))
            .err()
            .as_deref(),
        Some("protected role path must be absolute")
    );
}

#[test]
fn same_session_before_launch() {
    use std::{
        io::Read,
        os::unix::net::{UnixListener, UnixStream},
        process::{Command, Stdio},
    };

    // A real second process supplies a connected relay. The lease names
    // the exact sockets in both cases, so socket equality alone passes.
    const CHILD: &str = "LOM_TEST_RELAY_LISTENER";
    if let Some(path) = std::env::var_os(CHILD) {
        let mut stream = UnixStream::connect(path).unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        return;
    }

    let (dir, mut settings, ..) = session("split-launch");
    let (role, mut host, _listener) = launch_pair(&mut settings);
    let path = dir.path.join("relay");
    let listener = UnixListener::bind(&path).unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "role::tests::same_session_before_launch"])
        .env(CHILD, &path)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut wait = [rustix::event::PollFd::new(
        &listener,
        rustix::event::PollFlags::IN,
    )];
    assert_eq!(
        rustix::event::poll(&mut wait, Some(&TIMEOUT.try_into().unwrap())).unwrap(),
        1
    );
    let relay = listener.accept().unwrap().0;
    let (lease, _verifier) = supplied_launch(&role, &relay);
    let err = crate::Service::from_protected_launch(crate::ProtectedLaunch {
        lease,
        role,
        relay,
        settings,
    })
    .err();
    assert!(child.wait().unwrap().success());
    assert_eq!(host.read(&mut [0]).unwrap(), 0);
    assert_eq!(err.as_deref(), Some("protected launch peer mismatch"));
}
