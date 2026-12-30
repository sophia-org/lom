//! Bar and popout over the one pull loan: an update copies one surface, and its
//! commit names both. Whatever differs from the screen is drawn next.
use super::*;
use crate::{
    modules::{popout_changed, same_bar_pixels},
    ui::{number_popout_targets, retarget_unchanged_bar},
};

/// Session ties a resource id to one surface, so the two never share slots.
const SLOTS: [std::ops::Range<usize>; 2] = [0..2, 2..4];

impl Panel {
    fn popout_live(&self) -> bool {
        self.model.popout.is_some()
            && self.calendar.allocation.is_some()
            && !self.calendar.invalidated
    }

    /// Whether the bar, and then the popout, differ from what is on screen.
    fn stale(&self) -> [bool; 2] {
        let Some(shown) = &self.presented else {
            return [true, false];
        };
        // Clipped buttons cannot be paired again without a new layout.
        let bar = !same_bar_pixels(&shown.model, &self.model)
            || (self.interaction_dirty
                && retarget_unchanged_bar(&shown.model, &self.model, &bar_targets(shown))
                    .is_none());
        let popout = self.popout_live()
            && shown
                .popout
                .as_ref()
                .is_none_or(|drawn| popout_changed(drawn, &self.model));
        [bar, popout]
    }

    /// The next single-surface update, by turns when both are waiting.
    pub(in crate::service) fn pull_plan(&self, popout_ready: bool) -> Option<UpdatePlan> {
        if self.current.popout.is_some() && !self.popout_live() {
            return None;
        }
        let [bar, popout] = self.stale();
        let popout = match (bar, popout && popout_ready) {
            (true, true) => !self.calendar.drew_popout,
            (false, false) => return None,
            (_, popout) => popout,
        };
        let slot = SLOTS[usize::from(popout)]
            .clone()
            .find(|slot| self.resources[*slot].state == ResourceState::Free)?;
        let area = if popout {
            &self.calendar.allocation.as_ref()?.pixel
        } else {
            &self.allocation.pixel
        };
        let job = regions::Placement {
            slot,
            rect: regions::full_rect(area.width, area.height),
        };
        let mut next = self.current;
        let old = if popout {
            next.popout.replace(job)
        } else {
            next.panel[0].replace(job)
        };
        Some(UpdatePlan {
            next,
            jobs: VecDeque::from([job]),
            old: old.map(|placement| placement.slot).into_iter().collect(),
            tiled: false,
            inspect_opacity: false,
        })
    }

    /// Drawing one surface leaves the other's changes waiting.
    pub(in crate::service) fn began_pull(&mut self, slot: usize, interaction: bool) {
        let popout = self.resources[slot].popout;
        self.calendar.drew_popout = popout;
        self.interaction_dirty = interaction && popout;
        self.dirty = self.stale()[usize::from(!popout)];
    }

    /// Both surfaces' targets for a commit of `next`, given what was just drawn.
    pub(super) fn pull_targets(
        &self,
        next: RasterSet,
        model: &Model,
        drawn: Option<(bool, &[ContentTargetLayout])>,
    ) -> Vec<ContentTargetLayout> {
        let shown = self.presented.as_ref();
        let (mut targets, owner) = match (drawn, shown) {
            (Some((false, bar)), _) => (bar.to_vec(), model),
            (_, Some(shown)) => {
                let old = bar_targets(shown);
                match retarget_unchanged_bar(&shown.model, model, &old) {
                    Some(targets) => (targets, model),
                    None => (old, &shown.model),
                }
            }
            (_, None) => (Vec::new(), model),
        };
        if next.popout.is_some() {
            let mut popout = match (drawn, shown) {
                (Some((true, popout)), _) => popout.to_vec(),
                (_, Some(shown)) => shown
                    .targets
                    .iter()
                    .filter(|target| calendar::is_control(&target.message))
                    .cloned()
                    .collect(),
                (_, None) => Vec::new(),
            };
            // The two may come from different snapshots; ids must stay apart.
            number_popout_targets(owner, &mut popout);
            targets.append(&mut popout);
        }
        targets
    }

    /// The models behind each surface once `pending` is on screen.
    pub(super) fn pull_shown(&self, pending: &PendingPresentation) -> (Model, Option<Model>) {
        let drew = (pending.uploads > 0).then(|| self.resources[pending.slot_index].popout);
        let model = match &self.presented {
            Some(shown)
                if drew != Some(false) && !same_bar_pixels(&shown.model, &pending.model) =>
            {
                Model {
                    popout: pending.model.popout,
                    ..shown.model.clone()
                }
            }
            _ => pending.model.clone(),
        };
        let popout = match (pending.update.next.popout, drew) {
            (None, _) => None,
            (_, Some(true)) => Some(pending.model.clone()),
            _ => self.presented.as_ref().and_then(|s| s.popout.clone()),
        };
        (model, popout)
    }
}

fn bar_targets(shown: &PresentedPanel) -> Vec<ContentTargetLayout> {
    shown
        .targets
        .iter()
        .filter(|target| !calendar::is_control(&target.message))
        .cloned()
        .collect()
}

impl<R: ContentRenderer> ShellService<R> {
    /// Drawing for a popout that has since closed can only be thrown away.
    pub(in crate::service) fn lost_popout(&self, index: usize, slot: usize) -> bool {
        let panel = &self.panels[index];
        self.pull_mode() && panel.resources[slot].popout && !panel.popout_live()
    }

    /// The popout closed before its picture was offered. Nothing was spent.
    pub(super) fn abandon_popout(
        &mut self,
        pending: &mut PendingPresentation,
    ) -> Result<bool, String> {
        if let Some(RenderedContent {
            pixels: RenderImage::RingFill { fill, .. },
            ..
        }) = pending.content.as_mut()
        {
            self.abort_fill(fill)?;
        }
        pending.content = None;
        pending.fill = None;
        let slot = &mut self.panels[pending.panel].resources[pending.slot_index];
        slot.state = ResourceState::Free;
        slot.bytes = 0;
        pending.discard = true;
        pending.phase = PresentationPhase::Presented;
        Ok(true)
    }

    /// A commit may no longer name a popout that closed while it waited.
    pub(super) fn withdraw_closed_popout(&self, pending: &mut PendingPresentation) -> bool {
        let panel = &self.panels[pending.panel];
        let closed =
            self.pull_mode() && pending.update.next.popout.is_some() && !panel.popout_live();
        if closed {
            pending.discard_uploads(panel);
        }
        closed
    }

    /// Commits that copy nothing: closing the popout, or new button meanings.
    pub(super) fn refresh_pull(&mut self, index: usize) -> Result<(), String> {
        if self.panels[index].calendar.opening()
            || self.panels[index].retry_at.is_some()
            || self.panel_busy(index)
            || self.presentations.len() >= self.limits.max_pending_candidates_total as usize
        {
            return Ok(());
        }
        let panel = &mut self.panels[index];
        let closing = panel.current.popout.filter(|_| !panel.popout_live());
        if closing.is_none() {
            panel.dirty = panel.dirty && panel.stale() != [false; 2];
            if panel.dirty || !panel.interaction_dirty {
                return Ok(());
            }
        }
        let Some(shown) = &panel.presented else {
            return Ok(());
        };
        let mut next = panel.current;
        if closing.is_some() {
            next.popout = None;
        }
        let targets = panel.pull_targets(next, &panel.model, None);
        if closing.is_none() {
            if retarget_unchanged_bar(&shown.model, &panel.model, &bar_targets(shown)).is_none() {
                panel.dirty = true;
                return Ok(());
            }
            if targets == shown.targets {
                panel.interaction_dirty = false;
                return Ok(());
            }
        }
        let bar = next.panel[0].ok_or("presented panel lost its resources")?;
        let slot = panel.resources[bar.slot];
        if next
            .placements()
            .any(|p| panel.resources[p.slot].state != ResourceState::Resident)
        {
            return Err("interaction refresh lost resident pixels".into());
        }
        let raster = shown.raster;
        let model = panel.model.clone();
        if closing.is_none() {
            panel.interaction_dirty = false;
        }
        self.presentations.push(PendingPresentation::reused(
            index,
            (bar.slot, slot),
            UpdatePlan {
                next,
                jobs: VecDeque::new(),
                old: closing.map(|p| p.slot).into_iter().collect(),
                tiled: false,
                inspect_opacity: false,
            },
            targets,
            raster,
            model,
        ));
        self.progressed = true;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../../tests/support/service_surfaces.rs"]
mod tests;
