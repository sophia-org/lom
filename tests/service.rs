//! Real-socket lifecycle coverage for the persistent content service.
// Needs the pixel connection, which only Linux has so far.
#![cfg(target_os = "linux")]

use lom::{
    config::parse_shell_config,
    model::Model,
    protocol::ContentPixels,
    service::{ContentRenderer, RenderedContent, ShellService},
    ui::ContentTargetLayout,
    update::Msg,
};
use sophia_shell_client::{ShellClientOptions, ShellConnection};
use sophia_shell_protocol::{
    ContentAction, ContentAllocationId, ContentAllocationResult, ContentCandidateChunk,
    ContentFramePermit, ContentGrant, ContentLogicalRect, ContentMargins, ContentOutputFacts,
    ContentOutputFactsEntry, ContentOutputId, ContentPixelRect, ContentReason, ContentResourceId,
    OutputId, SOPHIA_SHELL_CAPABILITY_CONTENT_DISCRETE_INPUT,
    SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE, SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER,
    SOPHIA_SHELL_CAPABILITY_INDICATOR_ACTIVATION, SOPHIA_SHELL_CAPABILITY_VIEW_INDICATORS,
    ShellContentRecord, ShellIndicator, ShellIndicatorActivationOutcome,
    ShellIndicatorActivationStatus, ShellIndicatorSnapshot, TransactionId,
};
use std::{
    os::unix::net::{UnixListener, UnixStream},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

#[path = "support/content_proof.rs"]
mod content_proof;
#[path = "support/files_peer.rs"]
mod files_peer;

#[path = "support/files_wire.rs"]
mod files_wire;
use files_peer::{Message, Peer};

#[path = "support/service_calendar.rs"]
mod service_calendar;
#[path = "support/service_fill.rs"]
mod service_fill;
#[path = "support/service_multiplex.rs"]
mod service_multiplex;
#[path = "support/service_refresh.rs"]
mod service_refresh;

const POLICY_INDICATOR_STATE_ACTIVE: u16 = 1;

static SOCKET_ID: AtomicU64 = AtomicU64::new(1);

#[test]
fn a_refused_file_submission_is_reported_without_waiting_for_an_owner_outcome() {
    let path = std::env::temp_dir().join(format!(
        "lom-refused-{}-{}.sock",
        std::process::id(),
        SOCKET_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let listener = UnixListener::bind(&path).unwrap();
    let (done, wait) = std::sync::mpsc::channel();
    let capabilities = SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE
        | SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER
        | sophia_shell_client::IMAGE_CAPABILITY_OWNED_RING;
    let server = std::thread::spawn(move || {
        let peer = Peer::with_refusal(
            listener.accept().unwrap().0,
            capabilities,
            Some(sophia_shell_protocol::shell_files::ShellFileKind::AllocationRequest),
        );
        peer.content(
            TransactionId::from_raw(2),
            ShellContentRecord::OutputFacts(ContentOutputFacts {
                grant: GRANT,
                facts_generation: 4,
                outputs: vec![ContentOutputFactsEntry {
                    output: OUTPUT,
                    local_width: 4,
                    local_height: 32,
                    scale_numerator: 2,
                    scale_denominator: 1,
                    scale_generation: 5,
                }],
            }),
        );
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
    });
    let connection = ShellConnection::connect_files(
        &path,
        ShellClientOptions {
            minimum_revision: 10,
            maximum_revision: 10,
            required_capabilities: capabilities,
            handshake_timeout: Duration::from_secs(2),
        },
    )
    .unwrap();
    let (config, theme) =
        parse_shell_config(include_str!("../examples/minimal/shell.kdl")).unwrap();
    let Err(error) = ShellService::new(
        connection,
        config,
        theme,
        48,
        ImmediateRenderer(None),
        path.parent().unwrap().to_path_buf(),
    ) else {
        panic!("refused allocation must fail the service");
    };
    assert!(error.contains("refused: errno=13"), "{error}");
    done.send(()).unwrap();
    server.join().unwrap();
    std::fs::remove_file(path).unwrap();
}
const GRANT: ContentGrant = ContentGrant {
    connection_epoch: files_wire::EPOCH,
    content_grant_epoch: 9,
};
const OUTPUT: ContentOutputId = ContentOutputId {
    id: 2,
    generation: 3,
};
const SECOND_OUTPUT: ContentOutputId = ContentOutputId {
    id: 3,
    generation: 4,
};

struct FixedRenderer {
    calls: usize,
    completed: Option<ContentPixels>,
    started: Option<std::sync::mpsc::Sender<()>>,
    release: std::sync::mpsc::Receiver<()>,
    gate_first: bool,
    target_message: Option<Msg>,
}

struct ImmediateRenderer(Option<ContentPixels>);

impl ContentRenderer for ImmediateRenderer {
    fn submit(
        &mut self,
        _identity: lom::service::RenderIdentity,
        _model: Model,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Result<(), String> {
        assert_eq!((width, height, scale), (8, 48, 2.0));
        self.0 = Some(ContentPixels::from_rgba8(
            width,
            height,
            vec![255; (width * height * 4) as usize],
        )?);
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<RenderedContent>, String> {
        Ok(self.0.take().map(|pixels| RenderedContent {
            pixels: pixels.into(),
            targets: Vec::new(),
        }))
    }
}
impl ContentRenderer for FixedRenderer {
    fn submit(
        &mut self,
        _identity: lom::service::RenderIdentity,
        model: Model,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Result<(), String> {
        assert_eq!((width, height, scale), (8, 48, 2.0));
        self.calls += 1;
        if let Some(started) = self.started.take() {
            started.send(()).unwrap();
        }
        // The clock may make the panel dirty again while this real-socket
        // scenario waits for action feedback.  A redraw after the second
        // publication still carries that publication's generation.
        let expected_generation = if self.calls == 1 { 6 } else { 7 };
        assert_eq!(model.workspaces.generation, expected_generation);
        assert_eq!(model.workspaces.active_output, Some(OUTPUT.id));
        assert_eq!(
            model.workspaces.entries[0].name,
            if self.calls == 1 { "one" } else { "two" }
        );
        assert!(model.workspaces.entries[0].active);
        self.target_message = Some(Msg::ActivateWorkspace {
            owner: model.module_id(0),
            epoch: model.workspaces.epoch,
            generation: model.workspaces.generation,
            indicator: model.workspaces.entries[0].id,
            action: model.workspaces.entries[0].action.unwrap(),
        });
        self.completed = Some(ContentPixels::from_rgba8(
            width,
            height,
            vec![255; (width * height * 4) as usize],
        )?);
        Ok(())
    }

    fn poll(&mut self) -> Result<Option<RenderedContent>, String> {
        if self.gate_first {
            if self.release.try_recv().is_err() {
                return Ok(None);
            }
            self.gate_first = false;
        }
        Ok(self.completed.take().map(|pixels| {
            let message = self.target_message.take().expect("render target message");
            RenderedContent {
                pixels: pixels.into(),
                targets: vec![ContentTargetLayout {
                    target_generation: 0,
                    message,
                    indicator: 14,
                    action: 15,
                    generation: 7,
                    x: 0,
                    y: 0,
                    width: 8,
                    height: 48,
                }],
            }
        }))
    }
}

#[test]
fn persistent_service_negotiates_allocates_uploads_and_waits_for_native_presentation() {
    let path = std::env::temp_dir().join(format!(
        "lom-serve-{}-{}.sock",
        std::process::id(),
        SOCKET_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let listener = UnixListener::bind(&path).unwrap();
    let (done_sender, done_receiver) = std::sync::mpsc::channel();
    let (started_sender, started_receiver) = std::sync::mpsc::channel();
    let (release_sender, release_receiver) = std::sync::mpsc::channel();
    let (activation_sender, activation_receiver) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        serve_one(
            listener.accept().unwrap().0,
            done_receiver,
            started_receiver,
            release_sender,
            activation_sender,
        )
    });
    let capabilities = SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER
        | SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE
        | SOPHIA_SHELL_CAPABILITY_CONTENT_DISCRETE_INPUT
        | SOPHIA_SHELL_CAPABILITY_VIEW_INDICATORS
        | SOPHIA_SHELL_CAPABILITY_INDICATOR_ACTIVATION
        | sophia_shell_client::IMAGE_CAPABILITY_OWNED_RING;
    let connection = ShellConnection::connect_files(
        &path,
        ShellClientOptions {
            minimum_revision: 10,
            maximum_revision: 10,
            required_capabilities: capabilities,
            handshake_timeout: Duration::from_secs(2),
        },
    )
    .unwrap();
    let (config, theme) =
        parse_shell_config(include_str!("../examples/minimal/shell.kdl")).unwrap();
    let mut service = ShellService::new(
        connection,
        config,
        theme,
        48,
        FixedRenderer {
            calls: 0,
            completed: None,
            started: Some(started_sender),
            release: release_receiver,
            gate_first: true,
            target_message: None,
        },
        path.parent().unwrap().to_path_buf(),
    )
    .unwrap();
    let mut presented = 0;
    while presented < 2 {
        presented += service.step().unwrap();
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while activation_receiver.try_recv().is_err() {
        assert!(
            std::time::Instant::now() < deadline,
            "activation did not complete"
        );
        service.step().unwrap();
        std::thread::yield_now();
    }
    done_sender.send(()).unwrap();
    server.join().unwrap();
    let _ = std::fs::remove_file(path);
}

#[test]
fn candidate_generations_are_unique_across_outputs() {
    let path = std::env::temp_dir().join(format!(
        "lom-serve-multi-output-{}-{}.sock",
        std::process::id(),
        SOCKET_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let listener = UnixListener::bind(&path).unwrap();
    let (done_sender, done_receiver) = std::sync::mpsc::channel();
    let (drained_sender, drained_receiver) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        serve_two_outputs(listener.accept().unwrap().0, done_receiver, drained_sender)
    });
    let capabilities = SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER
        | SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE
        | SOPHIA_SHELL_CAPABILITY_VIEW_INDICATORS
        | sophia_shell_client::IMAGE_CAPABILITY_OWNED_RING;
    let connection = ShellConnection::connect_files(
        &path,
        ShellClientOptions {
            minimum_revision: 10,
            maximum_revision: 10,
            required_capabilities: capabilities,
            handshake_timeout: Duration::from_secs(2),
        },
    )
    .unwrap();
    let (config, theme) =
        parse_shell_config(include_str!("../examples/minimal/shell.kdl")).unwrap();
    let mut service = ShellService::new(
        connection,
        config,
        theme,
        48,
        ImmediateRenderer(None),
        path.parent().unwrap().to_path_buf(),
    )
    .unwrap();
    let mut presented = 0;
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while presented < 4 || drained_receiver.try_recv().is_err() {
        assert!(
            std::time::Instant::now() < deadline,
            "multiplexed retirement did not drain"
        );
        presented += service.step().unwrap();
        std::thread::yield_now();
    }
    done_sender.send(()).unwrap();
    server.join().unwrap();
    let _ = std::fs::remove_file(path);
}

fn serve_two_outputs(
    stream: UnixStream,
    done: std::sync::mpsc::Receiver<()>,
    drained: std::sync::mpsc::Sender<()>,
) {
    let expected = SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER
        | SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE
        | SOPHIA_SHELL_CAPABILITY_VIEW_INDICATORS
        | sophia_shell_client::IMAGE_CAPABILITY_OWNED_RING;
    let mut stream = Peer::new(stream, expected);
    initialize_two_outputs(&mut stream);
    service_multiplex::exchange(&mut stream);
    drained.send(()).unwrap();
    done.recv_timeout(Duration::from_secs(2)).unwrap();
}

fn initialize_two_outputs(stream: &mut Peer) {
    send(
        stream,
        0,
        ShellContentRecord::Limits(sophia_shell_protocol::ContentLimits::prototype(GRANT)),
    );
    send(
        stream,
        2,
        ShellContentRecord::OutputFacts(ContentOutputFacts {
            grant: GRANT,
            facts_generation: 4,
            outputs: [OUTPUT, SECOND_OUTPUT]
                .into_iter()
                .map(|output| ContentOutputFactsEntry {
                    output,
                    local_width: 4,
                    local_height: 32,
                    scale_numerator: 2,
                    scale_denominator: 1,
                    scale_generation: 5,
                })
                .collect(),
        }),
    );
    let mut allocations = Vec::new();
    for (index, output) in [OUTPUT, SECOND_OUTPUT].into_iter().enumerate() {
        let (transaction, ShellContentRecord::AllocationRequest(request)) = receive(stream) else {
            panic!("expected allocation request");
        };
        assert_eq!(request.output, output);
        let allocation = ContentAllocationId {
            id: 11 + index as u64,
            generation: 1,
        };
        allocations.push(allocation);
        send_tx(
            stream,
            transaction,
            ShellContentRecord::AllocationResult(ContentAllocationResult {
                grant: GRANT,
                allocation_request_id: request.allocation_request_id,
                status: 1,
                reason: ContentReason::None as u16,
                output,
                allocation,
                parent: ContentAllocationId::default(),
                scale_generation: 5,
                logical: ContentLogicalRect {
                    x: 0,
                    y: 0,
                    width: 4,
                    height: 24,
                },
                pixel: ContentPixelRect {
                    x: 0,
                    y: 0,
                    width: 8,
                    height: 48,
                },
                scale_numerator: 2,
                scale_denominator: 1,
                allowed_reservation_extent: 48,
                margins: ContentMargins::default(),
                acknowledged_anchor: ContentPixelRect::default(),
            }),
        );
    }
}

fn serve_one(
    stream: UnixStream,
    done: std::sync::mpsc::Receiver<()>,
    render_started: std::sync::mpsc::Receiver<()>,
    render_release: std::sync::mpsc::Sender<()>,
    activation_done: std::sync::mpsc::Sender<()>,
) {
    let expected = SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER
        | SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE
        | SOPHIA_SHELL_CAPABILITY_CONTENT_DISCRETE_INPUT
        | SOPHIA_SHELL_CAPABILITY_VIEW_INDICATORS
        | SOPHIA_SHELL_CAPABILITY_INDICATOR_ACTIVATION
        | sophia_shell_client::IMAGE_CAPABILITY_OWNED_RING;
    let mut stream = Peer::new(stream, expected);
    stream.indicators(
        TransactionId::from_raw(3),
        ShellIndicatorSnapshot {
            connection_epoch: GRANT.connection_epoch,
            generation: 6,
            active_output: Some(OutputId::from_raw(OUTPUT.id)),
            statuses: Vec::new(),
            indicators: vec![ShellIndicator {
                output: OutputId::from_raw(OUTPUT.id),
                indicator: 14,
                action: 15,
                slot: 0,
                state_bits: POLICY_INDICATOR_STATE_ACTIVE,
                label: "one".into(),
            }],
        },
    );
    send(
        &mut stream,
        2,
        ShellContentRecord::OutputFacts(ContentOutputFacts {
            grant: GRANT,
            facts_generation: 4,
            outputs: vec![ContentOutputFactsEntry {
                output: OUTPUT,
                local_width: 4,
                local_height: 32,
                scale_numerator: 2,
                scale_denominator: 1,
                scale_generation: 5,
            }],
        }),
    );

    let (transaction, ShellContentRecord::AllocationRequest(request)) = receive(&mut stream) else {
        panic!("expected allocation request");
    };
    assert_eq!((request.desired_width, request.desired_height), (4, 24));
    let allocation = ContentAllocationId {
        id: 11,
        generation: 1,
    };
    send_tx(
        &mut stream,
        transaction,
        ShellContentRecord::AllocationResult(ContentAllocationResult {
            grant: GRANT,
            allocation_request_id: request.allocation_request_id,
            status: 1,
            reason: ContentReason::None as u16,
            output: OUTPUT,
            allocation,
            parent: ContentAllocationId::default(),
            scale_generation: 5,
            logical: ContentLogicalRect {
                x: 0,
                y: 0,
                width: 4,
                height: 24,
            },
            pixel: ContentPixelRect {
                x: 0,
                y: 0,
                width: 8,
                height: 48,
            },
            scale_numerator: 2,
            scale_denominator: 1,
            allowed_reservation_extent: 48,
            margins: ContentMargins::default(),
            acknowledged_anchor: ContentPixelRect::default(),
        }),
    );

    render_started.recv_timeout(Duration::from_secs(2)).unwrap();
    stream.indicators(
        TransactionId::from_raw(50),
        ShellIndicatorSnapshot {
            connection_epoch: GRANT.connection_epoch,
            generation: 7,
            active_output: Some(OutputId::from_raw(OUTPUT.id)),
            statuses: Vec::new(),
            indicators: vec![ShellIndicator {
                output: OutputId::from_raw(OUTPUT.id),
                indicator: 14,
                action: 15,
                slot: 0,
                state_bits: POLICY_INDICATOR_STATE_ACTIVE,
                label: "two".into(),
            }],
        },
    );
    render_release.send(()).unwrap();
    let first = serve_frame(&mut stream, OUTPUT, allocation, 1, 22, 31, 1);
    let second = serve_frame(&mut stream, OUTPUT, allocation, 2, 23, 32, 1);
    assert_ne!(first, second, "a live resource cannot be overwritten");
    let (retire_tx, ShellContentRecord::ResourceRetire(retire)) = receive(&mut stream) else {
        panic!("expected resource retirement after its successor presented");
    };
    assert_eq!(retire.resource, first);
    // Keep the old resource pinned while the successor's action completes.
    let action = ContentAction {
        grant: GRANT,
        output: OUTPUT,
        candidate_generation: 2,
        presentation_epoch: 32,
        interaction_generation: 1,
        allocation,
        target_id: 14,
        target_generation: 2,
        action_id: 15,
        event_id: 41,
        kind: 1,
        reason: 0,
    };
    send(&mut stream, 91, ShellContentRecord::Action(action.clone()));
    let (_, ShellContentRecord::ActionAck(ack)) = receive(&mut stream) else {
        panic!("expected content action acknowledgement");
    };
    assert_eq!((ack.event_id, ack.disposition), (41, 1));
    let Message::Activation(activation_tx, activation) = stream.receive() else {
        panic!("expected activation")
    };
    assert_eq!(
        activation.snapshot_generation, 7,
        "publication is not button generation2"
    );
    assert_eq!(
        (activation.event_id, activation.indicator, activation.action),
        (41, 14, 15)
    );
    stream.activation(
        activation_tx,
        ShellIndicatorActivationOutcome {
            connection_epoch: GRANT.connection_epoch,
            snapshot_generation: 7,
            event_id: 41,
            status: ShellIndicatorActivationStatus::Accepted,
            reason: 0,
        },
    );
    send(&mut stream, 92, ShellContentRecord::Action(action));
    let (_, ShellContentRecord::ActionAck(duplicate)) = receive(&mut stream) else {
        panic!("expected duplicate action rejection");
    };
    assert_eq!((duplicate.event_id, duplicate.disposition), (41, 2));
    stream.no_message();
    send_tx(
        &mut stream,
        retire_tx,
        ShellContentRecord::ResourceReleased(sophia_shell_protocol::ContentResourceReleased {
            grant: GRANT,
            resource: first,
            reason: ContentReason::None as u16,
        }),
    );
    activation_done.send(()).unwrap();
    done.recv_timeout(Duration::from_secs(2)).unwrap();
}

fn serve_frame(
    stream: &mut Peer,
    output: ContentOutputId,
    allocation: ContentAllocationId,
    expected_candidate: u64,
    permit_id: u64,
    presentation_epoch: u64,
    target_count: u32,
) -> ContentResourceId {
    // One sealed ISB offer, verified by the peer before it sent
    // Accepted + SourceReleased (Settled disposition 1).
    let image = receive_image(stream);
    assert_eq!(
        (image.width, image.height, image.declared_bytes),
        (8, 48, 1536)
    );
    let resource = ContentResourceId {
        id: image.resource,
        generation: image.resource_generation,
    };
    assert_eq!(
        resource,
        ContentResourceId {
            id: expected_candidate,
            generation: 1,
        },
        "new resource IDs must first appear in global grant order"
    );
    let chunk = present_frame(
        stream,
        output,
        allocation,
        expected_candidate,
        permit_id,
        presentation_epoch,
        target_count,
    );
    assert_eq!(chunk.surfaces[0].reservation_extent, 48);
    assert_eq!(chunk.placements[0].resource, resource);
    resource
}

fn present_frame(
    stream: &mut Peer,
    output: ContentOutputId,
    allocation: ContentAllocationId,
    expected_candidate: u64,
    permit_id: u64,
    presentation_epoch: u64,
    target_count: u32,
) -> ContentCandidateChunk {
    let (demand_tx, ShellContentRecord::FrameDemand(demand)) = receive(stream) else {
        panic!("expected frame demand");
    };
    assert_eq!(demand.output, output);
    assert_eq!(demand.allocation, allocation);
    send_tx(
        stream,
        demand_tx,
        ShellContentRecord::FramePermit(ContentFramePermit {
            grant: GRANT,
            output,
            demand_id: demand.demand_id,
            permit_id,
            state: 1,
            reason: ContentReason::None as u16,
            ttl_ms: 250,
            max_candidate_bytes: 8192,
        }),
    );
    let (candidate_tx, ShellContentRecord::CandidateBegin(candidate)) = receive(stream) else {
        panic!("expected candidate begin");
    };
    let (_, ShellContentRecord::CandidateChunk(chunk)) = receive(stream) else {
        panic!("expected candidate chunk");
    };
    let (_, ShellContentRecord::CandidateEnd(end)) = receive(stream) else {
        panic!("expected candidate end");
    };
    assert_eq!(candidate.candidate_generation, expected_candidate);
    assert_eq!(candidate.pacing_permit, permit_id);
    assert_eq!(candidate.target_count, target_count);
    assert_eq!(candidate.interaction_generation, 1);
    assert_eq!(chunk.targets.len(), target_count as usize);
    assert_eq!(end.candidate_generation, candidate.candidate_generation);
    for (kind, epoch) in [(1, 0), (2, presentation_epoch)] {
        send_tx(
            stream,
            candidate_tx,
            ShellContentRecord::CandidateOutcome(sophia_shell_protocol::ContentCandidateOutcome {
                grant: GRANT,
                candidate_generation: candidate.candidate_generation,
                output,
                kind,
                reason: ContentReason::None as u16,
                presentation_epoch: epoch,
                work_area_generation: 8 + expected_candidate,
                wm_commit_generation: 9 + expected_candidate,
            }),
        );
    }
    chunk
}

fn receive_image(stream: &mut Peer) -> sophia_shell_protocol::shell_files::ShellImageMetadata {
    let Message::Image(metadata, _) = stream.receive() else {
        panic!("expected sealed image offer")
    };
    metadata
}

fn send(stream: &mut Peer, transaction: u64, record: ShellContentRecord) {
    send_tx(stream, TransactionId::from_raw(transaction), record);
}

fn send_tx(stream: &mut Peer, transaction: TransactionId, record: ShellContentRecord) {
    stream.content(transaction, record);
}

fn receive(stream: &mut Peer) -> (TransactionId, ShellContentRecord) {
    let Message::Content(tx, record) = stream.receive() else {
        panic!("expected content record")
    };
    (tx, *record)
}
