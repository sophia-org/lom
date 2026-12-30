use super::*;
use crate::config::parse_shell_config;
use chrono::{DateTime, Utc};

#[cfg(target_os = "linux")]
#[path = "redraw_attribution.rs"]
mod redraw_attribution;

pub(super) fn model() -> Model {
    let (config, theme) =
        parse_shell_config(include_str!("../../examples/minimal/shell.kdl")).unwrap();
    Model::new(config, theme, 1, DateTime::<Utc>::UNIX_EPOCH.fixed_offset())
}

#[test]
fn mailbox_allows_only_one_job_and_reports_one_completion() {
    let (requests, incoming) = mpsc::sync_channel(1);
    let (completed, completions) = mpsc::sync_channel(1);
    let mut worker = RendererWorker {
        wake: Arc::new(crate::wake::Wake::new().unwrap()),
        dma: false,
        cpu: false,
        regions: false,
        #[cfg(any(
            feature = "diagnostic-cpu-reference",
            feature = "experimental-panel-transfer"
        ))]
        copy: false,
        requests,
        completions,
        submitted_at: None,
        timeout: Duration::from_secs(1),
    };
    worker.submit(identity(), model(), 8, 48, 2.0).unwrap();
    assert!(worker.submit(identity(), model(), 8, 48, 2.0).is_err());
    let job = incoming.try_recv().unwrap();
    assert_eq!((job.width, job.height, job.scale), (8, 48, 2.0));
    completed
        .send(Ok(RenderedContent {
            pixels: (crate::protocol::ContentPixels::from_rgba8(8, 48, vec![0; 1536]).unwrap())
                .into(),
            targets: Vec::new(),
        }))
        .unwrap();
    assert!(worker.poll().unwrap().is_some());
    assert!(worker.poll().is_err());
}

#[test]
fn expired_worker_job_is_quarantined_instead_of_reused() {
    let (requests, _incoming) = mpsc::sync_channel(1);
    let (_completed, completions) = mpsc::sync_channel(1);
    let mut worker = RendererWorker {
        wake: Arc::new(crate::wake::Wake::new().unwrap()),
        dma: false,
        cpu: false,
        regions: false,
        #[cfg(any(
            feature = "diagnostic-cpu-reference",
            feature = "experimental-panel-transfer"
        ))]
        copy: false,
        requests,
        completions,
        submitted_at: Some(Instant::now()),
        timeout: Duration::ZERO,
    };
    assert!(worker.completion_fd().is_some());
    assert!(worker.completion_deadline().unwrap() <= Instant::now());
    assert!(worker.poll().unwrap_err().contains("remain quarantined"));
    assert!(worker.submit(identity(), model(), 8, 48, 2.0).is_err());
}

pub(super) fn identity() -> RenderIdentity {
    RenderIdentity {
        grant: sophia_shell_protocol::ContentGrant {
            connection_epoch: 1,
            content_grant_epoch: 2,
        },
        output: sophia_shell_protocol::ContentOutputId {
            id: 1,
            generation: 1,
        },
        allocation: sophia_shell_protocol::ContentAllocationId {
            id: 1,
            generation: 1,
        },
        scale_generation: 1,
    }
}

#[test]
fn retained_hosts_are_bounded_by_exact_allocation_and_grant_identity() {
    let mut hosts = RetainedHosts::default();
    let mut first = identity();
    let mut second = first;
    second.output.id = 2;
    second.allocation.id = 2;
    let job = |identity| RenderJob {
        identity,
        fill: None,
        region: None,
        model: model(),
        width: 800,
        height: 48,
        scale: 1.0,
    };
    hosts.scene(job(first)).unwrap();
    hosts.scene(job(second)).unwrap();
    let unchanged = hosts.hosts.keys().find(|key| key.2 == 2).copied().unwrap();
    for _ in 0..10 {
        hosts.scene(job(first)).unwrap();
    }
    assert_eq!(hosts.hosts.len(), 2);
    assert!(hosts.hosts.contains_key(&unchanged));
    let mut wrong_size = job(first);
    wrong_size.width += 1;
    assert!(hosts.scene(wrong_size).is_err());
    first.allocation.generation += 1;
    hosts.scene(job(first)).unwrap();
    assert_eq!(hosts.hosts.len(), 2);
    assert!(hosts.hosts.contains_key(&unchanged));
    first.grant.content_grant_epoch += 1;
    hosts.scene(job(first)).unwrap();
    assert_eq!(hosts.hosts.len(), 1);
    assert!(!hosts.hosts.contains_key(&unchanged));
}

#[test]
fn calendar_and_parent_keep_separate_layouts_until_parent_replacement() {
    use crate::update::Msg;

    let mut hosts = RetainedHosts::default();
    let panel = |identity| RenderJob {
        identity,
        fill: None,
        region: None,
        model: model(),
        width: 1920,
        height: 24,
        scale: 1.0,
    };
    let mut parent = identity();
    let (_, buttons) = hosts.scene(panel(parent)).unwrap();
    let Msg::TogglePopout(clock) = buttons[0].message else {
        panic!("panel should expose the clock");
    };
    let mut wrong_role = panel(parent);
    wrong_role.model.popout = Some(clock);
    assert!(hosts.scene(wrong_role).is_err());
    let mut calendar = parent;
    calendar.allocation.id += 1;
    for generation in 1..=3 {
        calendar.allocation.generation = generation;
        let mut job = panel(calendar);
        job.model.popout = Some(clock);
        (job.width, job.height) = (340, 280);
        let (scene, controls) = hosts.scene(job).unwrap();
        assert_eq!((scene.width, scene.height), (340, 280));
        assert_eq!(controls.len(), 3);
        assert_eq!(controls[0].message, Msg::CalendarStep(clock, -1));
        assert_eq!(controls[1].message, Msg::CalendarStep(clock, 1));
        assert_eq!(controls[2].message, Msg::Dismiss(clock));
        assert_eq!(hosts.scene(panel(parent)).unwrap().1, buttons);
        assert_eq!(hosts.hosts.len(), 1);
        let output = hosts.hosts.values().next().unwrap();
        assert_eq!(output.calendar.as_ref().unwrap().identity, calendar);
        assert_eq!(output.panel.as_ref().unwrap().identity, parent);
    }
    parent.allocation.generation += 1;
    hosts.scene(panel(parent)).unwrap();
    assert!(hosts.hosts.values().next().unwrap().calendar.is_none());
}

#[test]
fn an_idle_worker_clears_late_wakes_and_reports_disconnect() {
    let (requests, _incoming) = mpsc::sync_channel(1);
    let (completed, completions) = mpsc::sync_channel(1);
    let mut worker = RendererWorker {
        wake: Arc::new(crate::wake::Wake::new().unwrap()),
        dma: false,
        cpu: false,
        regions: false,
        #[cfg(any(
            feature = "diagnostic-cpu-reference",
            feature = "experimental-panel-transfer"
        ))]
        copy: false,
        requests,
        completions,
        submitted_at: None,
        timeout: Duration::from_secs(1),
    };
    worker.wake.notify().unwrap();
    worker.clear_completion_wake().unwrap();
    let mut fds = [crate::wake::interest(worker.wake.as_fd(), libc::POLLIN)];
    assert!(!crate::wake::wait(&mut fds, Some(Duration::ZERO)).unwrap());
    drop(completed);
    worker.wake.notify().unwrap();
    assert!(
        worker
            .clear_completion_wake()
            .unwrap_err()
            .contains("stopped")
    );
}

#[test]
fn a_late_cpu_completion_is_refused_and_left_with_the_quarantined_worker() {
    let (requests, _incoming) = mpsc::sync_channel(1);
    let (completed, completions) = mpsc::sync_channel(1);
    let mut worker = RendererWorker {
        wake: Arc::new(crate::wake::Wake::new().unwrap()),
        dma: false,
        cpu: true,
        regions: false,
        #[cfg(any(
            feature = "diagnostic-cpu-reference",
            feature = "experimental-panel-transfer"
        ))]
        copy: false,
        requests,
        completions,
        submitted_at: Some(Instant::now()),
        timeout: Duration::ZERO,
    };
    completed
        .send(Ok(RenderedContent {
            pixels: (crate::protocol::ContentPixels::from_rgba8(8, 48, vec![0; 1536]).unwrap())
                .into(),
            targets: Vec::new(),
        }))
        .unwrap();
    assert!(
        worker
            .poll()
            .unwrap_err()
            .starts_with("CPU worker deadline expired")
    );
    // The queued result was not taken for commit.
    assert!(worker.completions.try_recv().is_ok());
}

#[test]
fn cpu_and_gpu_workers_refuse_each_others_submissions() {
    let (requests, incoming) = mpsc::sync_channel(1);
    let (_completed, completions) = mpsc::sync_channel(1);
    let mut worker = RendererWorker {
        wake: Arc::new(crate::wake::Wake::new().unwrap()),
        dma: false,
        cpu: true,
        regions: false,
        #[cfg(any(
            feature = "diagnostic-cpu-reference",
            feature = "experimental-panel-transfer"
        ))]
        copy: false,
        requests,
        completions,
        submitted_at: None,
        timeout: Duration::from_secs(1),
    };
    assert!(worker.uses_ring_fill());
    assert!(worker.submit(identity(), model(), 8, 48, 2.0).is_err());
    assert!(
        incoming.try_recv().is_err(),
        "no CPU job without a ring loan"
    );
    worker.cpu = false;
    assert!(!worker.uses_ring_fill());
}

#[cfg(target_os = "linux")]
const RING: sophia_shell_protocol::shell_files::RingIdentity =
    sophia_shell_protocol::shell_files::RingIdentity {
        connection_epoch: 7,
        content_grant_epoch: 3,
        channel_generation: 9,
        ring: 1,
        generation: 1,
    };

#[cfg(target_os = "linux")]
fn ring_event(
    kind: sophia_shell_protocol::shell_files::RingEventKind,
) -> sophia_shell_protocol::shell_files::RingEvent {
    sophia_shell_protocol::shell_files::RingEvent {
        kind,
        identity: RING,
        sequence: 5,
        offer_id: 0,
        slot: 0,
        slot_generation: 0,
        resource: 0,
        resource_generation: 0,
        reason: 0,
        changed_generation: false,
    }
}

#[cfg(target_os = "linux")]
/// A real one-slot SDK ring producer; its loans own the actual mapping.
fn ready_ring() -> sophia_image_producer::RingProducer {
    use sophia_shell_protocol::shell_files::RingEventKind;
    let mut producer = sophia_image_producer::RingProducer::new(
        sophia_image_producer::RingProducerConfig {
            identity: RING,
            slots: 1,
            capacity: 0,
            max_resource_bytes: 8 * 48 * 4,
            transfer_timeout_ms: 2000,
        },
        0,
    )
    .unwrap();
    assert!(producer.registration().is_some());
    producer
        .ring_event(ring_event(RingEventKind::RingAdmitted), 1)
        .unwrap();
    assert!(producer.source_packet().is_some());
    producer.source_sent().unwrap();
    producer
        .ring_event(ring_event(RingEventKind::RingReady), 2)
        .unwrap();
    assert!(producer.ready());
    producer
}

#[cfg(target_os = "linux")]
fn ring_upload() -> sophia_image_producer::RingUpload {
    sophia_image_producer::RingUpload {
        resource: 11,
        resource_generation: 1,
        allocation: 21,
        allocation_generation: 1,
        output: 31,
        output_generation: 1,
        topology_generation: 41,
        width: 8,
        height: 48,
    }
}

#[cfg(target_os = "linux")]
/// Wait on the real completion eventfd, clearing before each poll as the
/// service does.
fn completion(worker: &mut RendererWorker) -> Result<RenderedContent, String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let mut fds = [crate::wake::interest(worker.wake.as_fd(), libc::POLLIN)];
        crate::wake::wait(
            &mut fds,
            Some(deadline.saturating_duration_since(Instant::now())),
        )?;
        worker.clear_completion_wake()?;
        if let Some(content) = worker.poll()? {
            return Ok(content);
        }
        assert!(Instant::now() < deadline, "CPU worker never completed");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_real_cpu_worker_fills_the_owned_loan_with_the_same_renderer_bytes() {
    use masonry::imaging::render::ImageRenderer;
    let mut producer = ready_ring();
    let fill = producer.acquire_owned_slot(8 * 48 * 4, 3).unwrap();
    let mut worker = RendererWorker::start_cpu().unwrap();
    worker.timeout = Duration::from_secs(30);
    worker
        .submit_fill(identity(), model(), 8, 48, 2.0, fill)
        .map_err(|(error, _)| error)
        .unwrap();
    let content = completion(&mut worker).unwrap();
    let RenderImage::RingFill {
        mut fill,
        identity: rendered,
        width,
        height,
        checksum,
        ..
    } = content.pixels
    else {
        panic!("CPU worker must return its ring loan");
    };
    assert_eq!((rendered, width, height), (identity(), 8, 48));
    let mut driver = PreviewDriver::new(model(), 8, 48, 2.0, false).unwrap();
    let mut scene = driver.scene();
    let image = VelloCpuRenderer::new(1, 1)
        .render_source(&mut scene.scene, 8, 48)
        .unwrap();
    let reference = crate::protocol::ContentPixels::from_rgba8(8, 48, image.data).unwrap();
    assert_eq!(fill.pixels_mut().unwrap(), reference.bytes());
    assert_eq!(checksum, None, "ordinary CPU jobs do not hash pixels");
    let (offer, _) = producer
        .commit_owned_slot(&mut fill, ring_upload(), 4)
        .unwrap();
    assert_eq!(offer, 1, "the owner commits the worker's exact payload");
    assert!(fill.pixels_mut().is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn a_region_job_keeps_full_layout_and_returns_the_exact_crop_loan() {
    use sophia_shell_protocol::ContentPixelRect;
    let mut producer = ready_ring();
    let mut worker = RendererWorker::start_cpu().unwrap();
    worker.timeout = Duration::from_secs(30);
    assert!(worker.supports_regions());
    let region = ContentPixelRect {
        x: 4,
        y: 0,
        width: 4,
        height: 48,
    };
    let fill = producer.acquire_owned_slot(4 * 48 * 4, 3).unwrap();
    worker
        .submit_region(identity(), model(), (12, 48, 1.0), region, fill)
        .map_err(|(error, _)| error)
        .unwrap();
    let content = completion(&mut worker).unwrap();
    let RenderImage::RingFill {
        mut fill,
        identity: rendered,
        width,
        height,
        region: returned,
        opaque,
        checksum,
    } = content.pixels
    else {
        panic!("region worker lost its loan");
    };
    assert_eq!(
        (rendered, width, height, returned),
        (identity(), 4, 48, Some(region))
    );
    assert!(opaque);
    assert_eq!(checksum, None);
    let mut driver = PreviewDriver::new(model(), 12, 48, 1.0, false).unwrap();
    let (mut scene, targets) = driver.scene_and_targets();
    assert_eq!(content.targets, targets);
    let mut full = vec![0; 12 * 48 * 4];
    crate::render::cpu::render_into(&mut VelloCpuRenderer::new(1, 1), &mut scene, &mut full)
        .unwrap();
    let crop: Vec<_> = full
        .chunks_exact(12 * 4)
        .flat_map(|row| row[4 * 4..8 * 4].iter().copied())
        .collect();
    assert_eq!(fill.pixels_mut().unwrap(), crop);
    producer.abort_owned_slot(&mut fill).unwrap();
    assert!(producer.ready());
    assert!(producer.offer(1).is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn a_failed_cpu_render_faults_its_loan_before_the_completion_wake() {
    let mut producer = ready_ring();
    // One pixel short of the job's geometry: the raster refuses it.
    let fill = producer.acquire_owned_slot(8 * 48 * 4 - 4, 3).unwrap();
    let mut worker = RendererWorker::start_cpu().unwrap();
    worker.timeout = Duration::from_secs(30);
    worker
        .submit_fill(identity(), model(), 8, 48, 2.0, fill)
        .map_err(|(error, _)| error)
        .unwrap();
    let error = completion(&mut worker).unwrap_err();
    assert!(error.contains("exactly width * height * 4"), "{error}");
    // The error was received after the wake; the loan dropped before both.
    assert!(producer.closed() && !producer.ready());
    assert!(producer.offer(1).is_none(), "nothing was published");
}

#[cfg(target_os = "linux")]
#[test]
fn a_late_queued_cpu_fill_is_refused_and_faults_only_when_quarantine_ends() {
    let mut producer = ready_ring();
    let fill = producer.acquire_owned_slot(8 * 48 * 4, 3).unwrap();
    let (requests, _incoming) = mpsc::sync_channel(1);
    let (completed, completions) = mpsc::sync_channel(1);
    let mut worker = RendererWorker {
        wake: Arc::new(crate::wake::Wake::new().unwrap()),
        dma: false,
        cpu: true,
        regions: false,
        #[cfg(any(
            feature = "diagnostic-cpu-reference",
            feature = "experimental-panel-transfer"
        ))]
        copy: false,
        requests,
        completions,
        submitted_at: Some(Instant::now()),
        timeout: Duration::ZERO,
    };
    completed
        .send(Ok(RenderedContent {
            pixels: RenderImage::RingFill {
                fill,
                identity: identity(),
                width: 8,
                height: 48,
                checksum: Some(0),
                region: None,
                opaque: false,
            },
            targets: Vec::new(),
        }))
        .unwrap();
    assert!(worker.poll().unwrap_err().contains("remain quarantined"));
    assert!(
        producer.ready(),
        "the queued loan is still live, not reclaimed"
    );
    drop(completed);
    drop(worker);
    assert!(
        producer.closed(),
        "ending quarantine drops and faults the loan"
    );
    assert!(producer.offer(1).is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn refused_cpu_submissions_return_the_real_loan_unspent() {
    let mut producer = ready_ring();
    let (requests, incoming) = mpsc::sync_channel(1);
    let (_completed, completions) = mpsc::sync_channel(1);
    let mut worker = RendererWorker {
        wake: Arc::new(crate::wake::Wake::new().unwrap()),
        dma: false,
        cpu: true,
        regions: false,
        #[cfg(any(
            feature = "diagnostic-cpu-reference",
            feature = "experimental-panel-transfer"
        ))]
        copy: false,
        requests,
        completions,
        submitted_at: Some(Instant::now()),
        timeout: Duration::from_secs(1),
    };
    let fill = producer.acquire_owned_slot(8 * 48 * 4, 3).unwrap();
    let (error, mut fill) = worker
        .submit_fill(identity(), model(), 8, 48, 2.0, fill)
        .unwrap_err();
    assert!(error.contains("already owns"), "{error}");
    producer.abort_owned_slot(&mut fill).unwrap();
    worker.submitted_at = None;
    drop(incoming);
    let fill = producer.acquire_owned_slot(8 * 48 * 4, 4).unwrap();
    let (error, mut fill) = worker
        .submit_fill(identity(), model(), 8, 48, 2.0, fill)
        .unwrap_err();
    assert!(error.contains("CPU worker stopped"), "{error}");
    let (offer, _) = producer
        .commit_owned_slot(&mut fill, ring_upload(), 5)
        .unwrap();
    assert_eq!(offer, 1, "refusals spent no offer ID");
}

#[cfg(target_os = "linux")]
/// The diagnostic copy arm returns the direct fill's bytes for the same job
/// as owned pixels for the slice upload, and returns a refused loan unspent.
#[cfg(feature = "diagnostic-cpu-reference")]
#[test]
fn the_copy_reference_worker_returns_the_direct_fill_bytes_and_refuses_loans() {
    let mut producer = ready_ring();
    let fill = producer.acquire_owned_slot(8 * 48 * 4, 3).unwrap();
    let mut direct = RendererWorker::start_cpu().unwrap();
    direct.timeout = Duration::from_secs(30);
    direct
        .submit_fill(identity(), model(), 8, 48, 2.0, fill)
        .map_err(|(error, _)| error)
        .unwrap();
    let RenderImage::RingFill { mut fill, .. } = completion(&mut direct).unwrap().pixels else {
        panic!("the direct arm returns its ring loan");
    };
    let stop = AtomicBool::new(false);
    let (wake, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
    let mut copy =
        RendererWorker::start_cpu_copy_reference_until_stopped(&stop, wake.as_fd()).unwrap();
    copy.timeout = Duration::from_secs(30);
    assert!(!copy.uses_ring_fill() && !copy.uses_dma_buf());
    copy.submit(identity(), model(), 8, 48, 2.0).unwrap();
    let RenderImage::Cpu(pixels) = completion(&mut copy).unwrap().pixels else {
        panic!("the copy arm returns owned pixels");
    };
    assert_eq!((pixels.width(), pixels.height()), (8, 48));
    assert_eq!(fill.pixels_mut().unwrap(), pixels.bytes());
    producer.abort_owned_slot(&mut fill).unwrap();

    let fill = producer.acquire_owned_slot(8 * 48 * 4, 4).unwrap();
    let (error, mut fill) = copy
        .submit_fill(identity(), model(), 8, 48, 2.0, fill)
        .unwrap_err();
    assert!(error.contains("copy reference does not fill"), "{error}");
    let (offer, _) = producer
        .commit_owned_slot(&mut fill, ring_upload(), 5)
        .unwrap();
    assert_eq!(offer, 1, "the refusal spent no offer ID");
}

#[test]
fn cold_backend_can_finish_after_one_job_budget_without_extending_frame_deadlines() {
    // Exercise the actual readiness wait without a GPU grant or any frame.
    let (worker, _) = RendererWorker::start_backend(false, false, None, || {
        std::thread::sleep(Duration::from_millis(2150));
        Ok((Backend::Cpu(VelloCpuRenderer::new(1, 1), false), None))
    })
    .unwrap();
    assert_eq!(worker.timeout, Duration::from_secs(2));
    assert!(worker.submitted_at.is_none());
}

#[test]
fn stalled_gpu_startup_is_bounded() {
    let (send, recv) = mpsc::channel::<()>();
    let result = RendererWorker::start_backend(false, false, None, move || {
        let _ = recv.recv_timeout(Duration::from_secs(10));
        Err("test backend released".into())
    });
    drop(send);
    assert!(matches!(result, Err(reason) if reason == "GPU worker startup timed out"));
}
