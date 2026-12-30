//! Refresh interaction targets without uploading an unchanged image.
use super::*;

impl PendingPresentation {
    /// A commit that names only pictures already on screen.
    pub(super) fn reused(
        panel: usize,
        (slot_index, slot): (usize, ResourceSlot),
        update: UpdatePlan,
        targets: Vec<ContentTargetLayout>,
        raster: RasterSummary,
        model: Model,
    ) -> Self {
        Self {
            #[cfg(feature = "experimental-frame-transactions")]
            frame: None,
            panel,
            slot_index,
            resource: ContentResourceId {
                id: slot.id,
                generation: slot.generation,
            },
            update,
            discard: false,
            uploads: 0,
            upload_bytes: 0,
            candidate: 0,
            demand_id: 0,
            demand_sent_at: None,
            offer: None,
            accepted: false,
            permit: None,
            content: None,
            fill: None,
            raster_reused: true,
            targets_prepared: false,
            targets,
            raster,
            phase: PresentationPhase::ResourceAccepted,
            deadline: Instant::now() + RESPONSE_TIMEOUT,
            presentation_epoch: 0,
            indicator_revision: model.workspaces.generation,
            model,
            #[cfg(feature = "diagnostic-cpu-reference")]
            timing: Default::default(),
        }
    }
}

impl<R: ContentRenderer> ShellService<R> {
    pub(in crate::service) fn refresh_interaction(&mut self, index: usize) -> Result<(), String> {
        #[cfg(feature = "experimental-panel-pull")]
        if self.pull_mode() {
            return self.refresh_pull(index);
        }
        let panel = &self.panels[index];
        if panel.calendar.opening()
            || panel.dirty
            || panel.retry_at.is_some()
            || !panel.interaction_dirty
            || self.rendering_panel == Some(index)
            || self
                .presentations
                .iter()
                .any(|pending| pending.panel == index)
            || self.presentations.len() >= self.limits.max_pending_candidates_total as usize
        {
            return Ok(());
        }
        let Some(presented) = panel.presented.as_ref() else {
            return Ok(());
        };
        if panel.model.popout.is_some() {
            self.panels[index].dirty = true;
            return Ok(());
        }
        let Some(targets) =
            crate::ui::retarget_unchanged_panel(&presented.model, &panel.model, &presented.targets)
        else {
            self.panels[index].dirty = true;
            return Ok(());
        };
        if targets == presented.targets {
            self.panels[index].interaction_dirty = false;
            return Ok(());
        }
        let slot_index = panel
            .current
            .placements()
            .next()
            .ok_or("presented panel lost its resources")?
            .slot;
        let slot = panel.resources[slot_index];
        if panel
            .current
            .placements()
            .any(|p| panel.resources[p.slot].state != ResourceState::Resident)
        {
            return Err("interaction refresh lost resident pixels".into());
        }
        let update = UpdatePlan {
            next: panel.current,
            jobs: VecDeque::new(),
            old: VecDeque::new(),
            tiled: panel.current.placements().count() == 3,
            inspect_opacity: false,
        };
        let (raster, model) = (presented.raster, panel.model.clone());
        self.presentations.push(PendingPresentation::reused(
            index,
            (slot_index, slot),
            update,
            targets,
            raster,
            model,
        ));
        self.panels[index].interaction_dirty = false;
        self.progressed = true;
        Ok(())
    }
}
