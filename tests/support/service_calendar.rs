//! The real CPU worker and SDK ring, driven by a scripted 9P Session.
use super::*;
use lom::render::RendererWorker;
use sophia_shell_protocol::{ContentAllocationRequest, ContentResourceReleased};

const PANEL: ContentAllocationId = ContentAllocationId {
    id: 11,
    generation: 2,
};
const POPUP: ContentAllocationId = ContentAllocationId {
    id: 12,
    generation: 3,
};

#[test]
fn calendar_navigates_presented_months_and_consumes_outside_dismissal() {
    session(|peer, panel| {
        let (tx, request) = open(peer, &panel, 41);
        let popup = allocation(request, POPUP);
        send_tx(
            peer,
            tx,
            ShellContentRecord::AllocationResult(popup.clone()),
        );
        let (current, pixels) = present(peer, 2, true);
        retire(peer, panel);

        action(peer, &current, Some(1), 42, 1);
        let (previous, previous_pixels) = present(peer, 3, true);
        assert!(
            pixels != previous_pixels,
            "previous month must repaint the calendar"
        );
        retire(peer, current.clone());

        // A dismissal without a target still needs the exact presented epoch.
        action(peer, &current, None, 43, 2);
        action(peer, &previous, Some(2), 44, 1);
        let (restored, restored_pixels) = present(peer, 4, true);
        assert!(
            pixels == restored_pixels,
            "next must return to the initial month"
        );
        retire(peer, previous);

        let closed = dismiss_outside(peer, restored.clone(), popup, 45);
        action(peer, &restored, Some(3), 46, 2);
        open(peer, &closed, 47);
    });
}

#[test]
fn calendar_timeout_and_forced_invalidation_leave_only_the_panel() {
    session(|peer, panel| {
        let (tx, first) = open(peer, &panel, 41);
        finish_allocation(peer, tx, &first, 2, ContentReason::Timeout);
        let (tx, request) = open(peer, &panel, 42);
        let popup = allocation(request, POPUP);
        send_tx(
            peer,
            tx,
            ShellContentRecord::AllocationResult(popup.clone()),
        );
        let (visible, _) = present(peer, 2, true);
        retire(peer, panel);
        // Session can enforce withdrawal even when the notification never fit.
        invalidate(peer, popup);
        let (closed, _) = present(peer, 3, false);
        retire(peer, visible.clone());
        action(peer, &visible, Some(1), 43, 2);
        open(peer, &closed, 44);
    });
}

fn dismiss_outside(
    peer: &mut Peer,
    visible: ContentCandidateChunk,
    popup: ContentAllocationResult,
    event: u64,
) -> ContentCandidateChunk {
    action(peer, &visible, None, event, 1);
    let (closed, _) = present(peer, visible.candidate_generation + 1, false);
    invalidate(peer, popup);
    retire(peer, visible);
    closed
}

fn invalidate(peer: &mut Peer, popup: ContentAllocationResult) {
    send(
        peer,
        196,
        ShellContentRecord::AllocationResult(ContentAllocationResult {
            allocation_request_id: 0,
            status: 4,
            reason: ContentReason::AllocationLost as u16,
            ..popup
        }),
    );
}

#[test]
fn calendar_can_retry_after_refusal_and_release_after_explicit_close() {
    session(|peer, panel| {
        let (tx, request) = open(peer, &panel, 41);
        finish_allocation(peer, tx, &request, 2, ContentReason::Budget);
        let (tx, retry) = open(peer, &panel, 42);
        assert_ne!(retry.allocation_request_id, request.allocation_request_id);
        send_tx(
            peer,
            tx,
            ShellContentRecord::AllocationResult(allocation(retry, POPUP)),
        );
        let (visible, _) = present(peer, 2, true);
        retire(peer, panel);
        action(peer, &visible, Some(3), 43, 1);
        let (closed, _) = present(peer, 3, false);
        retire(peer, visible);
        let (tx, ShellContentRecord::AllocationRequest(release)) = receive(peer) else {
            panic!("expected calendar release");
        };
        assert_eq!(
            (release.operation, release.role, release.prior),
            (3, 2, POPUP)
        );
        finish_allocation(peer, tx, &release, 3, ContentReason::None);
        open(peer, &closed, 44);
    });
}

fn finish_allocation(
    peer: &mut Peer,
    tx: TransactionId,
    request: &ContentAllocationRequest,
    status: u16,
    reason: ContentReason,
) {
    send_tx(
        peer,
        tx,
        ShellContentRecord::AllocationResult(ContentAllocationResult {
            grant: GRANT,
            output: OUTPUT,
            allocation_request_id: request.allocation_request_id,
            status,
            reason: reason as u16,
            allocation: request.prior,
            parent: request.parent,
            scale_generation: 0,
            logical: ContentLogicalRect::default(),
            pixel: ContentPixelRect::default(),
            scale_numerator: 0,
            scale_denominator: 0,
            allowed_reservation_extent: 0,
            margins: ContentMargins::default(),
            acknowledged_anchor: ContentPixelRect::default(),
        }),
    );
}

fn session(run: impl FnOnce(&mut Peer, ContentCandidateChunk) + Send + 'static) {
    run_session(10, RendererWorker::start_cpu().unwrap(), |peer| {
        let (panel, _) = present(peer, 1, false);
        run(peer, panel);
    });
}

fn run_session(
    revision: u16,
    renderer: impl ContentRenderer,
    run: impl FnOnce(&mut Peer) + Send + 'static,
) {
    drive_session(revision, renderer, move |peer, _| run(peer)).unwrap();
}

#[test]
fn losing_the_parent_ends_the_visible_calendar_binding() {
    let result = drive_session(10, RendererWorker::start_cpu().unwrap(), |peer, parent| {
        let (panel, _) = present(peer, 1, false);
        let (tx, request) = open(peer, &panel, 41);
        send_tx(
            peer,
            tx,
            ShellContentRecord::AllocationResult(allocation(request, POPUP)),
        );
        let _ = present(peer, 2, true);
        retire(peer, panel);
        invalidate(peer, parent);
    });
    assert_eq!(result.unwrap_err(), "panel allocation invalidated");
}

fn drive_session(
    revision: u16,
    renderer: impl ContentRenderer,
    run: impl FnOnce(&mut Peer, ContentAllocationResult) + Send + 'static,
) -> Result<(), String> {
    let path = std::env::temp_dir().join(format!(
        "lom-calendar-{}-{}.sock",
        std::process::id(),
        SOCKET_ID.fetch_add(1, Ordering::Relaxed)
    ));
    let listener = UnixListener::bind(&path).unwrap();
    let caps = SOPHIA_SHELL_CAPABILITY_DESCRIPTOR_SWITCHER
        | SOPHIA_SHELL_CAPABILITY_CONTENT_SURFACE
        | SOPHIA_SHELL_CAPABILITY_CONTENT_DISCRETE_INPUT
        | SOPHIA_SHELL_CAPABILITY_VIEW_INDICATORS
        | SOPHIA_SHELL_CAPABILITY_INDICATOR_ACTIVATION
        | sophia_shell_client::IMAGE_CAPABILITY_OWNED_RING
        | if revision == 13 {
            sophia_shell_protocol::shell_files::SHELL_FRAME_CAPABILITY
        } else {
            0
        };
    let server = std::thread::spawn(move || {
        let mut peer = Peer::new(listener.accept().unwrap().0, caps);
        send(
            &mut peer,
            2,
            ShellContentRecord::OutputFacts(ContentOutputFacts {
                grant: GRANT,
                facts_generation: 4,
                outputs: vec![ContentOutputFactsEntry {
                    output: OUTPUT,
                    local_width: 640,
                    local_height: 480,
                    scale_numerator: 5,
                    scale_denominator: 4,
                    scale_generation: 5,
                }],
            }),
        );
        let (tx, ShellContentRecord::AllocationRequest(request)) = receive(&mut peer) else {
            panic!("expected panel request");
        };
        assert_eq!(request.role, 1);
        let parent = allocation(request, PANEL);
        send_tx(
            &mut peer,
            tx,
            ShellContentRecord::AllocationResult(parent.clone()),
        );
        run(&mut peer, parent);
        peer.no_message();
        peer
    });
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
    std::fs::remove_file(&path).unwrap();
    let (mut config, theme) =
        parse_shell_config(include_str!("../../examples/minimal/shell.kdl")).unwrap();
    use lom::config::ModuleKind;
    config
        .modules
        .retain(|module| matches!(module.kind, ModuleKind::Clock | ModuleKind::Workspaces));
    // Keep wall-clock seconds out of the frame count and pixel comparisons.
    let clock = config
        .modules
        .iter_mut()
        .find(|m| m.kind == ModuleKind::Clock)
        .unwrap();
    clock.format = "Clock".into();
    clock.format_popup = "Calendar".into();
    let mut service = ShellService::new(
        connection,
        config,
        theme,
        48,
        renderer,
        path.parent().unwrap().to_path_buf(),
    )
    .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut result = Ok(());
    while result.is_ok() && !server.is_finished() {
        assert!(
            std::time::Instant::now() < deadline,
            "calendar service stalled"
        );
        result = service.step().map(|_| ());
        std::thread::yield_now();
    }
    drop(server.join().unwrap());
    result
}

fn allocation(
    request: ContentAllocationRequest,
    allocation: ContentAllocationId,
) -> ContentAllocationResult {
    let width = request.desired_width;
    let height = request.desired_height;
    let (x, y) = if allocation == PANEL {
        (0, 0)
    } else {
        (300, 29)
    };
    ContentAllocationResult {
        grant: GRANT,
        allocation_request_id: request.allocation_request_id,
        status: 1,
        reason: 0,
        output: OUTPUT,
        allocation,
        parent: request.parent,
        scale_generation: 5,
        logical: ContentLogicalRect {
            x,
            y,
            width,
            height,
        },
        pixel: ContentPixelRect {
            x: x * 5 / 4,
            y: y * 5 / 4,
            width: width * 5 / 4,
            height: height * 5 / 4,
        },
        scale_numerator: 5,
        scale_denominator: 4,
        allowed_reservation_extent: if allocation == PANEL { 48 } else { 0 },
        margins: request.margins,
        acknowledged_anchor: request.anchor_parent_rect,
    }
}

fn present(peer: &mut Peer, generation: u64, open: bool) -> (ContentCandidateChunk, Vec<u8>) {
    let mut resources = Vec::new();
    let mut pixels = Vec::new();
    for (allocation, width, height) in [(PANEL, 800, 30), (POPUP, 425, 350)]
        .into_iter()
        .take(if open { 2 } else { 1 })
    {
        let Message::Image(image, bytes) = peer.receive() else {
            panic!("expected ring upload for {allocation:?}");
        };
        assert_eq!(
            (image.allocation_id, image.width, image.height),
            (allocation.id, width, height)
        );
        resources.push(ContentResourceId {
            id: image.resource,
            generation: image.resource_generation,
        });
        if allocation == POPUP {
            pixels = bytes;
        }
    }
    let chunk = present_frame(
        peer,
        OUTPUT,
        PANEL,
        generation,
        generation + 20,
        generation + 30,
        if open { 4 } else { 1 },
    );
    assert_eq!(chunk.surfaces.len(), resources.len());
    assert_eq!(chunk.placements.len(), resources.len());
    for (index, placement) in chunk.placements.iter().enumerate() {
        assert_eq!(placement.surface_index as usize, index);
        assert_eq!(placement.resource, resources[index]);
        assert_eq!(
            (placement.destination_x_px, placement.destination_y_px),
            (0, 0)
        );
    }
    assert_eq!(chunk.surfaces[0].reservation_extent, 30);
    assert_eq!(chunk.surfaces[0].allocation, PANEL);
    assert_eq!(chunk.targets[0].surface_index, 0);
    if open {
        let popup = &chunk.surfaces[1];
        assert_eq!(popup.allocation, POPUP);
        assert_eq!(
            (
                popup.role,
                popup.parent_surface_index,
                popup.reservation_extent
            ),
            (2, 0, 0)
        );
        assert_eq!(popup.anchor_parent_rect, chunk.targets[0].bounds_px);
        for button in &chunk.targets[1..] {
            assert_eq!(button.surface_index, 1);
            assert_ne!(button.target_generation, 0);
        }
    }
    (chunk, pixels)
}

fn retire(peer: &mut Peer, old: ContentCandidateChunk) {
    let mut resources = old.placements;
    while !resources.is_empty() {
        let (tx, ShellContentRecord::ResourceRetire(retire)) = receive(peer) else {
            panic!("expected retirement after replacement");
        };
        let index = resources
            .iter()
            .position(|p| p.resource == retire.resource)
            .unwrap();
        resources.swap_remove(index);
        send_tx(
            peer,
            tx,
            ShellContentRecord::ResourceReleased(ContentResourceReleased {
                grant: GRANT,
                resource: retire.resource,
                reason: 0,
            }),
        );
    }
}

fn open(
    peer: &mut Peer,
    panel: &ContentCandidateChunk,
    event: u64,
) -> (TransactionId, ContentAllocationRequest) {
    let clock = send_action(peer, panel, Some(0), event);
    // The SDK may prioritize the ACK over the allocation submission.
    let mut first = receive(peer);
    let mut second = receive(peer);
    if matches!(first.1, ShellContentRecord::AllocationRequest(_)) {
        std::mem::swap(&mut first, &mut second);
    }
    check_ack(first.1, clock, 1);
    let (tx, ShellContentRecord::AllocationRequest(request)) = second else {
        panic!("expected calendar allocation");
    };
    assert_eq!(
        (request.grant, request.output, request.parent),
        (GRANT, OUTPUT, PANEL)
    );
    assert_eq!((request.operation, request.role), (1, 2));
    assert_eq!(
        request.margins,
        ContentMargins {
            top: 5,
            bottom: 5,
            left: 5,
            right: 5
        }
    );
    assert_eq!((request.desired_width, request.desired_height), (340, 280));
    assert_eq!(
        request.parent_presentation_epoch,
        panel.candidate_generation + 30
    );
    assert_eq!(request.anchor_parent_rect, panel.targets[0].bounds_px);
    (tx, request)
}

fn action(
    peer: &mut Peer,
    frame: &ContentCandidateChunk,
    button: Option<usize>,
    event_id: u64,
    disposition: u16,
) {
    let action = send_action(peer, frame, button, event_id);
    check_ack(receive(peer).1, action, disposition);
}

fn send_action(
    peer: &mut Peer,
    frame: &ContentCandidateChunk,
    button: Option<usize>,
    event_id: u64,
) -> ContentAction {
    let target = button.map(|i| &frame.targets[i]);
    let action = ContentAction {
        grant: GRANT,
        output: OUTPUT,
        candidate_generation: frame.candidate_generation,
        presentation_epoch: frame.candidate_generation + 30,
        interaction_generation: 1,
        allocation: if button == Some(0) { PANEL } else { POPUP },
        target_id: target.map_or(0, |t| t.target_id),
        target_generation: target.map_or(0, |t| t.target_generation),
        action_id: target.map_or(0, |t| t.action_id),
        event_id,
        kind: if target.is_some() { 1 } else { 2 },
        reason: 0,
    };
    send(
        peer,
        event_id + 50,
        ShellContentRecord::Action(action.clone()),
    );
    action
}

fn check_ack(record: ShellContentRecord, action: ContentAction, disposition: u16) {
    let ShellContentRecord::ActionAck(ack) = record else {
        panic!("expected local action acknowledgement");
    };
    assert_eq!(
        (ack.event_id, ack.disposition),
        (action.event_id, disposition)
    );
    assert_eq!(ack.candidate_generation, action.candidate_generation);
    assert_eq!(ack.presentation_epoch, action.presentation_epoch);
    assert_eq!(ack.allocation, action.allocation);
    assert_eq!(
        (ack.target_id, ack.target_generation, ack.action_id),
        (action.target_id, action.target_generation, action.action_id)
    );
}

#[cfg(feature = "experimental-frame-transactions")]
mod sft {
    use super::*;
    use lom::service::RenderIdentity;
    use sophia_shell_client::OwnedRingSlotFill;
    use sophia_shell_protocol::{ContentCandidateOutcome, shell_files::ShellFrameRecord};

    // A full-panel CPU worker can open SFT on its first frame.
    struct FullPanel(RendererWorker);

    impl ContentRenderer for FullPanel {
        fn uses_ring_fill(&self) -> bool {
            true
        }

        fn submit(
            &mut self,
            _: RenderIdentity,
            _: Model,
            _: u32,
            _: u32,
            _: f64,
        ) -> Result<(), String> {
            panic!("expected direct ring fill");
        }

        fn submit_fill(
            &mut self,
            id: RenderIdentity,
            model: Model,
            width: u32,
            height: u32,
            scale: f64,
            fill: OwnedRingSlotFill,
        ) -> Result<(), (String, OwnedRingSlotFill)> {
            self.0.submit_fill(id, model, width, height, scale, fill)
        }

        fn poll(&mut self) -> Result<Option<RenderedContent>, String> {
            self.0.poll()
        }
    }

    fn frame(peer: &Peer) -> ShellFrameRecord {
        let Message::Frame(record) = peer.receive() else {
            panic!("expected frame transaction");
        };
        *record
    }

    #[test]
    fn calendar_drains_the_frame_stream_and_keeps_the_binding_on_ordinary_candidates() {
        exercise_fallback(FullPanel(RendererWorker::start_cpu().unwrap()));
    }

    // Exercise the same owned-ring conversion as GPU readback with device-free pixels.
    struct Readback(Option<RenderedContent>);

    impl ContentRenderer for Readback {
        fn submit(
            &mut self,
            _: RenderIdentity,
            model: Model,
            width: u32,
            height: u32,
            scale: f64,
        ) -> Result<(), String> {
            use imaging_vello_cpu::VelloCpuRenderer;
            use masonry::imaging::render::ImageRenderer;
            let popup = model.popout.is_some();
            let mut ui = lom::ui::PreviewDriver::new(model, width, height, scale, popup)?;
            let (mut scene, targets) = ui.scene_and_targets();
            let image = VelloCpuRenderer::new(width as u16, height as u16)
                .render_source(&mut scene.scene, width, height)
                .unwrap();
            self.0 = Some(RenderedContent {
                pixels: ContentPixels::from_rgba8(width, height, image.data)?.into(),
                targets,
            });
            Ok(())
        }
        fn poll(&mut self) -> Result<Option<RenderedContent>, String> {
            Ok(self.0.take())
        }
    }

    #[test]
    fn calendar_uses_the_popout_allocation_for_readback_after_drain() {
        exercise_fallback(Readback(None));
    }

    fn exercise_fallback(renderer: impl ContentRenderer) {
        run_session(13, renderer, |peer| {
            let ShellFrameRecord::Open { transaction, key } = frame(peer) else {
                panic!("expected stream open");
            };
            assert_eq!((key.output, key.allocation), (OUTPUT, PANEL));
            peer.frame(ShellFrameRecord::Opened {
                transaction,
                key,
                ttl_millis: 250,
            });
            let image = receive_image(peer);
            let ShellFrameRecord::Commit(commit) = frame(peer) else {
                panic!("expected initial panel commit");
            };
            assert_eq!(commit.candidate.pacing_permit, key.stream_id);
            let [_, ShellContentRecord::CandidateChunk(panel), _] = commit.candidate.parts() else {
                unreachable!();
            };
            assert_eq!(panel.placements[0].resource.id, image.resource);
            assert_eq!(panel.targets.len(), 1);
            for (kind, presentation_epoch, credit_expires_msec) in [(1, 0, 0), (2, 31, 250)] {
                peer.frame(ShellFrameRecord::Outcome {
                    transaction: commit.transaction,
                    stream_id: key.stream_id,
                    allocation: PANEL,
                    facts_generation: key.facts_generation,
                    credit_expires_msec,
                    outcome: ContentCandidateOutcome {
                        grant: GRANT,
                        output: OUTPUT,
                        candidate_generation: 1,
                        kind,
                        reason: 0,
                        presentation_epoch,
                        work_area_generation: 9,
                        wm_commit_generation: 10,
                    },
                });
            }

            let (tx, request) = open(peer, &panel, 41);
            let popup = allocation(request, POPUP);
            send_tx(
                peer,
                tx,
                ShellContentRecord::AllocationResult(popup.clone()),
            );
            let ShellFrameRecord::Close {
                transaction,
                key: closing,
            } = frame(peer)
            else {
                panic!("calendar must drain before uploading either image");
            };
            assert_eq!(closing, key);
            peer.no_message();
            peer.frame(ShellFrameRecord::Closed {
                transaction,
                key,
                reason: ContentReason::Stale as u16,
            });

            let (visible, _) = present(peer, 2, true);
            retire(peer, panel);
            let closed = dismiss_outside(peer, visible, popup, 42);

            // One new panel image and one retirement would fit a fresh stream.
            peer.indicators(
                TransactionId::from_raw(197),
                ShellIndicatorSnapshot {
                    connection_epoch: GRANT.connection_epoch,
                    generation: 6,
                    active_output: Some(OutputId::from_raw(OUTPUT.id)),
                    statuses: Vec::new(),
                    indicators: vec![ShellIndicator {
                        output: OutputId::from_raw(OUTPUT.id),
                        indicator: 14,
                        action: 0,
                        slot: 0,
                        state_bits: POLICY_INDICATOR_STATE_ACTIVE,
                        label: "one".into(),
                    }],
                },
            );
            present(peer, 4, false);
            retire(peer, closed);
        });
    }
}
