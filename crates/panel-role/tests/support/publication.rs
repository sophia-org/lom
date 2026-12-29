use super::*;
use lom::ui::PreviewDriver;
use sophia_shell_protocol::shell_files::ShellFileKind as Kind;

struct Rig {
    _dir: Directory,
    settings: Settings,
    role: Role,
    peer: Peer,
    _server: OwnedFd,
    actions: Vec<Action>,
}

impl Rig {
    fn new(name: &str) -> Self {
        let (dir, settings, mut role, mut peer, server) = session(name);
        provision(&settings, &mut role, &mut peer);
        role.deadline = Instant::now() + TIMEOUT * 3;
        Self {
            _dir: dir,
            settings,
            role,
            peer,
            _server: server,
            actions: vec![],
        }
    }
    fn turn(&mut self) -> Result<(), String> {
        self.peer.pump();
        self.role
            .observe(&self.settings, Instant::now(), &mut self.actions)
    }
    fn until(&mut self, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + WAIT;
        while !done(self) {
            assert!(Instant::now() < end);
            self.turn().unwrap()
        }
    }
    fn commit(&mut self, kind: Kind) -> Vec<u8> {
        self.until(|r| !r.peer.submissions.is_empty());
        let held = self.peer.submissions.pop_front().unwrap();
        let id = held.id;
        let bytes = &held.bytes;
        let header = decode_shell_file_record(bytes, ShellFileClass::Candidate)
            .unwrap()
            .header;
        assert_eq!((header.kind, header.submission_id), (kind, id));
        self.peer.accept(&held, kind);
        held.bytes
    }
    fn event(&mut self, tx: TransactionId, record: Record) {
        let (kind, body) = encode_shell_file_transaction_body(&ShellFileTransactionRecord {
            transaction: tx,
            record,
        })
        .unwrap();
        self.peer.event(kind, &body);
    }
    fn draw(&self) -> Draw {
        let model = panel::model(
            &self.settings.config,
            &self.settings.theme,
            21,
            self.role.indicators.as_ref(),
        );
        let mut driver = PreviewDriver::new(model.clone(), 320, 32, 1.0, false).unwrap();
        let (_, targets) = driver.scene_and_targets();
        Draw {
            model: Box::new(model),
            targets,
        }
    }
    fn release(&mut self, status: Status) {
        let draw = self.draw();
        self.role.publication.offered(draw, Instant::now()).unwrap();
        if let Some(draw) = self.role.publication.released(status).unwrap() {
            self.role.copied(draw, Instant::now()).unwrap()
        }
    }
    fn demand(&mut self) -> (TransactionId, ContentFramePermit) {
        self.release(Status::Copied);
        let request =
            decode_shell_file_transaction(&self.commit(Kind::FrameDemand), Kind::FrameDemand)
                .unwrap();
        let Record::FrameDemand(d) = request.record else {
            panic!()
        };
        (
            request.transaction,
            ContentFramePermit {
                grant: d.grant,
                output: d.output,
                demand_id: d.demand_id,
                permit_id: d.demand_id + 50,
                state: 1,
                reason: 0,
                ttl_ms: 250,
                max_candidate_bytes: 8192,
            },
        )
    }
    fn candidate(&mut self, n: u64) -> ShellFileCandidate {
        let (tx, permit) = self.demand();
        assert_eq!(permit.demand_id, n);
        self.event(tx, Record::FramePermit(permit));
        let c = decode_shell_file_candidate(&self.commit(Kind::Candidate)).unwrap();
        assert_eq!(c.candidate.candidate_generation, n);
        assert_eq!(
            c.candidate.placements[0].resource,
            ContentResourceId {
                id: 1,
                generation: n
            }
        );
        assert_eq!(c.candidate.pacing_permit, 50 + n);
        assert_eq!(c.candidate.targets.len(), 1);
        let t = &c.candidate.targets[0];
        assert_eq!(
            (
                t.target_id,
                t.action_id,
                t.target_generation,
                t.action_kind,
                t.surface_index
            ),
            (3, 5, 1, 1, 0)
        );
        let draw = self.draw();
        let original = draw.targets.iter().find(|t| t.indicator == 3).unwrap();
        assert_eq!(
            t.bounds_px,
            ContentPixelRect {
                x: original.x,
                y: original.y,
                width: original.width,
                height: original.height
            }
        );
        c
    }
    fn outcome(&mut self, c: &ShellFileCandidate, kind: u16, epoch: u64) {
        let v = &c.candidate;
        self.event(
            c.transaction,
            Record::CandidateOutcome(ContentCandidateOutcome {
                grant: v.grant,
                candidate_generation: v.candidate_generation,
                output: v.output,
                kind,
                reason: 0,
                presentation_epoch: epoch,
                work_area_generation: 1,
                wm_commit_generation: 1,
            }),
        );
    }
    fn click(&mut self, c: &ShellFileCandidate, epoch: u64, event_id: u64) -> ContentActionAck {
        let v = &c.candidate;
        let t = &v.targets[0];
        self.event(
            TransactionId::from_raw(120 + event_id),
            Record::Action(ContentAction {
                grant: v.grant,
                output: v.output,
                allocation: v.surfaces[0].allocation,
                candidate_generation: v.candidate_generation,
                presentation_epoch: epoch,
                interaction_generation: v.interaction_generation,
                target_id: t.target_id,
                target_generation: t.target_generation,
                action_id: t.action_id,
                event_id,
                kind: 1,
                reason: 0,
            }),
        );
        let Record::ActionAck(ack) =
            decode_shell_file_transaction(&self.commit(Kind::ActionAck), Kind::ActionAck)
                .unwrap()
                .record
        else {
            panic!()
        };
        ack
    }
    fn retire(&mut self, n: u64) {
        let tx = decode_shell_file_resource_retire(&self.commit(Kind::ResourceRetire)).unwrap();
        let Record::ResourceRetire(r) = tx.record else {
            panic!()
        };
        assert_eq!(
            r.resource,
            ContentResourceId {
                id: 1,
                generation: n
            }
        );
        assert!(!self.role.publication.ready());
        let body = encode_shell_file_resource_released_body(&ShellFileTransactionRecord {
            transaction: TransactionId::from_raw(99),
            record: Record::ResourceReleased(ContentResourceReleased {
                grant: r.grant,
                resource: r.resource,
                reason: 0,
            }),
        })
        .unwrap();
        self.peer.event(Kind::ResourceReleased, &body);
        self.until(|r| r.role.publication.ready());
    }
}

#[test]
fn shown_model_owns_the_click_until_replaced() {
    let mut r = Rig::new("input");
    r.release(Status::Late);
    r.release(Status::Withdrawn);
    let c = r.candidate(1);
    assert_eq!(c.transaction.raw(), 3);
    r.outcome(&c, 1, 0);
    assert_eq!(r.click(&c, 9, 1).disposition, 2);
    r.outcome(&c, 2, 9);
    r.role.indicators.as_mut().unwrap().generation = 8;
    assert_eq!(r.click(&c, 9, 2).disposition, 1);
    let activation =
        decode_shell_file_indicator_activate(&r.commit(Kind::IndicatorActivate)).unwrap();
    assert_eq!(activation.activation.snapshot_generation, 7);
    assert_eq!(activation.activation.event_id, 2);
    let result = ShellIndicatorActivationOutcome {
        connection_epoch: 41,
        snapshot_generation: 7,
        event_id: 2,
        status: ShellIndicatorActivationStatus::Stale,
        reason: 1,
    };
    let body =
        encode_shell_file_indicator_activation_outcome_body(&ShellFileIndicatorActivationOutcome {
            transaction: activation.transaction,
            outcome: result,
        })
        .unwrap();
    r.peer.event(Kind::IndicatorActivationOutcome, &body);
    r.until(|r| {
        r.actions
            .iter()
            .any(|a| matches!(a,Action::Activation(v) if *v==result))
    });
    assert_eq!(r.click(&c, 9, 2).disposition, 2);
    let next = r.candidate(2);
    r.outcome(&next, 2, 10);
    r.retire(1);
    assert_eq!(r.click(&c, 9, 3).disposition, 2);
    assert_eq!(r.click(&next, 10, 4).disposition, 1);
    let a = decode_shell_file_indicator_activate(&r.commit(Kind::IndicatorActivate)).unwrap();
    assert_eq!(a.activation.snapshot_generation, 8);
}

#[test]
fn rejection_retires_only_the_replacement() {
    let mut r = Rig::new("reject");
    let first = r.candidate(1);
    r.outcome(&first, 2, 9);
    r.until(|r| r.role.publication.ready());
    let second = r.candidate(2);
    assert_eq!(second.transaction.raw(), 5);
    r.outcome(&second, 3, 0);
    r.retire(2);
    assert_eq!(r.click(&first, 9, 1).disposition, 1);
}

pub(super) fn relay() -> (
    crate::Pipeline,
    std::os::unix::net::UnixStream,
    crate::SocketId,
) {
    use std::io::{Read, Write};
    let (stream, mut server) = std::os::unix::net::UnixStream::pair().unwrap();
    server.set_read_timeout(Some(WAIT)).unwrap();
    let host = std::thread::spawn(move || {
        let mut version = [0; 21];
        server.read_exact(&mut version).unwrap();
        assert_eq!(version[4], 100);
        version[4] = 101;
        server.write_all(&version).unwrap();
        server
    });
    let identity = crate::SocketId::read(stream.as_fd()).unwrap();
    let relay = crate::Pipeline::over(stream, Default::default(), WAIT).unwrap();
    (relay, host.join().unwrap(), identity)
}

#[test]
fn dispatch_stops_at_each_outstanding_deadline_even_on_a_live_connection() {
    for stage in ["release", "permit", "present", "retire", "activation"] {
        let mut r = Rig::new(stage);
        match stage {
            "release" => r
                .role
                .publication
                .offered(r.draw(), Instant::now() - TIMEOUT)
                .unwrap(),
            "permit" => {
                r.demand();
            }
            "present" => {
                let c = r.candidate(1);
                r.outcome(&c, 1, 0);
            }
            "retire" => {
                let c = r.candidate(1);
                r.outcome(&c, 3, 0);
                r.commit(Kind::ResourceRetire);
            }
            "activation" => {
                let c = r.candidate(1);
                r.outcome(&c, 2, 9);
                assert_eq!(r.click(&c, 9, 1).disposition, 1);
                r.commit(Kind::IndicatorActivate);
            }
            _ => unreachable!(),
        }
        if stage != "release" {
            r.until(|r| r.role.custody.deadline().is_none());
        }
        let at = r.role.publication.deadline().unwrap();
        assert_eq!(r.role.expiry(), Some(at));
        let mut service = crate::Service {
            settings: r.settings,
            origin: Instant::now(),
            stage: Some(crate::Stage::Live(Box::new(r.role))),
        };
        let result = if stage == "release" {
            service.wait(WAIT).unwrap();
            service.dispatch()
        } else {
            service.dispatch_at(at)
        };
        assert_eq!(
            result.unwrap_err(),
            "sheet service deadline expired",
            "{stage}"
        );
        assert!(service.dispatch().is_err());
        assert!(service.wait(WAIT).is_err());
    }
}

#[test]
fn wrong_candidate_transaction_cannot_enable_clicks() {
    let mut r = Rig::new("wrong-tx");
    let mut c = r.candidate(1);
    c.transaction = TransactionId::from_raw(77);
    r.outcome(&c, 2, 5);
    let until = Instant::now() + WAIT;
    loop {
        assert!(Instant::now() < until);
        if let Err(e) = r.turn() {
            assert!(e.contains("WrongTransaction"), "{e}");
            break;
        }
    }
    assert!(r.actions.is_empty());
}

#[test]
fn unrelated_activation_response_is_terminal() {
    let mut r = Rig::new("wrong-activation");
    let c = r.candidate(1);
    r.outcome(&c, 2, 7);
    assert_eq!(r.click(&c, 7, 1).disposition, 1);
    let a = decode_shell_file_indicator_activate(&r.commit(Kind::IndicatorActivate)).unwrap();
    let body =
        encode_shell_file_indicator_activation_outcome_body(&ShellFileIndicatorActivationOutcome {
            transaction: TransactionId::from_raw(a.transaction.raw() + 1),
            outcome: ShellIndicatorActivationOutcome {
                connection_epoch: 41,
                snapshot_generation: 7,
                event_id: 1,
                status: ShellIndicatorActivationStatus::Accepted,
                reason: 0,
            },
        })
        .unwrap();
    r.peer.event(Kind::IndicatorActivationOutcome, &body);
    let until = Instant::now() + WAIT;
    loop {
        assert!(Instant::now() < until);
        if let Err(e) = r.turn() {
            assert!(e.contains("activation outcome changed identity"), "{e}");
            break;
        }
    }
    assert!(!r.actions.iter().any(|a| matches!(a, Action::Activation(_))));
}

#[test]
fn a_stalled_retirement_prevents_a_third_destination() {
    let mut r = Rig::new("two");
    let first = r.candidate(1);
    r.outcome(&first, 2, 9);
    r.until(|r| r.role.publication.ready());
    let second = r.candidate(2);
    r.outcome(&second, 2, 10);
    let retire = decode_shell_file_resource_retire(&r.commit(Kind::ResourceRetire)).unwrap();
    assert_eq!(retire.transaction.raw(), 6);
    let Record::ResourceRetire(old) = retire.record else {
        panic!()
    };
    assert_eq!(
        old.resource,
        ContentResourceId {
            id: 1,
            generation: 1
        }
    );
    assert!(
        r.role
            .publication
            .offered(r.draw(), Instant::now())
            .is_err()
    );
    assert!(
        r.role
            .retired(
                ContentResourceId {
                    id: 1,
                    generation: 2
                },
                0
            )
            .is_err()
    );
    assert!(r.role.retired(old.resource, 1).is_err());
    assert!(!r.role.publication.ready());
}

#[test]
fn stale_or_too_small_permit_cannot_publish() {
    for stale in [true, false] {
        let mut r = Rig::new(if stale {
            "stale-permit"
        } else {
            "small-permit"
        });
        let (tx, mut permit) = r.demand();
        if stale {
            permit.demand_id += 1
        } else {
            permit.max_candidate_bytes = 1
        }
        r.event(tx, Record::FramePermit(permit));
        let until = Instant::now() + WAIT;
        loop {
            assert!(Instant::now() < until);
            if let Err(e) = r.turn() {
                assert!(e.contains("permit"), "{e}");
                break;
            }
        }
        assert_eq!(r.peer.submitted, 2);
    }
}
