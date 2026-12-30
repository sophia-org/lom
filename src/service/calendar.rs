//! One dependent allocation per panel, for whichever popout is open.
//! Only Presented installs a clickable popout.
use super::*;
use crate::config::ModuleKind;
use crate::update::{Effect, Msg, update};

#[derive(Default)]
pub(super) struct Calendar {
    pub(super) allocation: Option<ContentAllocationResult>,
    #[cfg(feature = "experimental-frame-transactions")]
    pub(super) stream: sophia_shell_client::FrameStream,
    pending: Option<(ContentAllocationRequest, Instant)>,
    // Outside dismissal invalidates the allocation on the server.
    withdrawal_deadline: Option<Instant>,
    invalidated: bool,
}

impl Calendar {
    pub(super) fn opening(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|(req, _)| req.operation == CREATE_ALLOCATION)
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

fn popout_targets(model: &Model, owner: crate::model::ModuleId) -> usize {
    match model.config.modules[owner.index].kind {
        ModuleKind::Volume | ModuleKind::ControlCenter => {
            crate::modules::volume_popout::MAX_TARGETS
        }
        _ => 3,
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
        self.panels
            .iter_mut()
            .find(|panel| panel.output.output == result.output)
            .ok_or("allocation for unknown output")?
            .allocation_reply(result)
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
                    let anchor = ContentPixelRect {
                        x: target.x,
                        y: target.y,
                        width: target.width,
                        height: target.height,
                    };
                    let epoch = shown.presentation_epoch;
                    update(&mut panel.model, Msg::TogglePopout(owner));
                    self.calendar_request(index, Some((epoch, anchor)))?;
                }
            }
            Msg::CalendarStep(owner, _) | Msg::Dismiss(owner)
                if on_calendar
                    && shown.model.popout == Some(owner)
                    && panel.model.popout == Some(owner) =>
            {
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
