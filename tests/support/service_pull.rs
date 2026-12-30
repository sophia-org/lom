//! The real service, CPU worker and pull client against a scripted Session.
//! It checks every offer and scene. No compositor, helper or copy is involved.
use super::{
    tests::files_wire::{EPOCH, Submission, Wire},
    *,
};
use crate::{config::parse_shell_config, render::RendererWorker};
use sophia_9p_client::pipeline::{Pipeline, PipelineLimits, Reply};
use sophia_image_producer::ExclusivePanel;
use sophia_shell_client::ShellClientOptions;
use sophia_shell_protocol::{
    pixel_records::{Binding, Frame},
    shell_files::*,
    *,
};
use std::{
    collections::BTreeMap,
    os::{
        fd::FromRawFd,
        unix::net::{UnixListener, UnixStream},
    },
    sync::mpsc,
};

const CAPABILITIES: u64 = 0x3004_0781;
const TOPOLOGY: u64 = 4;
const GRANT: ContentGrant = ContentGrant {
    connection_epoch: EPOCH,
    content_grant_epoch: 9,
};
const OUTPUT: ContentOutputId = ContentOutputId {
    id: 2,
    generation: 3,
};
const BAR: ContentAllocationId = ContentAllocationId {
    id: 11,
    generation: 1,
};

/// When Session closes the popout, relative to its current picture.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dismiss {
    Now,
    Granted,
    OfferWaiting,
    CopyIssued,
    Accepted,
    Committed,
}

enum Control {
    /// Click a button of the bar (0) or popout (1), counted from its end.
    Click(u16, usize),
    Dismiss(Dismiss),
    /// Keep the next bar frame from being shown until released.
    HoldFrame(bool),
    /// Cancel the next frame, as Session does while the screen is locked.
    CancelFrame,
}

/// One scene on screen.
struct Shown {
    pictures: Vec<ContentResourceId>,
    targets: Vec<ContentTarget>,
    copied: Option<ContentResourceId>,
}

struct Owner {
    wire: Wire,
    controls: mpsc::Receiver<Control>,
    shown: mpsc::Sender<Shown>,
    dismissed: mpsc::Sender<()>,
    bar: Binding,
    child: Option<Binding>,
    last_child: Option<Binding>,
    granted: Option<ContentAllocationResult>,
    children: u64,
    offers: u64,
    /// Surface, newest generation, and whether an accepted copy is held.
    pictures: BTreeMap<u64, (bool, u64, bool)>,
    stream: Option<ShellFrameStreamKey>,
    scene: Vec<ContentResourceId>,
    commit: Option<ShellFrameCommit>,
    last: Option<(ContentCandidate, u64)>,
    copied: Option<ContentResourceId>,
    dismiss: Option<Dismiss>,
    hold: bool,
    cancel: bool,
    epoch: u64,
    events: u64,
}

fn header(kind: ShellFileKind) -> ShellFileHeader {
    ShellFileHeader {
        kind,
        connection_epoch: EPOCH,
        submission_id: 0,
        sequence: 0,
    }
}

impl Owner {
    fn content(&mut self, transaction: TransactionId, record: ShellContentRecord) {
        let record = ShellFileTransactionRecord {
            transaction,
            record,
        };
        let (kind, body) = match &record.record {
            ShellContentRecord::AllocationResult(_) => (
                ShellFileKind::AllocationResult,
                encode_shell_file_allocation_result_body(&record).unwrap(),
            ),
            ShellContentRecord::ResourceStatus(_) => (
                ShellFileKind::ResourceStatus,
                encode_shell_file_resource_status_body(&record).unwrap(),
            ),
            ShellContentRecord::ResourceReleased(_) => (
                ShellFileKind::ResourceReleased,
                encode_shell_file_resource_released_body(&record).unwrap(),
            ),
            _ => encode_shell_file_transaction_body(&record).unwrap(),
        };
        self.wire.event(kind, &body);
    }

    fn frame(&mut self, record: &ShellFrameRecord) {
        let mut header = header(record.kind());
        header.sequence = self.wire.next_sequence();
        let bytes = encode_shell_frame_record(header, record, 13).unwrap();
        self.wire.event_raw(&bytes);
    }

    fn publish(&mut self) {
        let mut bytes = self.bar.discovery(TOPOLOGY);
        if let Some(child) = self.child {
            bytes[4..8].copy_from_slice(&136u32.to_le_bytes());
            bytes.extend_from_slice(&child.discovery(TOPOLOGY)[40..]);
        }
        self.wire.object("pixel-pull-v1", 50, bytes);
    }

    fn allocate(&mut self, transaction: TransactionId, request: ContentAllocationRequest) {
        let mut result = ContentAllocationResult {
            grant: GRANT,
            allocation_request_id: request.allocation_request_id,
            status: 1,
            reason: 0,
            output: OUTPUT,
            allocation: BAR,
            parent: request.parent,
            scale_generation: 5,
            logical: Default::default(),
            pixel: regions::full_rect(1920, 24),
            scale_numerator: 1,
            scale_denominator: 1,
            allowed_reservation_extent: 24,
            margins: request.margins,
            acknowledged_anchor: request.anchor_parent_rect,
        };
        if request.operation == 3 {
            let child = self.child.take().expect("a popout to release");
            assert_eq!(request.prior, child.allocation);
            assert_eq!(self.scene.len(), 1, "still on screen");
            assert!(self.held(true).is_empty(), "its pictures are retired first");
            self.publish();
            result.status = 3;
            result.allocation = request.prior;
            result.pixel = Default::default();
            result.scale_generation = 0;
            result.scale_numerator = 0;
            result.scale_denominator = 0;
            result.allowed_reservation_extent = 0;
        } else if request.parent != ContentAllocationId::default() {
            assert_eq!((request.parent, request.role), (BAR, 2));
            assert!(self.child.is_none(), "one popout at a time");
            assert_eq!(request.parent_presentation_epoch, self.epoch, "stale click");
            self.children += 1;
            result.allocation = ContentAllocationId {
                id: 12,
                generation: self.children,
            };
            result.pixel = regions::full_rect(request.desired_width, request.desired_height);
            result.allowed_reservation_extent = 0;
            self.child = Some(Binding {
                allocation: result.allocation,
                width: request.desired_width,
                height: request.desired_height,
                ..self.bar
            });
            self.publish();
        }
        result.logical = ContentLogicalRect {
            x: 0,
            y: 0,
            width: result.pixel.width,
            height: result.pixel.height,
        };
        let granted = result.status == 1 && result.allocation != BAR;
        if granted {
            self.granted = Some(result.clone());
        }
        self.content(transaction, ShellContentRecord::AllocationResult(result));
        if granted {
            self.dismiss_at(Dismiss::Granted);
        }
    }

    /// Accepted pictures of one surface that were never released.
    fn held(&self, popout: bool) -> Vec<u64> {
        self.pictures
            .iter()
            .filter(|(_, (surface, _, held))| *surface == popout && *held)
            .map(|(id, _)| *id)
            .collect()
    }

    fn dismiss_at(&mut self, now: Dismiss) {
        if self.dismiss != Some(now) {
            return;
        }
        self.dismiss = None;
        self.dismissed.send(()).unwrap();
        let child = self.child.take().expect("a popout to dismiss");
        self.last_child = Some(child);
        let granted = self.granted.take().unwrap();
        self.publish();
        self.content(
            TransactionId::from_raw(900 + self.children),
            ShellContentRecord::AllocationResult(ContentAllocationResult {
                allocation_request_id: 0,
                status: 4,
                reason: ContentReason::AllocationLost as u16,
                ..granted
            }),
        );
    }

    fn offer(&mut self, bytes: &[u8]) {
        let word = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
        let (number, resource) = (
            word(32),
            ContentResourceId {
                id: word(40),
                generation: word(48),
            },
        );
        assert_eq!(number, self.offers + 1);
        self.offers = number;
        let allocation = ContentAllocationId {
            id: word(56),
            generation: word(64),
        };
        let popout = allocation != BAR;
        let binding = [Some(self.bar), self.child, self.last_child]
            .into_iter()
            .flatten()
            .find(|binding| binding.allocation == allocation)
            .expect("a surface that was granted");
        let frame = binding.frame(number, resource);
        assert_eq!(bytes, frame.offer(TOPOLOGY));
        let newest = self.pictures.keys().last().copied().unwrap_or(0);
        let picture = self.pictures.entry(resource.id).or_insert_with(|| {
            assert!(resource.id > newest, "new ids rise across both surfaces");
            (popout, 0, false)
        });
        assert_eq!(picture.0, popout, "an id never changes surface");
        assert_eq!(picture.1 + 1, resource.generation);
        assert!(!picture.2, "reused before release");
        picture.1 += 1;
        if popout {
            self.dismiss_at(Dismiss::OfferWaiting);
        }
        let live =
            |owner: &Self| !popout || owner.child.is_some_and(|c| c.allocation == allocation);
        if live(self) {
            let sequence = self.wire.next_sequence();
            self.wire.event_raw(&frame.request(sequence));
            if popout {
                self.dismiss_at(Dismiss::CopyIssued);
            }
        }
        let accepted = live(self);
        self.settle(frame, resource, number, binding, accepted);
        if accepted {
            self.pictures.get_mut(&resource.id).unwrap().2 = true;
            self.copied = Some(resource);
            if popout {
                self.dismiss_at(Dismiss::Accepted);
            }
        }
    }

    fn settle(
        &mut self,
        frame: Frame,
        resource: ContentResourceId,
        number: u64,
        binding: Binding,
        accepted: bool,
    ) {
        self.content(
            TransactionId::from_raw(number),
            ShellContentRecord::ResourceStatus(ContentResourceStatus {
                grant: GRANT,
                resource,
                status: if accepted { 2 } else { 4 },
                reason: if accepted {
                    0
                } else {
                    ContentReason::Cancelled as u16
                },
                next_ordinal: 0,
                admitted_bytes: if accepted {
                    u64::from(binding.width) * u64::from(binding.height) * 4
                } else {
                    0
                },
            }),
        );
        let sequence = self.wire.next_sequence();
        self.wire.event_raw(&frame.return_loan(sequence, !accepted));
    }

    fn outcome(&mut self, commit: &ShellFrameCommit, kind: u16, reason: u16) {
        let key = self.stream.unwrap();
        let shown = kind == 2;
        self.frame(&ShellFrameRecord::Outcome {
            transaction: commit.transaction,
            outcome: ContentCandidateOutcome {
                grant: GRANT,
                candidate_generation: commit.candidate.candidate_generation,
                output: OUTPUT,
                kind,
                reason,
                presentation_epoch: if shown { self.epoch } else { 0 },
                work_area_generation: u64::from(kind < 3),
                wm_commit_generation: u64::from(kind < 3),
            },
            stream_id: key.stream_id,
            allocation: key.allocation,
            facts_generation: key.facts_generation,
            credit_expires_msec: if kind == 1 { 0 } else { 250 },
        });
    }

    fn commit(&mut self, commit: ShellFrameCommit) {
        let scene = &commit.candidate;
        let popout = scene.surfaces.len() == 2;
        if popout {
            self.dismiss_at(Dismiss::Committed);
        }
        assert!(commit.image.is_none());
        assert_eq!(scene.surfaces[0].allocation, BAR);
        let pictures: Vec<_> = scene.placements.iter().map(|p| p.resource).collect();
        for (surface, picture) in pictures.iter().enumerate() {
            let known = self.pictures[&picture.id];
            assert_eq!(known, (surface == 1, picture.generation, true));
        }
        let changed = pictures.iter().filter(|p| !self.scene.contains(p)).count();
        assert!(changed <= 1, "one new picture for one commit");
        let gone: Vec<_> = self
            .scene
            .iter()
            .filter(|p| !pictures.contains(p))
            .collect();
        assert!(gone.len() <= 1);
        assert_eq!(commit.retire.map(|r| r.resource), gone.first().map(|p| **p));
        // The bar alone closes what is on screen, with nothing new.
        if !popout && self.scene.len() == 2 {
            assert_eq!(changed, 0);
        }
        if std::mem::take(&mut self.cancel) {
            self.outcome(&commit, 3, ContentReason::Cancelled as u16);
            return;
        }
        if popout
            && self
                .child
                .is_none_or(|c| c.allocation != scene.surfaces[1].allocation)
        {
            self.outcome(&commit, 3, ContentReason::Cancelled as u16);
            return;
        }
        self.outcome(&commit, 1, 0);
        self.epoch += 1;
        self.outcome(&commit, 2, 0);
        self.scene = pictures.clone();
        if let Some(retire) = commit.retire {
            self.release(retire.transaction, retire.resource);
        }
        self.shown
            .send(Shown {
                pictures,
                targets: scene.targets.clone(),
                copied: self.copied.take(),
            })
            .unwrap();
        self.last = Some((commit.candidate, self.epoch));
    }

    fn release(&mut self, transaction: TransactionId, resource: ContentResourceId) {
        let picture = self.pictures.get_mut(&resource.id).unwrap();
        assert_eq!((picture.1, picture.2), (resource.generation, true));
        assert!(!self.scene.contains(&resource), "retired while on screen");
        picture.2 = false;
        self.content(
            transaction,
            ShellContentRecord::ResourceReleased(ContentResourceReleased {
                grant: GRANT,
                resource,
                reason: 0,
            }),
        );
    }

    fn click(&mut self, surface: u16, from_end: usize) {
        self.events += 1;
        let (scene, epoch) = self.last.as_ref().expect("a scene to click");
        let target = scene
            .targets
            .iter()
            .filter(|target| target.surface_index == surface)
            .rev()
            .nth(from_end)
            .expect("a button there");
        let action = ContentAction {
            grant: GRANT,
            output: OUTPUT,
            allocation: scene.surfaces[usize::from(surface)].allocation,
            candidate_generation: scene.candidate_generation,
            presentation_epoch: *epoch,
            interaction_generation: scene.interaction_generation,
            target_id: target.target_id,
            target_generation: target.target_generation,
            action_id: target.action_id,
            event_id: self.events,
            kind: 1,
            reason: 0,
        };
        self.content(
            TransactionId::from_raw(action.event_id),
            ShellContentRecord::Action(action),
        );
    }

    fn submitted(&mut self, submission: &Submission) -> bool {
        let bytes = &submission.bytes;
        let kind = decode_shell_file_record_at_revision(bytes, ShellFileClass::Candidate, 13)
            .unwrap()
            .header
            .kind;
        self.wire.accept(submission, kind);
        match kind {
            ShellFileKind::Negotiate => {
                let hello = decode_shell_file_negotiate(bytes).unwrap();
                assert_eq!((hello.minimum_revision, hello.maximum_revision), (19, 19));
                assert_eq!(hello.required_capabilities, CAPABILITIES);
                let body = encode_shell_file_negotiated_body(ShellFileNegotiated {
                    welcome: ShellV1ServerWelcome {
                        selected_revision: 19,
                        connection_epoch: EPOCH,
                        capabilities: CAPABILITIES | 2,
                        max_descriptors: 16,
                        max_label_bytes: 32,
                        max_pending_activations: 16,
                    },
                    limits_published: true,
                })
                .unwrap();
                self.wire.event(ShellFileKind::Negotiated, &body);
                return true;
            }
            ShellFileKind::FrameStreamOpen
            | ShellFileKind::FrameStreamClose
            | ShellFileKind::FrameCommit => {
                match decode_panel_frame_record(bytes, ShellFileClass::Candidate, 13, 8192).unwrap()
                {
                    ShellFrameRecord::Open { transaction, key } => {
                        assert!(self.stream.is_none(), "popouts never reopen the stream");
                        assert_eq!(key.allocation, BAR);
                        self.stream = Some(key);
                        self.frame(&ShellFrameRecord::Opened {
                            transaction,
                            key,
                            ttl_millis: 250,
                        });
                    }
                    ShellFrameRecord::Commit(commit) => {
                        assert!(self.commit.replace(commit).is_none(), "one frame credit");
                    }
                    record => panic!("the bar's stream ended: {record:?}"),
                }
            }
            ShellFileKind::AllocationRequest => {
                let value = decode_shell_file_allocation_request(bytes).unwrap();
                let ShellContentRecord::AllocationRequest(request) = value.record else {
                    unreachable!()
                };
                self.allocate(value.transaction, request);
            }
            ShellFileKind::ResourceRetire => {
                let value = decode_shell_file_resource_retire(bytes).unwrap();
                let ShellContentRecord::ResourceRetire(retire) = value.record else {
                    unreachable!()
                };
                self.release(value.transaction, retire.resource);
            }
            ShellFileKind::ActionAck => {}
            kind => panic!("unexpected {kind:?}"),
        }
        false
    }

    fn run(mut self) {
        self.wire.revision = 13;
        let limits = encode_shell_file_limits(
            header(ShellFileKind::Limits),
            ContentLimits::prototype(GRANT),
        )
        .unwrap();
        self.wire.object("limits", 15, limits);
        self.publish();
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.wire.pump() {
            assert!(Instant::now() < deadline, "scripted Session deadline");
            while let Ok(control) = self.controls.try_recv() {
                match control {
                    Control::Click(surface, target) => self.click(surface, target),
                    Control::Dismiss(when) => {
                        self.dismiss = Some(when);
                        self.dismiss_at(Dismiss::Now);
                    }
                    Control::HoldFrame(hold) => self.hold = hold,
                    Control::CancelFrame => self.cancel = true,
                }
            }
            while let Some(submission) = self.wire.submissions.pop_front() {
                if self.submitted(&submission) {
                    self.publish_outputs();
                }
            }
            while let Some(offer) = self.wire.pull_writes.pop_front() {
                self.offer(&offer);
            }
            if !self.hold
                && let Some(commit) = self.commit.take()
            {
                self.commit(commit);
            }
            std::thread::sleep(Duration::from_micros(100));
        }
    }

    fn publish_outputs(&mut self) {
        let facts = ShellFileTransactionRecord {
            transaction: TransactionId::from_raw(2),
            record: ShellContentRecord::OutputFacts(ContentOutputFacts {
                grant: GRANT,
                facts_generation: TOPOLOGY,
                outputs: vec![ContentOutputFactsEntry {
                    output: OUTPUT,
                    local_width: 1920,
                    local_height: 1080,
                    scale_numerator: 1,
                    scale_denominator: 1,
                    scale_generation: 5,
                }],
            }),
        };
        let bytes = encode_shell_file_outputs(header(ShellFileKind::Outputs), &facts).unwrap();
        self.wire.object("outputs", 204, bytes);
        self.wire.announce(ShellFileKind::Outputs, TOPOLOGY, 204);
    }
}

/// The launcher's fixed 4 MiB source, owned only by this service.
fn source() -> ExclusivePanel {
    // SAFETY: a fresh descriptor, sized and sealed before its only mapping,
    // which takes ownership of its own copy of the file.
    unsafe {
        let fd = libc::memfd_create(
            c"panel".as_ptr(),
            libc::MFD_ALLOW_SEALING | libc::MFD_CLOEXEC,
        );
        let file = std::fs::File::from_raw_fd(fd);
        file.set_len(ExclusivePanel::CAPACITY as u64).unwrap();
        let seals = libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;
        assert_eq!(libc::fcntl(fd, libc::F_ADD_SEALS, seals), 0);
        ExclusivePanel::inherit(fd).unwrap()
    }
}

struct Session {
    service: Option<ShellService<RendererWorker>>,
    controls: mpsc::Sender<Control>,
    shown: mpsc::Receiver<Shown>,
    dismissed: mpsc::Receiver<()>,
    owner: Option<std::thread::JoinHandle<()>>,
    seconds: i64,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.service = None;
        let result = self.owner.take().unwrap().join();
        if !std::thread::panicking() {
            result.unwrap();
        }
    }
}

impl Session {
    fn start() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "lom-pull-{}-{}.sock",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let listener = UnixListener::bind(&path).unwrap();
        let (controls, commands) = mpsc::channel();
        let (send, shown) = mpsc::channel();
        let (closed, dismissed) = mpsc::channel();
        let owner = std::thread::spawn(move || {
            let stream: UnixStream = listener.accept().unwrap().0;
            Owner {
                wire: Wire::new(stream),
                controls: commands,
                shown: send,
                dismissed: closed,
                bar: Binding {
                    prefix: *b"SP1",
                    grant: GRANT,
                    channel: GRANT.content_grant_epoch,
                    allocation: BAR,
                    output: OUTPUT,
                    width: 1920,
                    height: 24,
                },
                child: None,
                last_child: None,
                granted: None,
                events: 300,
                children: 0,
                offers: 0,
                pictures: BTreeMap::new(),
                stream: None,
                scene: Vec::new(),
                commit: None,
                last: None,
                copied: None,
                dismiss: None,
                hold: false,
                cancel: false,
                epoch: 0,
            }
            .run();
        });
        // Pull takes only the connection that the launcher has attached.
        let timeout = Duration::from_secs(2);
        let mut pipeline = Pipeline::connect(&path, PipelineLimits::default(), timeout).unwrap();
        let (tag, root) = pipeline.attach(&[], &[]).unwrap();
        let attached = pipeline.wait(tag, Instant::now() + timeout).unwrap();
        assert!(matches!(attached, Reply::Attach(_)));
        let connection = ShellConnection::from_attached(
            pipeline,
            root,
            ShellClientOptions {
                minimum_revision: 19,
                maximum_revision: 19,
                required_capabilities: CAPABILITIES,
                handshake_timeout: timeout,
            },
        )
        .unwrap();
        std::fs::remove_file(&path).unwrap();
        let (config, theme) = parse_shell_config(
            "version 1\npanel \"p\" { position \"top\"; height 24; end { clock \"c\" { format \"%H:%M:%S\"; format-popup \"%B\"; }; }; }\ntheme \"t\" { defaults { font-size 13; }; }",
        )
        .unwrap();
        let mut service = ShellService::new(
            connection,
            config,
            theme,
            24,
            RendererWorker::start_cpu().unwrap().full_frames(),
            std::env::temp_dir(),
        )
        .unwrap();
        service.bind_pull(source()).unwrap();
        let mut session = Self {
            service: Some(service),
            controls,
            shown,
            dismissed,
            owner: Some(owner),
            seconds: 0,
        };
        session.tick();
        session.scene(1);
        session
    }

    fn service(&mut self) -> &mut ShellService<RendererWorker> {
        self.service.as_mut().unwrap()
    }

    /// One second passes on the bar's clock.
    fn tick(&mut self) {
        self.seconds += 1;
        let now =
            DateTime::<Utc>::UNIX_EPOCH.fixed_offset() + chrono::Duration::seconds(self.seconds);
        let service = self.service();
        service.observed_clock = Some(now);
        service.panels[0].model.time = now;
        service.panels[0].dirty = true;
    }

    fn control(&self, control: Control) {
        self.controls.send(control).unwrap();
    }

    #[track_caller]
    fn next(&mut self) -> Shown {
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            self.service().step().unwrap();
            if let Ok(shown) = self.shown.try_recv() {
                return shown;
            }
            assert!(Instant::now() < deadline, "no scene was shown");
            std::thread::yield_now();
        }
    }

    /// The next scene, which must have this many surfaces.
    #[track_caller]
    fn scene(&mut self, surfaces: usize) -> Shown {
        let shown = self.next();
        assert_eq!(shown.pictures.len(), surfaces);
        shown
    }

    #[track_caller]
    fn until(&mut self, what: &str, ready: impl Fn(&ShellService<RendererWorker>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(8);
        while !ready(self.service()) {
            assert!(Instant::now() < deadline, "{what}");
            self.service().step().unwrap();
            std::thread::yield_now();
        }
    }

    /// The popout's pictures and space are back, and only the bar remains.
    #[track_caller]
    fn settled(&mut self) {
        self.until("the popout was not given back", |service| {
            let panel = &service.panels[0];
            let free = |slot: &ResourceSlot| slot.state == ResourceState::Free;
            panel.model.popout.is_none()
                && panel.calendar.allocation.is_none()
                && service.presentations.is_empty()
                && service.rendering_panel.is_none()
                && panel.resources[2..].iter().all(free)
        });
        while self.shown.try_recv().is_ok() {}
    }

    #[track_caller]
    fn open(&mut self) -> Shown {
        self.control(Control::Click(0, 0));
        self.scene(2)
    }
}

#[test]
fn a_popout_opens_updates_beside_the_clock_and_closes_again_and_again() {
    let mut session = Session::start();
    for round in 0..4 {
        let opened = session.open();
        assert_eq!(opened.copied, Some(opened.pictures[1]));
        session.tick();
        let ticked = session.scene(2);
        assert_eq!(ticked.pictures[1], opened.pictures[1]);
        assert_eq!(ticked.copied, Some(ticked.pictures[0]));
        assert_eq!(ticked.targets, opened.targets, "a press stays valid");
        // The popout's last button closes it; the one before steps a month.
        let month = session.service().panels[0].model.month;
        session.control(Control::Click(1, 1));
        let stepped = session.scene(2);
        assert_ne!(session.service().panels[0].model.month, month);
        assert_eq!(stepped.pictures[0], ticked.pictures[0]);
        assert_ne!(stepped.pictures[1], ticked.pictures[1]);
        session.control(Control::Click(round % 2, 0));
        let closed = session.scene(1);
        assert_eq!(closed.copied, None, "closing copies nothing");
        session.settled();
        session.tick();
        session.scene(1);
    }
    let service = session.service();
    assert_eq!(service.next_resource, 5, "two pictures for each surface");
}

#[test]
fn the_bar_survives_a_popout_that_session_closes_at_any_moment() {
    for when in [
        Dismiss::Granted,
        Dismiss::OfferWaiting,
        Dismiss::CopyIssued,
        Dismiss::Accepted,
        Dismiss::Committed,
        Dismiss::Now,
    ] {
        let mut session = Session::start();
        for _ in 0..3 {
            if when == Dismiss::Now {
                session.open();
                session.control(Control::Dismiss(when));
            } else {
                session.control(Control::Dismiss(when));
                session.control(Control::Click(0, 0));
            }
            let deadline = Instant::now() + Duration::from_secs(8);
            while session.dismissed.try_recv().is_err() {
                assert!(Instant::now() < deadline, "{when:?} never happened");
                session.service().step().unwrap();
                std::thread::yield_now();
            }
            session.settled();
            session.tick();
            session.scene(1);
        }
        session.open();
    }
}

/// A bar frame that Session holds, and a click made while it waits.
fn clicked_during_a_frame() -> Session {
    let mut session = Session::start();
    // The peer can report the first scene before Lom consumes Presented.
    // Wait for the next commit so the click belongs to the held frame.
    let next = session.service().next_candidate_generation;
    session.control(Control::HoldFrame(true));
    session.tick();
    session.until("the clock update was never submitted", |service| {
        service.next_candidate_generation > next && !service.presentations.is_empty()
    });
    session.control(Control::Click(0, 0));
    session.until("the click was lost", |service| {
        service.panels[0].calendar.opening()
    });
    session
}

#[test]
fn a_click_during_a_bar_frame_opens_once_that_frame_is_shown() {
    let mut session = clicked_during_a_frame();
    session.control(Control::HoldFrame(false));
    session.scene(1);
    session.scene(2);
}

#[test]
fn a_click_during_a_frame_cancelled_by_a_lock_never_opens() {
    let mut session = clicked_during_a_frame();
    session.control(Control::CancelFrame);
    session.control(Control::HoldFrame(false));
    // The bar's own retry comes next, without a popout request before it.
    session.scene(1);
    let calendar = &session.service().panels[0].calendar;
    assert!(!calendar.opening() && calendar.allocation.is_none());
    session.tick();
    session.scene(1);
    let opened = session.open();
    assert_eq!(opened.pictures.len(), 2);
}
