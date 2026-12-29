//! Shared panel allocation and live observation policy.
use super::*;

/// Request the configured edge and margins on one published output.
pub fn request(
    config: &PanelConfig,
    grant: sophia_shell_protocol::ContentGrant,
    output: &ContentOutputFactsEntry,
    request_id: u64,
) -> Result<ShellContentRecord, String> {
    let (desired_width, desired_height) = match config.position {
        Position::Top | Position::Bottom => (output.local_width, config.height),
        Position::Left | Position::Right => (config.height, output.local_height),
    };
    Ok(ShellContentRecord::AllocationRequest(
        ContentAllocationRequest {
            grant,
            output: output.output,
            allocation_request_id: request_id,
            operation: CREATE_ALLOCATION,
            role: PANEL_ROLE,
            edge: edge(config.position),
            prior: ContentAllocationId::default(),
            parent: ContentAllocationId::default(),
            parent_presentation_epoch: 0,
            anchor_parent_rect: ContentPixelRect::default(),
            desired_width,
            desired_height,
            margins: margins(config.margins)?,
        },
    ))
}

/// Check the acknowledged physical reservation against launch policy.
pub fn check(
    config: &PanelConfig,
    allocation: &ContentAllocationResult,
    request_id: u64,
    allowance: u32,
) -> Result<(), String> {
    if allocation.status != 1 || allocation.reason != ContentReason::None as u16 {
        return Err(format!(
            "panel allocation {request_id} was refused: {}",
            allocation.reason
        ));
    }
    let panel_extent = match config.position {
        Position::Top | Position::Bottom => allocation.pixel.height,
        Position::Left | Position::Right => allocation.pixel.width,
    };
    if panel_extent > allowance {
        return Err("acknowledged panel exceeds the admitted physical allowance".into());
    }
    if allocation.allowed_reservation_extent < panel_extent {
        return Err(
            "Engine acknowledged less reservation than the rendered panel thickness".into(),
        );
    }
    Ok(())
}

/// Build the same live model for either rendering path.
pub fn model(
    config: &PanelConfig,
    theme: &Theme,
    output: u64,
    snapshot: Option<&ShellIndicatorSnapshot>,
) -> Model {
    let mut model = Model::new(config.clone(), theme.clone(), output, observed_time());
    if let Some(snapshot) = snapshot {
        model.workspaces = workspace_snapshot(snapshot);
        model.epoch = snapshot.connection_epoch;
    }
    model
}

/// Apply an indicator snapshot, reporting pixel and interaction changes.
pub fn indicators(model: &mut Model, snapshot: &ShellIndicatorSnapshot) -> (bool, bool) {
    let mut next = model.clone();
    next.workspaces = workspace_snapshot(snapshot);
    next.epoch = next.workspaces.epoch;
    let changed = !crate::modules::same_panel_pixels(model, &next);
    let interaction = model.workspaces != next.workspaces;
    *model = next;
    (changed, interaction)
}

#[cfg(all(target_os = "linux", feature = "experimental-panel-sheet"))]
/// Update the live clock using the normal panel invalidation policy.
pub fn tick(model: &mut Model) -> bool {
    scheduler::observe_clock(model, observed_time())
}

/// Bind an input disposition to the exact observation.
pub fn ack(action: &ContentAction, accepted: bool) -> ContentActionAck {
    ContentActionAck {
        grant: action.grant,
        output: action.output,
        candidate_generation: action.candidate_generation,
        presentation_epoch: action.presentation_epoch,
        interaction_generation: action.interaction_generation,
        allocation: action.allocation,
        target_id: action.target_id,
        target_generation: action.target_generation,
        action_id: action.action_id,
        event_id: action.event_id,
        disposition: if accepted { 1 } else { 2 },
    }
}

#[cfg(all(target_os = "linux", feature = "experimental-panel-sheet"))]
pub use super::custody::CustodyWatch;

/// Resolve only an SDK-eligible invocation against the exact displayed model.
pub fn activation(
    action: &ContentAction,
    allocation: &ContentAllocationResult,
    model: &Model,
    targets: &[ContentTargetLayout],
    candidate: u64,
    presentation: u64,
) -> Option<ShellIndicatorActivation> {
    if action.kind != 1
        || action.reason != 0
        || action.grant != allocation.grant
        || action.output != allocation.output
        || action.allocation != allocation.allocation
        || action.candidate_generation != candidate
        || action.presentation_epoch != presentation
        || action.interaction_generation != 1
    {
        return None;
    }
    let target = targets.iter().find(|t| {
        t.indicator == action.target_id
            && t.target_generation == action.target_generation
            && t.action == action.action_id
    })?;
    crate::update::update(&mut model.clone(), target.message.clone())
        .into_iter()
        .find_map(|effect| match effect {
            crate::update::Effect::ActivateWorkspace {
                epoch,
                generation,
                indicator,
                action: id,
            } if epoch == action.grant.connection_epoch
                && indicator == action.target_id
                && id == action.action_id =>
            {
                Some(ShellIndicatorActivation {
                    connection_epoch: epoch,
                    snapshot_generation: generation,
                    output: sophia_shell_protocol::OutputId::from_raw(action.output.id),
                    indicator,
                    action: id,
                    event_id: action.event_id,
                })
            }
            _ => None,
        })
}

#[cfg(all(target_os = "linux", feature = "experimental-panel-sheet"))]
pub use super::target_generations::TargetGenerations;

#[cfg(all(target_os = "linux", feature = "experimental-panel-sheet"))]
/// A complete ordinary candidate for one copied sheet destination.
pub fn candidate(
    position: Position,
    allocation: &ContentAllocationResult,
    topology: u64,
    resource: ContentResourceId,
    generation: u64,
    permit: u64,
    targets: &[ContentTargetLayout],
) -> Result<sophia_shell_protocol::ContentCandidate, String> {
    let surface = scene::panel_surface(position, allocation);
    let placement = ContentPlacement {
        resource,
        surface_index: 0,
        destination_x_px: 0,
        destination_y_px: 0,
    };
    let scene = scene::build(
        allocation,
        topology,
        generation,
        permit,
        vec![surface],
        vec![placement],
        targets,
    )?;
    Ok(sophia_shell_protocol::ContentCandidate {
        grant: scene.begin.grant,
        candidate_generation: scene.begin.candidate_generation,
        output: scene.begin.output,
        facts_generation: scene.begin.facts_generation,
        pacing_permit: scene.begin.pacing_permit,
        interaction_generation: scene.begin.interaction_generation,
        surfaces: scene.chunk.surfaces,
        placements: scene.chunk.placements,
        targets: scene.chunk.targets,
    })
}
