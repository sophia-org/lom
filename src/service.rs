//! Persistent, display-independent Sophia content lifecycle.

#[cfg(feature = "diagnostic-cpu-reference")]
mod cadence;
mod calendar;
mod custody;
mod image;
mod observations;
#[cfg(all(target_os = "linux", feature = "experimental-panel-sheet"))]
pub mod panel;
#[cfg(not(all(target_os = "linux", feature = "experimental-panel-sheet")))]
mod panel;
mod presentation;
mod regions;
mod ring_fill;
mod scene;
mod scheduler;
#[cfg(feature = "diagnostic-cpu-reference")]
pub(crate) mod sequence;
mod statistics;
mod system;
mod target_generations;
mod wait;
#[cfg(feature = "diagnostic-cpu-reference")]
pub(crate) use cadence::QUOTA as CADENCE_QUOTA;
#[cfg(all(test, feature = "diagnostic-cpu-reference", target_os = "linux"))]
pub(crate) use cadence::cpu_record_session_for_tests;
pub use image::RenderImage;
pub(crate) use image::pixel_checksum;
use presentation::PendingPresentation;
#[cfg(all(test, feature = "diagnostic-cpu-reference", target_os = "linux"))]
pub(crate) use regions::tests::session::region_record_session_for_tests;
use regions::{RESOURCE_SLOTS, RasterSet, UpdatePlan};
pub use statistics::WorkStatistics;
pub(crate) use system::SystemReader;

use crate::{
    config::{ModuleKind, PanelConfig, Position, Theme},
    model::{Model, Workspace, WorkspaceSnapshot},
    ui::ContentTargetLayout,
};
use chrono::{DateTime, FixedOffset, Utc};
use sophia_shell_client::{
    ContentActionDispatch, ContentLifecycle, ProducerRoleBounds, ShellConnection, ShellImageConfig,
};

/// Absolute CLOCK_MONOTONIC milliseconds, paired with an `Instant`
/// taken at the same moment for the image adapter's clock domain.
fn monotonic_ms() -> Result<u64, String> {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid out-pointer for the duration of the call.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) } != 0 {
        return Err("CLOCK_MONOTONIC unavailable".into());
    }
    let ms = (ts.tv_sec as u64)
        .checked_mul(1_000)
        .and_then(|ms| ms.checked_add((ts.tv_nsec / 1_000_000) as u64))
        .ok_or("CLOCK_MONOTONIC overflow")?;
    Ok(ms)
}
use sophia_shell_protocol::{
    ContentAction, ContentActionAck, ContentAllocationId, ContentAllocationRequest,
    ContentAllocationResult, ContentCandidateBegin, ContentCandidateChunk, ContentCandidateEnd,
    ContentFrameDemand, ContentFramePermit, ContentMargins, ContentOutputFacts,
    ContentOutputFactsEntry, ContentPixelRect, ContentPlacement, ContentReason, ContentResourceId,
    ContentResourceRetire, ContentSurface, ContentTarget, ShellContentRecord,
    ShellIndicatorActivation, ShellIndicatorActivationStatus, ShellIndicatorSnapshot,
    TransactionId,
};
use std::{
    collections::{BTreeSet, VecDeque},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime},
};

// Preserve the r6 indicator mapping from Sophia@2e569301's
// crates/sophia-protocol/src/packets/policy.rs. The standalone shell SDK carries
// state_bits but does not currently export names for these bits.
const INDICATOR_ACTIVE: u16 = 1;
const INDICATOR_URGENT: u16 = 2;
const INDICATOR_VISIBLE_ELSEWHERE: u16 = 8;

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);
const IDLE_POLL: Duration = Duration::from_millis(4);
const MAX_OBSERVATIONS_PER_TURN: usize = 64;
const MAX_PENDING_CONTENT: usize = 64;
const PANEL_ROLE: u16 = 1;
const CREATE_ALLOCATION: u16 = 1;
const RESOURCE_ACCEPTED: u16 = 2;
const PERMIT_GRANTED: u16 = 1;
const CANDIDATE_PRESENTED: u16 = 2;
const CANDIDATE_REJECTED: u16 = 3;

/// Pixels and action targets resolved by one immutable layout pass.
#[derive(Debug)]
pub struct RenderedContent {
    /// Complete panel image, retained until source custody settles.
    pub pixels: RenderImage,
    /// Workspace hit regions from the same Masonry layout.
    pub targets: Vec<ContentTargetLayout>,
}

/// Exact lifetime of one acknowledged allocation's retained UI host.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RenderIdentity {
    /// Admitted connection and content grant.
    pub grant: sophia_shell_protocol::ContentGrant,
    /// Logical output and its topology generation.
    pub output: sophia_shell_protocol::ContentOutputId,
    /// Engine-owned allocation and generation.
    pub allocation: ContentAllocationId,
    /// Scale identity from the acknowledged allocation.
    pub scale_generation: u64,
}

/// Produces one complete panel resource from passive application state.
pub trait ContentRenderer {
    /// Readable on completion or worker exit. None keeps bounded polling for jobs.
    fn completion_fd(&self) -> Option<std::os::fd::BorrowedFd<'_>> {
        None
    }
    /// Deadline at which the owner must poll an outstanding job even without I/O.
    fn completion_deadline(&self) -> Option<Instant> {
        None
    }
    /// Clear readiness before inspecting completion state; also check idle health.
    fn clear_completion_wake(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Whether this renderer supplies producer-completed DMA sources.
    fn uses_dma_buf(&self) -> bool {
        false
    }

    /// Queue exactly one render for the acknowledged physical allocation.
    fn submit(
        &mut self,
        identity: RenderIdentity,
        model: Model,
        width: u32,
        height: u32,
        scale: f64,
    ) -> Result<(), String>;

    /// Poll the sole in-flight render without blocking protocol ownership.
    fn poll(&mut self) -> Result<Option<RenderedContent>, String>;

    /// Whether renders are written into an owner-acquired ring loan, which
    /// completes as `RenderImage::RingFill` instead of through `submit`.
    fn uses_ring_fill(&self) -> bool {
        false
    }

    /// Whether this direct CPU renderer can fill physical sub-targets.
    fn supports_regions(&self) -> bool {
        false
    }

    /// Render a region while resolving the complete panel scene and targets.
    /// `geometry` is the full allocation's width, height and scale. A refusal
    /// returns the unpublished loan just like `submit_fill`.
    fn submit_region(
        &mut self,
        _identity: RenderIdentity,
        _model: Model,
        _geometry: (u32, u32, f64),
        _region: ContentPixelRect,
        fill: sophia_shell_client::OwnedRingSlotFill,
    ) -> Result<(), (String, sophia_shell_client::OwnedRingSlotFill)> {
        Err(("renderer does not fill regions".into(), fill))
    }

    /// Queue exactly one render into `fill`. A refusal returns the untouched
    /// loan so the owner can abort it without publishing or faulting the ring.
    fn submit_fill(
        &mut self,
        _identity: RenderIdentity,
        _model: Model,
        _width: u32,
        _height: u32,
        _scale: f64,
        fill: sophia_shell_client::OwnedRingSlotFill,
    ) -> Result<(), (String, sophia_shell_client::OwnedRingSlotFill)> {
        Err(("renderer does not fill ring slots".into(), fill))
    }
}

struct Panel {
    #[cfg(feature = "experimental-frame-transactions")]
    frame: presentation::FrameOutput,
    calendar: calendar::Calendar,
    target_generations: target_generations::TargetGenerations,
    output: ContentOutputFactsEntry,
    allocation: ContentAllocationResult,
    model: Model,
    dirty: bool,
    interaction_dirty: bool,
    retry_at: Option<Instant>,
    current: RasterSet,
    regions_disabled: bool,
    presented: Option<PresentedPanel>,
    resources: [ResourceSlot; RESOURCE_SLOTS],
}

#[derive(Clone, Debug)]
struct PresentedPanel {
    model: Model,
    /// What the popout was drawn from, when bar and popout are drawn apart.
    #[cfg(feature = "experimental-panel-pull")]
    popout: Option<Model>,
    candidate_generation: u64,
    presentation_epoch: u64,
    targets: Vec<ContentTargetLayout>,
    raster: RasterSummary,
}

#[derive(Clone, Copy, Debug)]
struct RasterSummary {
    width: u32,
    height: u32,
    bytes: usize,
    checksum: Option<u64>,
    opaque: bool,
}

#[derive(Clone, Copy)]
struct ResourceSlot {
    id: u64,
    generation: u64,
    bytes: u64,
    popout: bool,
    state: ResourceState,
    release_deadline: Option<Instant>,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum ResourceState {
    Free,
    Reserved,
    Staging,
    Accepted,
    Resident,
    Retiring,
}

/// One persistent, display-independent Sophia content client.
///
/// The owner serializes observations, uploads, pacing and retirement. The
/// supplied renderer owns toolkit/GPU policy and returns immutable wire pixels.
pub struct ShellService<R> {
    stop: Arc<AtomicBool>,
    stop_wake: Option<std::os::unix::net::UnixStream>,
    connection: ShellConnection,
    custody: custody::CustodyWatch,
    config: PanelConfig,
    theme: Theme,
    renderer: R,
    limits: sophia_shell_protocol::ContentLimits,
    facts: ContentOutputFacts,
    panels: Vec<Panel>,
    next_transaction: u64,
    next_demand: u64,
    next_candidate_generation: u64,
    next_resource: u64,
    last_second: u64,
    #[cfg(test)]
    observed_clock: Option<DateTime<FixedOffset>>,
    latest_indicators: Option<ShellIndicatorSnapshot>,
    system: Option<SystemReader>,
    pending_content: VecDeque<(TransactionId, ShellContentRecord)>,
    lifecycle: ContentLifecycle,
    rendering_revision: u64,
    rendering_model: Option<Model>,
    activation_high_water: u64,
    pending_activation_events: BTreeSet<u64>,
    presentations: Vec<PendingPresentation>,
    rendering_panel: Option<usize>,
    rendering_fill: Option<ring_fill::FillTarget>,
    rendering_update: Option<UpdatePlan>,
    next_panel: usize,
    progressed: bool,
    statistics: Option<WorkStatistics>,
    #[cfg(feature = "diagnostic-cpu-reference")]
    cadence: Option<cadence::Cadence>,
    #[cfg(feature = "diagnostic-cpu-reference")]
    sequence: Option<sequence::Sequence>,
}

impl<R: ContentRenderer> ShellService<R> {
    /// Establish the initial limits, output facts and panel allocations.
    pub fn new(
        connection: ShellConnection,
        config: PanelConfig,
        theme: Theme,
        allowance: u32,
        renderer: R,
        endpoint_dir: PathBuf,
    ) -> Result<Self, String> {
        Self::new_until_stopped(
            connection,
            config,
            theme,
            allowance,
            renderer,
            (Arc::new(AtomicBool::new(false)), None),
            endpoint_dir,
        )
    }

    pub(crate) fn new_until_stopped(
        mut connection: ShellConnection,
        config: PanelConfig,
        theme: Theme,
        allowance: u32,
        mut renderer: R,
        stop: (Arc<AtomicBool>, Option<std::os::unix::net::UnixStream>),
        endpoint_dir: PathBuf,
    ) -> Result<Self, String> {
        let (stop, stop_wake) = stop;
        if connection.welcome().selected_revision == 13
            && (!cfg!(feature = "experimental-frame-transactions") || renderer.uses_dma_buf())
        {
            return Err("SFT requires the experimental owned-ring producer".into());
        }
        let (_, ShellContentRecord::Limits(limits)) =
            receive_content(&mut connection, &stop, stop_wake.as_ref(), &mut renderer)?
        else {
            return Err("first content record was not ContentLimits".into());
        };
        limits
            .validate()
            .map_err(|error| format!("invalid content limits: {error:?}"))?;
        // The private CPU arm has exactly one channel. It never starts
        // the owned-ring adapter or makes a legacy offer.
        #[cfg(feature = "experimental-panel-transfer")]
        let trial = connection.is_panel_transfer();
        #[cfg(not(feature = "experimental-panel-transfer"))]
        let trial = false;
        // Pull binds its own source instead.
        if !trial && connection.welcome().selected_revision != 19 {
            let origin = Instant::now();
            let origin_ms = monotonic_ms()?;
            let image = ShellImageConfig {
                endpoint_dir: endpoint_dir.clone(),
                bounds: ProducerRoleBounds {
                    max_resource_bytes: limits.max_resource_bytes,
                    max_width: limits.max_width_px,
                    max_height: limits.max_height_px,
                    max_admitted_outputs: limits.max_outputs,
                    transfer_slots: limits.max_open_transfers,
                },
                transfer_timeout_ms: limits.transfer_timeout_ms,
                startup_deadline_ms: origin_ms + u64::from(limits.transfer_timeout_ms),
                formats_capacity: 4096,
                ring_slots: if connection.welcome().selected_revision == 13 {
                    2
                } else {
                    0
                },
                ring_capacity: 0,
                content_grant_epoch: limits.grant.content_grant_epoch,
            };
            if renderer.uses_dma_buf() {
                connection.enable_dma_image(image, origin, origin_ms)
            } else {
                connection.enable_image(image, origin, origin_ms)
            }
            .map_err(|error| format!("image channel is required: {error}"))?;
        }
        let (facts_transaction, ShellContentRecord::OutputFacts(facts)) =
            receive_content(&mut connection, &stop, stop_wake.as_ref(), &mut renderer)?
        else {
            return Err("ContentLimits was not followed by ContentOutputFacts".into());
        };
        if connection.welcome().selected_revision == 19
            && (facts.outputs.len() != 1
                || !renderer.uses_ring_fill()
                || renderer.supports_regions())
        {
            return Err("pull requires one output and full CPU fill".into());
        }
        if facts.outputs.is_empty() {
            return Err("content service published no outputs".into());
        }
        let pending_capacity = limits.max_pending_candidates_total as usize;
        let mut lifecycle = ContentLifecycle::new(limits.clone())
            .map_err(|error| format!("content lifecycle: {error:?}"))?;
        lifecycle
            .dispatch(
                facts_transaction,
                ShellContentRecord::OutputFacts(facts.clone()),
            )
            .map_err(|error| format!("initial output facts: {error:?}"))?;
        let mut service = Self {
            stop,
            stop_wake,
            connection,
            custody: Default::default(),
            config,
            theme,
            renderer,
            lifecycle,
            rendering_revision: 0,
            rendering_model: None,
            limits,
            facts,
            panels: Vec::new(),
            next_transaction: 1,
            next_demand: 1,
            next_candidate_generation: 1,
            next_resource: 1,
            last_second: unix_second(),
            #[cfg(test)]
            observed_clock: None,
            latest_indicators: None,
            system: None,
            pending_content: VecDeque::new(),
            activation_high_water: 0,
            pending_activation_events: BTreeSet::new(),
            presentations: Vec::with_capacity(pending_capacity),
            rendering_panel: None,
            rendering_fill: None,
            rendering_update: None,
            next_panel: 0,
            progressed: false,
            statistics: None,
            #[cfg(feature = "diagnostic-cpu-reference")]
            cadence: None,
            #[cfg(feature = "diagnostic-cpu-reference")]
            sequence: None,
        };
        // Queue the socket before the first allocation request. The owner
        // accepts it without waiting when it grants the last panel.
        #[cfg(feature = "experimental-panel-transfer")]
        let bytes = if trial {
            Some(
                crate::panel_stream::connect(&endpoint_dir.join("t533.sock"))
                    .map_err(|e| format!("private panel channel: {e}"))?,
            )
        } else {
            None
        };
        service.allocate_panels(allowance)?;
        #[cfg(feature = "experimental-panel-transfer")]
        if let Some(stream) = bytes {
            if !matches!(service.panels.len(), 1 | 2)
                || service.panels.len() != service.facts.outputs.len()
                || service.renderer.uses_dma_buf()
                || service.renderer.uses_ring_fill()
                || service.renderer.supports_regions()
                || !matches!(service.config.position, Position::Top)
            {
                return Err("trial needs one or two top panels and whole CPU rasters".into());
            }
            service
                .connection
                .begin_panel_transfer(&service.limits, &service.facts, stream)
                .map_err(|e| format!("panel discovery: {e}"))?;
            crate::panel_evidence::record(format_args!(
                "event=start revision=16 source=vello_cpu transport=session_owned epoch={} outputs={}",
                service.connection.connection_epoch(),
                service.panels.len()
            ));
        }
        if matches!(service.connection.welcome().selected_revision, 13 | 19) {
            service
                .connection
                .set_automatic_event_delivery(false)
                .map_err(|e| format!("ordered SFT journal: {e}"))?;
        }
        Ok(service)
    }

    fn pull_mode(&self) -> bool {
        self.connection.welcome().selected_revision == 19
    }
    #[cfg(feature = "experimental-panel-pull")]
    pub(crate) fn bind_pull(
        &mut self,
        source: sophia_image_producer::ExclusivePanel,
    ) -> Result<(), String> {
        if !matches!(self.config.position, Position::Top) {
            return Err("pull requires position \"top\" in the panel configuration".into());
        }
        let a = &self.panels[0].allocation;
        if a.grant != self.limits.grant
            || a.output != self.panels[0].output.output
            || a.parent != ContentAllocationId::default()
            || a.pixel.width > self.limits.max_width_px
            || a.pixel.height > self.limits.max_height_px
            || u64::from(a.pixel.width) * u64::from(a.pixel.height)
                > self.limits.max_resource_bytes / 4
        {
            return Err("invalid pull allocation".into());
        }
        self.connection
            .bind_panel_source(
                source,
                a,
                self.facts.facts_generation,
                Instant::now() + RESPONSE_TIMEOUT,
            )
            .map_err(|e| format!("pull discovery: {e}"))
    }
    /// Make one bounded observation turn and, when dirty, present one complete
    /// replacement on every output. Returns the number of outputs presented.
    pub fn step(&mut self) -> Result<usize, String> {
        self.check_stop()?;
        if let Some(stats) = &mut self.statistics {
            stats.service_turns = stats.service_turns.saturating_add(1);
        }
        self.service_turn()
    }

    fn check_stop(&self) -> Result<(), String> {
        if self.stop.load(Ordering::Relaxed) {
            Err("shell stopping".into())
        } else {
            Ok(())
        }
    }

    fn transaction(&mut self) -> Result<TransactionId, String> {
        let value = self.next_transaction;
        self.next_transaction = value
            .checked_add(1)
            .ok_or("transaction identity exhausted")?;
        Ok(TransactionId::from_raw(value))
    }

    fn send(&mut self, record: ShellContentRecord) -> Result<(), String> {
        let transaction = self.transaction()?;
        self.enqueue_content(transaction, &record)
            .map_err(|error| format!("content send failed: {error}"))
    }

    fn allocate_panels(&mut self, allowance: u32) -> Result<(), String> {
        let outputs = self.facts.outputs.clone();
        for (index, output) in outputs.into_iter().enumerate() {
            self.check_stop()?;
            let request_id = u64::try_from(index + 1).map_err(|_| "too many outputs")?;
            self.send(panel::request(
                &self.config,
                self.limits.grant,
                &output,
                request_id,
            )?)?;
            let allocation = loop {
                let record = self.wait_record()?;
                if let ShellContentRecord::AllocationResult(result) = record
                    && result.allocation_request_id == request_id
                {
                    break result;
                }
            };
            panel::check(&self.config, &allocation, request_id, allowance)?;
            let mut model = panel::model(
                &self.config,
                &self.theme,
                output.output.id,
                self.latest_indicators.as_ref(),
            );
            if self.pull_mode() {
                model.popout_room = Some(calendar::room(
                    &self.limits,
                    &self.config,
                    &output,
                    &allocation,
                ));
            }
            self.panels.push(Panel {
                #[cfg(feature = "experimental-frame-transactions")]
                frame: Default::default(),
                calendar: Default::default(),
                target_generations: Default::default(),
                output,
                allocation,
                model,
                dirty: true,
                interaction_dirty: true,
                retry_at: None,
                current: RasterSet::default(),
                regions_disabled: false,
                presented: None,
                resources: [ResourceSlot {
                    id: 0,
                    generation: 1,
                    bytes: 0,
                    popout: false,
                    state: ResourceState::Free,
                    release_deadline: None,
                }; RESOURCE_SLOTS],
            });
        }
        Ok(())
    }

    fn live_model_inputs(&self) -> bool {
        #[cfg(feature = "diagnostic-cpu-reference")]
        if self.sequence.is_some()
            || self
                .cadence
                .as_ref()
                .is_some_and(|c| c.alternating.is_some())
        {
            return false;
        }
        true
    }

    fn can_open_calendar(&self) -> bool {
        #[cfg(feature = "experimental-panel-transfer")]
        if self.connection.is_panel_transfer() {
            return false;
        }
        true
    }

    fn handle_content_action(
        &mut self,
        action: ContentAction,
        eligible: bool,
    ) -> Result<(), String> {
        #[cfg(feature = "experimental-panel-pull")]
        crate::hover_trial::record(format_args!(
            "event=action event_id={} kind={}",
            action.event_id, action.kind
        ));
        let fresh = action.reason == ContentReason::None as u16
            && action.event_id > self.activation_high_water
            && action.grant == self.limits.grant;
        let calendar =
            fresh && self.can_open_calendar() && self.calendar_action(&action, eligible)?;
        #[cfg(feature = "experimental-panel-pull")]
        if calendar {
            crate::hover_trial::accepted(action.event_id);
        }
        let activation = if fresh && eligible && !calendar {
            self.panels.iter().find_map(|panel| {
                let presented = panel.presented.as_ref()?;
                panel::activation(
                    &action,
                    &panel.allocation,
                    &presented.model,
                    &presented.targets,
                    presented.candidate_generation,
                    presented.presentation_epoch,
                )
            })
        } else {
            None
        };
        let ack = panel::ack(&action, calendar || activation.is_some());
        if action.grant == self.limits.grant && action.event_id > self.activation_high_water {
            self.activation_high_water = action.event_id;
        }
        let ack_transaction = self.transaction()?;
        let activation_transaction = self.transaction()?;
        self.enqueue_action_response(
            ack_transaction,
            &ack,
            activation
                .as_ref()
                .map(|value| (activation_transaction, value)),
        )
        .map_err(|error| format!("action response admission: {error}"))?;
        if activation.is_some() {
            self.pending_activation_events.insert(action.event_id);
        } else if eligible {
            self.lifecycle.finish_action(action.event_id);
        }
        Ok(())
    }

    fn wait_record(&mut self) -> Result<ShellContentRecord, String> {
        let deadline = Instant::now() + RESPONSE_TIMEOUT;
        loop {
            self.check_stop()?;
            self.observe()?;
            if let Some((_, record)) = self.pending_content.pop_front() {
                return Ok(record);
            }
            if Instant::now() >= deadline {
                return Err("shell content response timed out".into());
            }
            self.renderer.clear_completion_wake()?;
            use std::os::fd::AsFd;
            wait::connection_wait(
                &self.connection,
                self.stop_wake.as_ref().map(AsFd::as_fd),
                self.renderer.completion_fd(),
                None,
                Some(deadline.saturating_duration_since(Instant::now())),
            )?;
        }
    }
}

fn receive_content(
    connection: &mut ShellConnection,
    stop: &AtomicBool,
    stop_wake: Option<&std::os::unix::net::UnixStream>,
    renderer: &mut impl ContentRenderer,
) -> Result<(TransactionId, ShellContentRecord), String> {
    let deadline = Instant::now() + RESPONSE_TIMEOUT;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err("shell stopping".into());
        }
        renderer.clear_completion_wake()?;
        match connection.poll_content() {
            Ok(Some(record)) => return Ok(record),
            Ok(None) if Instant::now() < deadline => {
                use std::os::fd::AsFd;
                wait::connection_wait(
                    connection,
                    stop_wake.map(AsFd::as_fd),
                    renderer.completion_fd(),
                    None,
                    Some(deadline.saturating_duration_since(Instant::now())),
                )?;
            }
            Ok(None) => return Err("shell content response timed out".into()),
            Err(error) => return Err(format!("shell content receive failed: {error}")),
        }
    }
}

fn workspace_snapshot(snapshot: &ShellIndicatorSnapshot) -> WorkspaceSnapshot {
    WorkspaceSnapshot {
        epoch: snapshot.connection_epoch,
        generation: snapshot.generation,
        active_output: snapshot.active_output.map(|output| output.raw()),
        entries: snapshot
            .indicators
            .iter()
            .map(|entry| Workspace {
                id: entry.indicator,
                output: entry.output.raw(),
                name: entry.label.clone(),
                active: entry.state_bits & INDICATOR_ACTIVE != 0,
                visible: entry.state_bits & INDICATOR_VISIBLE_ELSEWHERE != 0,
                urgent: entry.state_bits & INDICATOR_URGENT != 0,
                action: (entry.action != 0).then_some(entry.action),
            })
            .collect(),
    }
}

fn observed_time() -> DateTime<FixedOffset> {
    #[cfg(feature = "experimental-panel-pull")]
    if let Some(fixed) = crate::hover_trial::fixed_time() {
        return fixed;
    }
    DateTime::<Utc>::from(SystemTime::now()).fixed_offset()
}

fn unix_second() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

fn edge(position: Position) -> u16 {
    match position {
        Position::Top => 1,
        Position::Right => 2,
        Position::Bottom => 3,
        Position::Left => 4,
    }
}

fn margins(values: [i32; 4]) -> Result<ContentMargins, String> {
    Ok(ContentMargins {
        top: i16::try_from(values[0]).map_err(|_| "top margin exceeds protocol range")?,
        right: i16::try_from(values[1]).map_err(|_| "right margin exceeds protocol range")?,
        bottom: i16::try_from(values[2]).map_err(|_| "bottom margin exceeds protocol range")?,
        left: i16::try_from(values[3]).map_err(|_| "left margin exceeds protocol range")?,
    })
}

// Needs the pixel connection, which only Linux has so far.
#[cfg(all(test, target_os = "linux"))]
#[path = "../tests/support/service_dma_handshake.rs"]
pub(crate) mod tests;

#[cfg(all(test, feature = "experimental-panel-pull"))]
#[path = "../tests/support/service_pull.rs"]
mod pull_tests;
