//! One scene builder shared by legacy candidates and whole SFT commits.
use super::*;

pub(super) struct Scene {
    pub(super) begin: ContentCandidateBegin,
    pub(super) chunk: ContentCandidateChunk,
    pub(super) end: ContentCandidateEnd,
}

impl<R: ContentRenderer> ShellService<R> {
    pub(super) fn scene(
        &self,
        panel_index: usize,
        resources: RasterSet,
        candidate: u64,
        pacing_permit: u64,
        targets: &[ContentTargetLayout],
    ) -> Result<Scene, String> {
        let panel = &self.panels[panel_index];
        let surface = panel_surface(self.config.position, &panel.allocation);
        let mut surfaces = vec![surface];
        if resources.popout.is_some() {
            let popup = panel
                .calendar
                .allocation
                .as_ref()
                .ok_or("calendar lost its allocation")?;
            surfaces.push(ContentSurface {
                allocation: popup.allocation,
                scale_generation: popup.scale_generation,
                role: 2,
                edge: edge(self.config.position),
                margins: popup.margins,
                reservation_extent: 0,
                parent_surface_index: 0,
                anchor_parent_rect: popup.acknowledged_anchor,
            });
        }
        let placements: Vec<_> = resources
            .placements()
            .map(|placement| {
                let resource = panel.resources[placement.slot];
                ContentPlacement {
                    resource: ContentResourceId {
                        id: resource.id,
                        generation: resource.generation,
                    },
                    surface_index: u16::from(resource.popout),
                    destination_x_px: placement.rect.x,
                    destination_y_px: placement.rect.y,
                }
            })
            .collect();
        build(
            &panel.allocation,
            self.facts.facts_generation,
            candidate,
            pacing_permit,
            surfaces,
            placements,
            targets,
        )
    }
}

pub(super) fn panel_surface(
    position: Position,
    allocation: &ContentAllocationResult,
) -> ContentSurface {
    let reservation_extent = match position {
        Position::Top | Position::Bottom => allocation.pixel.height,
        Position::Left | Position::Right => allocation.pixel.width,
    };
    ContentSurface {
        allocation: allocation.allocation,
        scale_generation: allocation.scale_generation,
        role: PANEL_ROLE,
        edge: edge(position),
        margins: allocation.margins,
        reservation_extent,
        parent_surface_index: u16::MAX,
        anchor_parent_rect: ContentPixelRect::default(),
    }
}

pub(super) fn build(
    allocation: &ContentAllocationResult,
    topology: u64,
    candidate: u64,
    pacing_permit: u64,
    surfaces: Vec<ContentSurface>,
    placements: Vec<ContentPlacement>,
    targets: &[ContentTargetLayout],
) -> Result<Scene, String> {
    let surface_count = surfaces.len() as u32;
    let placement_count = placements.len() as u32;
    let target_count = u32::try_from(targets.len()).map_err(|_| "target count overflow")?;
    let begin = ContentCandidateBegin {
        grant: allocation.grant,
        candidate_generation: candidate,
        output: allocation.output,
        facts_generation: topology,
        pacing_permit,
        interaction_generation: 1,
        surface_count,
        placement_count,
        target_count,
    };
    let chunk = ContentCandidateChunk {
        grant: allocation.grant,
        candidate_generation: candidate,
        chunk_ordinal: 0,
        surfaces,
        placements,
        targets: targets
            .iter()
            .map(|target| ContentTarget {
                surface_index: u16::from(calendar::is_control(&target.message)),
                action_kind: 1,
                target_id: target.indicator,
                target_generation: target.target_generation,
                action_id: target.action,
                bounds_px: ContentPixelRect {
                    x: target.x,
                    y: target.y,
                    width: target.width,
                    height: target.height,
                },
            })
            .collect(),
    };
    let end = ContentCandidateEnd {
        grant: allocation.grant,
        candidate_generation: candidate,
        surface_count,
        placement_count,
        target_count,
    };
    Ok(Scene { begin, chunk, end })
}
