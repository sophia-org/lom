//! One dependent allocation per panel, for whichever popout is open.
//! Only Presented installs a clickable popout.
use super::*;
use crate::ui::popout_targets;
use crate::update::{Effect, Msg, update};

#[derive(Default)]
pub(super) struct Calendar {
    pub(super) allocation: Option<ContentAllocationResult>,
    #[cfg(feature = "experimental-frame-transactions")]
    pub(super) stream: sophia_shell_client::FrameStream,
    pending: Option<(ContentAllocationRequest, Instant)>,
    // Outside dismissal invalidates the allocation on the server.
    withdrawal_deadline: Option<Instant>,
    pub(super) invalidated: bool,
    /// A click that waits for the bar's frame in flight, so that the request
    /// names the frame on screen when Session reads it.
    wanted: Option<(crate::model::ModuleId, Instant)>,
    /// Which surface was drawn last, where they take turns.
    #[cfg(feature = "experimental-panel-pull")]
    pub(super) drew_popout: bool,
}

impl Calendar {
    pub(super) fn opening(&self) -> bool {
        self.wanted.is_some()
            || self
                .pending
                .as_ref()
                .is_some_and(|(req, _)| req.operation == CREATE_ALLOCATION)
    }

    /// Session cancelled the frame that the click waited for, as it does when
    /// the screen locks. The click must not take effect after unlock.
    pub(super) fn forget_click(&mut self) {
        self.wanted = None;
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.pending
            .as_ref()
            .map(|(_, at)| *at)
            .or(self.withdrawal_deadline)
    }
}

pub(super) fn is_control(msg: &Msg) -> bool {
    matches!(
        msg,
        Msg::CalendarStep(..) | Msg::ChangeVolume(..) | Msg::Dismiss(_)
    )
}

/// What this grant leaves for a popout beside its bar.
pub(super) fn room(
    limits: &sophia_shell_protocol::ContentLimits,
    config: &PanelConfig,
    output: &ContentOutputFactsEntry,
    bar: &ContentAllocationResult,
) -> crate::model::PopoutRoom {
    let scale = (bar.scale_numerator, bar.scale_denominator);
    let pixels = |logical: u32| {
        (u64::from(logical) * u64::from(output.scale_numerator))
            .div_ceil(u64::from(output.scale_denominator).max(1))
            .min(u64::from(u32::MAX)) as u32
    };
    let (width, height) = (pixels(output.local_width), pixels(output.local_height));
    let opens = config.popup_gap <= limits.max_margin_logical
        && limits.max_popouts_per_output > 0
        && limits.max_candidate_surfaces >= 2
        && limits.max_candidate_placements >= 2;
    let covered =
        u64::from(width) * u64::from(height) * u64::from(limits.max_content_coverage_percent) / 100;
    let area = covered
        .saturating_sub(u64::from(bar.pixel.width) * u64::from(bar.pixel.height))
        .min(limits.max_resource_bytes.min(limits.max_staging_bytes) / 4);
    crate::model::PopoutRoom {
        scale,
        extent: (
            limits.max_popout_extent_px.min(width),
            limits.max_popout_extent_px.min(height),
        ),
        area: if opens { area } else { 0 },
        targets: limits.max_candidate_targets as usize,
    }
}

impl Panel {
    pub(super) fn render_allocation(&self, slot: usize) -> &ContentAllocationResult {
        if self.resources[slot].popout {
            self.calendar
                .allocation
                .as_ref()
                .expect("reserved calendar allocation")
        } else {
            &self.allocation
        }
    }

    fn dismiss(&mut self) {
        if let Some(owner) = self.model.popout {
            update(&mut self.model, Msg::Dismiss(owner));
            self.dirty = true;
        }
    }

    fn allocation_reply(&mut self, result: &ContentAllocationResult) -> Result<(), String> {
        if result.status == 4 {
            if self
                .calendar
                .allocation
                .as_ref()
                .is_none_or(|a| a.allocation != result.allocation)
            {
                return Err("panel allocation invalidated".into());
            }
            self.dismiss();
            self.calendar.invalidated = true;
            self.calendar.withdrawal_deadline = None;
            return Ok(());
        }
        let (request, _) = self
            .calendar
            .pending
            .take()
            .ok_or("unexpected calendar reply")?;
        if result.allocation_request_id != request.allocation_request_id {
            return Err("calendar reply names another request".into());
        }
        match (request.operation, result.status) {
            (3, 3) if result.allocation == request.prior && result.reason == 0 => {
                self.calendar = Calendar::default();
            }
            (CREATE_ALLOCATION, 2) if result.reason != 0 => {
                if let Some(owner) = self.model.popout {
                    update(&mut self.model, Msg::PopoutRejected(owner));
                }
            }
            (CREATE_ALLOCATION, 1)
                if result.reason == 0
                    && result.parent == self.allocation.allocation
                    && result.allocation.id != 0
                    && result.allocation.generation != 0
                    && result.allocation != result.parent
                    && result.acknowledged_anchor == request.anchor_parent_rect
                    && result.allowed_reservation_extent == 0
                    && result.margins == request.margins
                    && result.scale_generation == self.allocation.scale_generation
                    && result.scale_numerator == self.allocation.scale_numerator
                    && result.scale_denominator == self.allocation.scale_denominator
                    && result.pixel.width > 0
                    && result.pixel.height > 0 =>
            {
                self.calendar.allocation = Some(result.clone());
                if self
                    .presented
                    .as_ref()
                    .is_some_and(|p| p.presentation_epoch == request.parent_presentation_epoch)
                {
                    self.dirty = true;
                } else {
                    self.dismiss();
                }
            }
            _ => return Err("invalid calendar allocation reply".into()),
        }
        Ok(())
    }
}

impl<R: ContentRenderer> ShellService<R> {
    pub(super) fn observe_allocation(
        &mut self,
        result: &ContentAllocationResult,
    ) -> Result<(), String> {
        let panel = self
            .panels
            .iter_mut()
            .find(|panel| panel.output.output == result.output)
            .ok_or("allocation for unknown output")?;
        panel.allocation_reply(result)?;
        #[cfg(feature = "experimental-panel-pull")]
        if self.pull_mode() {
            match result.status {
                1 => self.connection.bind_panel_popout(result),
                3 | 4 => self.connection.release_panel_popout(result.allocation),
                _ => Ok(()),
            }
            .map_err(|error| format!("pull popout: {error}"))?;
        }
        Ok(())
    }

    /// Whether a frame of this panel is being drawn or shown.
    pub(super) fn panel_busy(&self, index: usize) -> bool {
        self.rendering_panel == Some(index) || self.presentations.iter().any(|p| p.panel == index)
    }

    /// Ask with the frame now on screen, if the button is still there.
    fn open_popout(&mut self, index: usize, owner: crate::model::ModuleId) -> Result<(), String> {
        let panel = &mut self.panels[index];
        let Some(open) = panel.presented.as_ref().and_then(|shown| {
            let target = shown
                .targets
                .iter()
                .find(|target| target.message == Msg::TogglePopout(owner))?;
            Some((
                shown.presentation_epoch,
                ContentPixelRect {
                    x: target.x,
                    y: target.y,
                    width: target.width,
                    height: target.height,
                },
            ))
        }) else {
            return Ok(());
        };
        update(&mut panel.model, Msg::TogglePopout(owner));
        if panel.model.popout != Some(owner) {
            return Ok(());
        }
        self.calendar_request(index, Some(open))
    }

    fn calendar_request(
        &mut self,
        index: usize,
        open: Option<(u64, ContentPixelRect)>,
    ) -> Result<(), String> {
        let panel = &self.panels[index];
        let (parent_presentation_epoch, anchor_parent_rect) = open.unwrap_or_default();
        let (width, height) = crate::ui::popout_size(&panel.model);
        let request = ContentAllocationRequest {
            grant: self.limits.grant,
            output: panel.output.output,
            allocation_request_id: self.next_transaction,
            operation: if open.is_some() { CREATE_ALLOCATION } else { 3 },
            role: 2,
            edge: edge(self.config.position),
            prior: panel
                .calendar
                .allocation
                .as_ref()
                .map(|a| a.allocation)
                .unwrap_or_default(),
            parent: open
                .map(|_| panel.allocation.allocation)
                .unwrap_or_default(),
            parent_presentation_epoch,
            anchor_parent_rect,
            desired_width: if open.is_some() { width } else { 0 },
            desired_height: if open.is_some() { height } else { 0 },
            margins: if open.is_some() {
                margins([self.config.popup_gap as i32; 4])?
            } else {
                ContentMargins::default()
            },
        };
        self.send(ShellContentRecord::AllocationRequest(request.clone()))?;
        self.panels[index].calendar.pending = Some((request, Instant::now() + RESPONSE_TIMEOUT));
        self.progressed = true;
        Ok(())
    }

    pub(super) fn service_calendars(&mut self) -> Result<(), String> {
        for i in 0..self.panels.len() {
            if let Some((owner, until)) = self.panels[i].calendar.wanted {
                let busy = self.panel_busy(i);
                if !busy || Instant::now() >= until {
                    self.panels[i].calendar.wanted = None;
                }
                if !busy {
                    self.open_popout(i, owner)?;
                }
                continue;
            }
            let p = &self.panels[i];
            if p.calendar.deadline().is_some_and(|at| Instant::now() >= at) {
                return Err("calendar allocation response timed out".into());
            }
            if p.calendar.pending.is_some()
                || p.calendar.allocation.is_none()
                || p.model.popout.is_some()
                || p.current.popout.is_some()
                || self.rendering_panel == Some(i)
                || self.presentations.iter().any(|work| work.panel == i)
                // Drawn apart, its pictures must be released before its space.
                || (self.pull_mode()
                    && p.resources
                        .iter()
                        .any(|slot| slot.popout && slot.state != ResourceState::Free))
            {
                continue;
            }
            if p.calendar.invalidated {
                self.panels[i].calendar = Calendar::default();
            } else if p.calendar.withdrawal_deadline.is_none() {
                self.calendar_request(i, None)?;
            }
        }
        Ok(())
    }

    pub(super) fn calendar_action(
        &mut self,
        action: &ContentAction,
        eligible: bool,
    ) -> Result<bool, String> {
        let Some(index) = self
            .panels
            .iter()
            .position(|p| p.output.output == action.output)
        else {
            return Ok(false);
        };
        let busy = self.panel_busy(index);
        let panel = &mut self.panels[index];
        let Some(shown) = &panel.presented else {
            return Ok(false);
        };
        if action.presentation_epoch != shown.presentation_epoch
            || action.candidate_generation != shown.candidate_generation
            || action.interaction_generation != 1
        {
            return Ok(false);
        }
        let on_calendar = !panel.calendar.invalidated
            && shown.model.popout.is_some()
            && panel
                .calendar
                .allocation
                .as_ref()
                .is_some_and(|a| a.allocation == action.allocation);
        // SDK 613abd0 only classifies target invocations. A dismissal has no target.
        if action.kind == 2
            && on_calendar
            && action.target_id == 0
            && action.target_generation == 0
            && action.action_id == 0
        {
            panel
                .calendar
                .withdrawal_deadline
                .get_or_insert_with(|| Instant::now() + RESPONSE_TIMEOUT);
            panel.dismiss();
            return Ok(true);
        }
        if !eligible || action.kind != 1 {
            return Ok(false);
        }
        let Some(target) = shown.targets.iter().find(|t| {
            t.indicator == action.target_id
                && t.action == action.action_id
                && t.target_generation == action.target_generation
        }) else {
            return Ok(false);
        };
        match target.message {
            Msg::TogglePopout(owner)
                if action.allocation == panel.allocation.allocation
                    && panel.calendar.pending.is_none()
                    && panel.model.owns(owner) =>
            {
                #[cfg(feature = "experimental-panel-pull")]
                if crate::hover_trial::get()
                    .is_some_and(|trial| trial.cell == crate::hover_trial::Cell::Bar)
                {
                    crate::hover_trial::change_look(&mut panel.model);
                    panel.dirty = true;
                    return Ok(true);
                }
                if panel.calendar.allocation.is_some() {
                    if panel.model.popout != Some(owner) {
                        return Ok(false);
                    }
                    panel.dismiss();
                } else {
                    if self.config.popup_gap > self.limits.max_margin_logical
                        || self.limits.max_popouts_per_output == 0
                        || self.limits.max_candidate_surfaces < 2
                        || self.limits.max_candidate_placements < 2
                        || shown.targets.len() + popout_targets(&panel.model, owner)
                            > self.limits.max_candidate_targets as usize
                    {
                        return Ok(false);
                    }
                    if panel.calendar.wanted.take().is_some() {
                        // A second click takes back the first.
                    } else if busy {
                        panel.calendar.wanted = Some((owner, Instant::now() + RESPONSE_TIMEOUT));
                    } else {
                        self.open_popout(index, owner)?;
                    }
                }
            }
            Msg::CalendarStep(owner, _) | Msg::Dismiss(owner)
                if on_calendar
                    && shown.model.popout == Some(owner)
                    && panel.model.popout == Some(owner) =>
            {
                #[cfg(feature = "experimental-panel-pull")]
                if let Some(trial) = crate::hover_trial::get() {
                    if trial.cell == crate::hover_trial::Cell::Both {
                        crate::hover_trial::change_look(&mut panel.model);
                    } else {
                        crate::hover_trial::change_days(&mut panel.model);
                    }
                    panel.dirty = true;
                    return Ok(true);
                }
                update(&mut panel.model, target.message.clone());
                panel.dirty = true;
            }
            Msg::ChangeVolume(owner, ..)
                if on_calendar
                    && shown.model.popout == Some(owner)
                    && panel.model.popout == Some(owner) =>
            {
                for effect in update(&mut panel.model, target.message.clone()) {
                    if let (Effect::ChangeVolume(target, action), Some(reader)) =
                        (effect, &mut self.system)
                    {
                        reader.change_volume(target, action);
                        self.progressed = true;
                    }
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
