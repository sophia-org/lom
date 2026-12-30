//! Real file/ring transport, production CPU worker and independently composed
//! peer resources. This is not a native compositor or scanout test.
use super::*;
use crate::service::tests::{
    files_peer::{Message, Peer},
    files_wire,
};
use crate::{
    config::parse_shell_config,
    model::{Workspace, WorkspaceSnapshot},
    render::RendererWorker,
    ui::PreviewDriver,
};
use sophia_shell_client::{IMAGE_CAPABILITY_OWNED_RING, ShellClientOptions};
use sophia_shell_protocol::*;
use std::{
    collections::BTreeMap,
    os::unix::net::UnixListener,
    sync::{atomic::AtomicU64, mpsc},
};

pub(super) const GRANT: ContentGrant = ContentGrant {
    connection_epoch: files_wire::EPOCH,
    content_grant_epoch: 9,
};
const OUTPUT: ContentOutputId = ContentOutputId {
    id: 2,
    generation: 3,
};
static NEXT: AtomicU64 = AtomicU64::new(1);

pub(crate) struct Worker {
    real: RendererWorker,
    pub(in crate::service) regions: bool,
    partial: bool,
    pub(in crate::service) partial_completions: usize,
    pub(in crate::service) fault_at: Option<usize>,
}

impl ContentRenderer for Worker {
    fn submit(
        &mut self,
        identity: RenderIdentity,
        model: Model,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Result<(), String> {
        self.real.submit(identity, model, width, height, scale)
    }
    fn uses_ring_fill(&self) -> bool {
        self.real.uses_ring_fill()
    }
    fn supports_regions(&self) -> bool {
        self.regions
    }
    fn submit_fill(
        &mut self,
        id: RenderIdentity,
        model: Model,
        w: u32,
        h: u32,
        scale: f64,
        fill: sophia_shell_client::OwnedRingSlotFill,
    ) -> Result<(), (String, sophia_shell_client::OwnedRingSlotFill)> {
        self.partial = false;
        self.real.submit_fill(id, model, w, h, scale, fill)
    }
    fn submit_region(
        &mut self,
        id: RenderIdentity,
        model: Model,
        geometry: (u32, u32, f64),
        region: ContentPixelRect,
        fill: sophia_shell_client::OwnedRingSlotFill,
    ) -> Result<(), (String, sophia_shell_client::OwnedRingSlotFill)> {
        self.partial = (region.width, region.height) != (geometry.0, geometry.1);
        self.real.submit_region(id, model, geometry, region, fill)
    }
    fn clear_completion_wake(&mut self) -> Result<(), String> {
        self.real.clear_completion_wake()
    }
    fn poll(&mut self) -> Result<Option<RenderedContent>, String> {
        let Some(mut content) = self.real.poll()? else {
            return Ok(None);
        };
        if self.partial {
            self.partial_completions += 1;
            if self.fault_at == Some(self.partial_completions) {
                let RenderImage::RingFill { fill, opaque, .. } = &mut content.pixels else {
                    unreachable!()
                };
                fill.pixels_mut().unwrap()[..4].fill(0);
                *opaque = false;
            }
        }
        Ok(Some(content))
    }
}

#[derive(Debug)]
pub(in crate::service) struct Frame {
    #[cfg(feature = "experimental-frame-transactions")]
    pub(in crate::service) stream: bool,
    pub(in crate::service) generation: u64,
    pub(in crate::service) pixels: Vec<u8>,
    pub(in crate::service) resources: Vec<(u64, u64)>,
    pub(in crate::service) upload_bytes: usize,
    pub(in crate::service) uploads: usize,
}

pub(in crate::service) enum Control {
    CancelNext,
    /// Cancel the next frame, but not before `false`.
    #[cfg(feature = "experimental-frame-transactions")]
    HoldCancel(bool),
    #[cfg(feature = "experimental-frame-transactions")]
    FrameAction(bool),
    #[cfg(feature = "experimental-frame-transactions")]
    RefuseNextFrame {
        expired: bool,
    },
    HoldSlots(bool),
    HoldResources(bool),
    Barrier(mpsc::Sender<()>),
    #[cfg(feature = "diagnostic-cpu-reference")]
    Indicators(u64),
    #[cfg(feature = "diagnostic-cpu-reference")]
    Action(ContentAction),
    Stop,
}

pub(in crate::service) struct Session {
    #[cfg(feature = "experimental-frame-transactions")]
    pub(in crate::service) action_acks: mpsc::Receiver<ContentActionAck>,
    pub(in crate::service) service: ShellService<Worker>,
    pub(in crate::service) commands: mpsc::Sender<Control>,
    frames: mpsc::Receiver<Frame>,
    server: Option<std::thread::JoinHandle<()>>,
    path: PathBuf,
    width: u32,
    height: u32,
}

fn server(
    listener: UnixListener,
    width: u32,
    height: u32,
    controls: mpsc::Receiver<Control>,
    frames: mpsc::Sender<Frame>,
    revision: u16,
    action_acks: mpsc::Sender<ContentActionAck>,
) {
    let caps = SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE
        | SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER
        | SOPHIA_SHELL_CAPABILITY_VIEW_INDICATORS
        | SOPHIA_SHELL_CAPABILITY_CONTENT_DISCRETE_INPUT
        | IMAGE_CAPABILITY_OWNED_RING
        | if revision == 13 {
            shell_files::SHELL_FRAME_CAPABILITY
        } else {
            0
        };
    let peer = Peer::new(listener.accept().unwrap().0, caps);
    peer.content(
        TransactionId::from_raw(2),
        ShellContentRecord::OutputFacts(ContentOutputFacts {
            grant: GRANT,
            facts_generation: 4,
            outputs: vec![ContentOutputFactsEntry {
                output: OUTPUT,
                local_width: width,
                local_height: height,
                scale_numerator: 1,
                scale_denominator: 1,
                scale_generation: 5,
            }],
        }),
    );
    let Message::Content(tx, request) = peer.receive() else {
        panic!("allocation")
    };
    let ShellContentRecord::AllocationRequest(request) = *request else {
        panic!("allocation request")
    };
    peer.content(
        tx,
        ShellContentRecord::AllocationResult(ContentAllocationResult {
            grant: GRANT,
            allocation_request_id: request.allocation_request_id,
            status: 1,
            reason: 0,
            output: OUTPUT,
            allocation: ContentAllocationId {
                id: 11,
                generation: 1,
            },
            parent: ContentAllocationId::default(),
            scale_generation: 5,
            logical: ContentLogicalRect {
                x: 0,
                y: 0,
                width,
                height,
            },
            pixel: full_rect(width, height),
            scale_numerator: 1,
            scale_denominator: 1,
            allowed_reservation_extent: width.min(height),
            margins: ContentMargins::default(),
            acknowledged_anchor: ContentPixelRect::default(),
        }),
    );
    let mut accepted = BTreeMap::new();
    let mut high_water = BTreeMap::new();
    let mut greatest = 0;
    let mut current = Vec::new();
    let mut held: Vec<(TransactionId, ContentResourceId)> = Vec::new();
    let mut hold_resources = false;
    let mut begin = None;
    let mut placements = Vec::new();
    let mut uploaded = (0, 0);
    let mut cancel_next = false;
    #[cfg(feature = "experimental-frame-transactions")]
    let (mut hold_cancel, mut held_cancel) = (false, None);
    #[cfg(feature = "experimental-frame-transactions")]
    let mut stream = super::frames::Script::default();
    let mut parts = std::collections::VecDeque::new();
    loop {
        for control in controls.try_iter() {
            match control {
                Control::CancelNext => cancel_next = true,
                #[cfg(feature = "experimental-frame-transactions")]
                Control::HoldCancel(true) => {
                    cancel_next = true;
                    hold_cancel = true;
                }
                // Keep the image. Only an explicit retire may release it.
                #[cfg(feature = "experimental-frame-transactions")]
                Control::HoldCancel(false) => {
                    hold_cancel = false;
                    let (tx, outcome) = held_cancel.take().expect("held commit");
                    stream.cancel(&peer, tx, outcome);
                }
                #[cfg(feature = "experimental-frame-transactions")]
                Control::FrameAction(before) => stream.action_before = Some(before),
                #[cfg(feature = "experimental-frame-transactions")]
                Control::RefuseNextFrame { expired } => peer.refuse_next_frame(expired),
                Control::Stop => return,
                Control::Barrier(done) => {
                    peer.synchronize();
                    done.send(()).unwrap();
                }
                Control::HoldSlots(hold) => peer.hold_slot_releases(hold),
                #[cfg(feature = "diagnostic-cpu-reference")]
                Control::Indicators(generation) => peer.indicators(
                    TransactionId::from_raw(90 + generation),
                    ShellIndicatorSnapshot {
                        connection_epoch: GRANT.connection_epoch,
                        generation,
                        active_output: Some(OutputId::from_raw(OUTPUT.id)),
                        statuses: Vec::new(),
                        indicators: vec![ShellIndicator {
                            output: OutputId::from_raw(OUTPUT.id),
                            indicator: 77,
                            action: 78,
                            slot: 1,
                            state_bits: 1,
                            label: "live replacement".into(),
                        }],
                    },
                ),
                #[cfg(feature = "diagnostic-cpu-reference")]
                Control::Action(action) => peer.content(
                    TransactionId::from_raw(101),
                    ShellContentRecord::Action(action),
                ),
                Control::HoldResources(hold) => {
                    hold_resources = hold;
                    if !hold {
                        for (tx, resource) in held.drain(..) {
                            accepted.remove(&(resource.id, resource.generation));
                            peer.content(
                                tx,
                                ShellContentRecord::ResourceReleased(ContentResourceReleased {
                                    grant: GRANT,
                                    resource,
                                    reason: 0,
                                }),
                            );
                        }
                    }
                }
            }
        }
        let message = if let Some((tx, record)) = parts.pop_front() {
            Message::Content(tx, Box::new(record))
        } else if let Some(message) = peer.try_receive(Duration::from_millis(1)) {
            message
        } else {
            continue;
        };
        let (tx, record) = match message {
            #[cfg(feature = "experimental-frame-transactions")]
            Message::RefusedImage(offer, expired) => {
                // Sophia records a generation only when it admits the image.
                let key = (offer.resource, offer.resource_generation);
                assert_next_identity(key, &high_water, greatest);
                if expired {
                    stream.expire();
                }
                continue;
            }
            #[cfg(feature = "experimental-frame-transactions")]
            Message::Frame(record) => {
                stream.receive(&peer, *record, &mut parts);
                continue;
            }
            Message::Image(metadata, pixels) => {
                let key = (metadata.resource, metadata.resource_generation);
                assert!(!accepted.contains_key(&key));
                record_identity(key, &mut high_water, &mut greatest);
                uploaded.0 += 1;
                uploaded.1 += pixels.len();
                accepted.insert(key, (metadata.width, metadata.height, pixels));
                assert!(accepted.len() <= RESOURCE_SLOTS);
                continue;
            }
            Message::Content(tx, record) => (tx, *record),
            Message::Activation(tx, activation) => {
                peer.activation(
                    tx,
                    ShellIndicatorActivationOutcome {
                        connection_epoch: GRANT.connection_epoch,
                        snapshot_generation: activation.snapshot_generation,
                        event_id: activation.event_id,
                        status: ShellIndicatorActivationStatus::Accepted,
                        reason: 0,
                    },
                );
                continue;
            }
        };
        match record {
            ShellContentRecord::ActionAck(ack) => action_acks.send(ack).unwrap(),
            ShellContentRecord::FrameDemand(demand) => peer.content(
                tx,
                ShellContentRecord::FramePermit(ContentFramePermit {
                    grant: GRANT,
                    output: OUTPUT,
                    demand_id: demand.demand_id,
                    permit_id: demand.demand_id + 20,
                    state: 1,
                    reason: 0,
                    ttl_ms: 250,
                    max_candidate_bytes: 8192,
                }),
            ),
            ShellContentRecord::CandidateBegin(row) => {
                assert!(begin.is_none());
                begin = Some((tx, row));
                placements.clear();
            }
            ShellContentRecord::CandidateChunk(row) => placements.extend(row.placements),
            ShellContentRecord::CandidateEnd(end) => {
                let (tx, begin) = begin.take().unwrap();
                assert_eq!(begin.candidate_generation, end.candidate_generation);
                assert_eq!(begin.placement_count, placements.len() as u32);
                assert_eq!(end.placement_count, begin.placement_count);
                if std::mem::take(&mut cancel_next) {
                    let outcome = ContentCandidateOutcome {
                        grant: GRANT,
                        candidate_generation: begin.candidate_generation,
                        output: OUTPUT,
                        kind: 3,
                        reason: ContentReason::Cancelled as u16,
                        presentation_epoch: 0,
                        work_area_generation: 0,
                        wm_commit_generation: 0,
                    };
                    uploaded = (0, 0);
                    #[cfg(feature = "experimental-frame-transactions")]
                    if stream.pending() {
                        if hold_cancel {
                            held_cancel = Some((tx, outcome));
                            continue;
                        }
                        stream.cancel(&peer, tx, outcome);
                        for placement in &placements {
                            let resource = placement.resource;
                            let key = (resource.id, resource.generation);
                            if !current.contains(&key) {
                                assert!(accepted.remove(&key).is_some());
                                peer.content(
                                    tx,
                                    ShellContentRecord::ResourceReleased(ContentResourceReleased {
                                        grant: GRANT,
                                        resource,
                                        reason: 0,
                                    }),
                                );
                            }
                        }
                        continue;
                    }
                    peer.content(tx, ShellContentRecord::CandidateOutcome(outcome));
                    continue;
                }
                let mut pixels = vec![0xa5; (width * height * 4) as usize];
                let mut coverage = vec![0u8; (width * height) as usize];
                current.clear();
                for placement in &placements {
                    let key = (placement.resource.id, placement.resource.generation);
                    current.push(key);
                    let (w, h, bytes) = accepted
                        .get(&key)
                        .expect("placement requires accepted bytes");
                    let (x, y) = (
                        placement.destination_x_px as u32,
                        placement.destination_y_px as u32,
                    );
                    assert!(x + w <= width && y + h <= height);
                    for row in 0..*h {
                        let src = (row * w * 4) as usize;
                        let dst = ((y + row) * width + x) as usize;
                        pixels[dst * 4..dst * 4 + *w as usize * 4]
                            .copy_from_slice(&bytes[src..src + *w as usize * 4]);
                        for n in &mut coverage[dst..dst + *w as usize] {
                            *n += 1;
                        }
                    }
                }
                assert!(
                    coverage.iter().all(|n| *n == 1),
                    "whole-panel coverage without overlaps"
                );
                frames
                    .send(Frame {
                        #[cfg(feature = "experimental-frame-transactions")]
                        stream: stream.pending(),
                        generation: begin.candidate_generation,
                        pixels,
                        resources: current.clone(),
                        uploads: uploaded.0,
                        upload_bytes: uploaded.1,
                    })
                    .unwrap();
                uploaded = (0, 0);
                let outcome = ContentCandidateOutcome {
                    grant: GRANT,
                    candidate_generation: begin.candidate_generation,
                    output: OUTPUT,
                    kind: 2,
                    reason: 0,
                    presentation_epoch: begin.candidate_generation + 30,
                    work_area_generation: begin.candidate_generation + 8,
                    wm_commit_generation: begin.candidate_generation + 9,
                };
                #[cfg(feature = "experimental-frame-transactions")]
                if stream.present(&peer, tx, outcome.clone(), &mut parts) {
                    continue;
                }
                peer.content(tx, ShellContentRecord::CandidateOutcome(outcome));
            }
            ShellContentRecord::ResourceRetire(row) => {
                let key = (row.resource.id, row.resource.generation);
                assert!(
                    !current.contains(&key),
                    "retire only after excluding Presented"
                );
                assert!(accepted.contains_key(&key));
                assert!(
                    !held
                        .iter()
                        .any(|(_, r): &(_, ContentResourceId)| r == &row.resource),
                    "duplicate retire"
                );
                if hold_resources {
                    held.push((tx, row.resource));
                } else {
                    accepted.remove(&key);
                    peer.content(
                        tx,
                        ShellContentRecord::ResourceReleased(ContentResourceReleased {
                            grant: GRANT,
                            resource: row.resource,
                            reason: 0,
                        }),
                    );
                }
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}

fn record_identity(key: (u64, u64), high_water: &mut BTreeMap<u64, u64>, greatest: &mut u64) {
    assert_next_identity(key, high_water, *greatest);
    high_water.insert(key.0, key.1);
    *greatest = key.0.max(*greatest);
    assert!(*greatest <= RESOURCE_SLOTS as u64, "identity leak");
}

pub(super) fn assert_next_identity(
    (id, generation): (u64, u64),
    high_water: &BTreeMap<u64, u64>,
    greatest: u64,
) {
    let admitted = high_water.get(&id).copied();
    assert!(
        admitted.is_some() || id > greatest,
        "new resource id {id} must exceed the highest admitted id {greatest}"
    );
    assert_eq!(
        generation,
        admitted.unwrap_or(0) + 1,
        "resource {id} must follow its last admitted generation"
    );
}

impl Session {
    pub(in crate::service) fn control(&self, command: Control) {
        let (send, receive) = mpsc::channel();
        self.commands.send(command).unwrap();
        self.commands.send(Control::Barrier(send)).unwrap();
        receive.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    pub(in crate::service) fn new(height: u32) -> Self {
        Self::geometry(1920, height, Position::Top)
    }

    pub(in crate::service) fn geometry(width: u32, height: u32, position: Position) -> Self {
        Self::with_renderer(
            width,
            height,
            position,
            RendererWorker::start_cpu().unwrap(),
        )
    }

    fn with_renderer(width: u32, height: u32, position: Position, real: RendererWorker) -> Self {
        Self::with_revision(width, height, position, real, 10)
    }

    #[cfg(feature = "experimental-frame-transactions")]
    pub(in crate::service) fn sft(height: u32) -> Self {
        Self::with_revision(
            1920,
            height,
            Position::Top,
            RendererWorker::start_cpu().unwrap(),
            13,
        )
    }

    pub(super) fn with_revision(
        width: u32,
        height: u32,
        position: Position,
        real: RendererWorker,
        revision: u16,
    ) -> Self {
        Self::with_server(
            (width, height, position),
            real,
            revision,
            move |listener, controls, frames, acks| {
                server(listener, width, height, controls, frames, revision, acks);
            },
        )
    }

    pub(super) fn with_server(
        (width, height, position): (u32, u32, Position),
        real: RendererWorker,
        revision: u16,
        serve: impl FnOnce(
            UnixListener,
            mpsc::Receiver<Control>,
            mpsc::Sender<Frame>,
            mpsc::Sender<ContentActionAck>,
        ) + Send
        + 'static,
    ) -> Self {
        let path = std::env::temp_dir().join(format!(
            "lom-regions-{}-{}.sock",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let listener = UnixListener::bind(&path).unwrap();
        let (commands, controls) = mpsc::channel();
        let (send, frames) = mpsc::channel();
        let (ack_send, _action_acks) = mpsc::channel();
        let server = std::thread::spawn(move || serve(listener, controls, send, ack_send));
        let caps = SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE
            | SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER
            | SOPHIA_SHELL_CAPABILITY_VIEW_INDICATORS
            | SOPHIA_SHELL_CAPABILITY_CONTENT_DISCRETE_INPUT
            | IMAGE_CAPABILITY_OWNED_RING
            | if revision == 13 {
                shell_files::SHELL_FRAME_CAPABILITY
            } else {
                0
            };
        let connection = ShellConnection::connect_files(
            &path,
            ShellClientOptions {
                minimum_revision: revision,
                maximum_revision: revision,
                required_capabilities: caps,
                handshake_timeout: Duration::from_secs(2),
            },
        )
        .unwrap();
        let position = match position {
            Position::Top => "top",
            Position::Bottom => "bottom",
            Position::Left => "left",
            Position::Right => "right",
        };
        let extent = width.min(height);
        let source=include_str!("../fixtures/redraw/static24.kdl").replace("height 24",&format!("height {extent}"))
            .replace("position \"top\"", &format!("position \"{position}\""))
            .replace("    start {","    center { clock \"minutes\" { format \"%H:%M\"; }; }\n    end { clock \"clock\" { format \"%H:%M:%S\"; }; }\n    start {");
        let (config, theme) = parse_shell_config(&source).unwrap();
        let renderer = Worker {
            real,
            regions: true,
            partial: false,
            partial_completions: 0,
            fault_at: None,
        };
        let mut service = ShellService::new(
            connection,
            config,
            theme,
            extent,
            renderer,
            path.parent().unwrap().into(),
        )
        .unwrap();
        let now = DateTime::<Utc>::UNIX_EPOCH.fixed_offset();
        service.observed_clock = Some(now);
        service.last_second = 0;
        let model = &mut service.panels[0].model;
        model.time = now;
        model.epoch = files_wire::EPOCH;
        model.workspaces = WorkspaceSnapshot {
            epoch: files_wire::EPOCH,
            generation: 1,
            active_output: Some(OUTPUT.id),
            entries: (1..=9)
                .map(|id| Workspace {
                    id,
                    output: OUTPUT.id,
                    name: id.to_string(),
                    active: id == 1,
                    visible: false,
                    urgent: false,
                    action: Some(id + 10),
                })
                .collect(),
        };
        Self {
            #[cfg(feature = "experimental-frame-transactions")]
            action_acks: _action_acks,
            service,
            commands,
            frames,
            server: Some(server),
            path,
            width,
            height,
        }
    }

    pub(in crate::service) fn set(&mut self, seconds: i64, active: u64) -> Model {
        let now = DateTime::<Utc>::UNIX_EPOCH.fixed_offset() + chrono::Duration::seconds(seconds);
        self.service.observed_clock = Some(now);
        let panel = &mut self.service.panels[0];
        panel.model.time = now;
        panel.model.workspaces.generation += 1;
        for entry in &mut panel.model.workspaces.entries {
            entry.active = entry.id == active;
        }
        panel.dirty = true;
        panel.interaction_dirty = true;
        panel.model.clone()
    }

    pub(in crate::service) fn until(&mut self, ready: impl Fn(&ShellService<Worker>) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready(&self.service) {
            assert!(Instant::now() < deadline, "region service stalled");
            self.service.step().unwrap();
            std::thread::yield_now();
        }
    }

    pub(in crate::service) fn frame(&mut self, expected: &Model) -> Frame {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            assert!(Instant::now() < deadline, "region presentation stalled");
            if self.service.step().unwrap() > 0 {
                break;
            }
            std::thread::yield_now();
        }
        self.received_frame(expected)
    }

    fn received_frame(&mut self, expected: &Model) -> Frame {
        let frame = self.frames.recv_timeout(Duration::from_secs(1)).unwrap();
        let presented = self.service.panels[0].presented.as_ref().unwrap();
        assert_eq!(frame.generation, presented.candidate_generation);
        assert_eq!(&presented.model, expected);
        let mut scene = PreviewDriver::new(expected.clone(), self.width, self.height, 1.0, false)
            .unwrap()
            .scene();
        use masonry::imaging::render::ImageRenderer;
        let image = imaging_vello_cpu::VelloCpuRenderer::new(1, 1)
            .render_source(&mut scene.scene, self.width, self.height)
            .unwrap();
        let full = crate::protocol::ContentPixels::from_rgba8(self.width, self.height, image.data)
            .unwrap();
        assert_eq!(
            frame.pixels,
            full.bytes(),
            "peer composite versus full resolved update model"
        );
        frame
    }
}

#[cfg(feature = "diagnostic-cpu-reference")]
pub(crate) fn region_record_session_for_tests(
    worker: RendererWorker,
    run: impl FnOnce(&mut ShellService<Worker>, fn(&ShellService<Worker>) -> bool),
) {
    let mut session = Session::with_renderer(1920, 24, Position::Top, worker);
    run(&mut session.service, |service| {
        service.panels[0].presented.is_some()
    });
    let model = session.service.panels[0]
        .presented
        .as_ref()
        .unwrap()
        .model
        .clone();
    let frame = session.received_frame(&model);
    assert_eq!(
        (frame.generation, frame.uploads, frame.upload_bytes),
        (1, 1, 184320)
    );
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.commands.send(Control::Stop);
        if let Some(server) = self.server.take() {
            let result = server.join();
            if !std::thread::panicking() {
                result.unwrap();
            }
        }
        let _ = std::fs::remove_file(&self.path);
    }
}
