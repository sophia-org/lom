//! Keep admitted resource status separate from producer source release.
use super::*;
impl<R: ContentRenderer> ShellService<R> {
    pub(super) fn advance_image_offered(
        &mut self,
        pending: &mut PendingPresentation,
    ) -> Result<bool, String> {
        if !pending.accepted {
            let Some(ShellContentRecord::ResourceStatus(status)) =
                self.take_pending(|record| matches!(record, ShellContentRecord::ResourceStatus(value) if value.resource == pending.resource))
            else {
                return Ok(false);
            };
            #[cfg(feature = "experimental-panel-pull")]
            if self.pull_mode()
                && status.status == 4
                && status.reason == ContentReason::Cancelled as u16
                && status.admitted_bytes == 0
                && status.next_ordinal == 0
                && status.grant == self.limits.grant
                && pending.uploads == 1
                && pending.update.jobs.len() == 1
                && pending.frame.is_none()
            {
                // Keep the offer deadline while waiting for the matching SP1R.
                pending.phase = PresentationPhase::PullCancelled;
                return Ok(true);
            }
            if status.status != RESOURCE_ACCEPTED || status.reason != ContentReason::None as u16 {
                return Err(format!("image resource was rejected: {}", status.reason));
            }
            pending.accepted = true;
            pending.deadline = Instant::now() + RESPONSE_TIMEOUT;
            return Ok(true);
        }
        let offer = pending.offer.ok_or("image offer was not recorded")?;
        #[cfg(feature = "experimental-panel-pull")]
        if self.pull_mode() {
            if !self
                .connection
                .panel_settle(offer)
                .map_err(|e| e.to_string())?
            {
                return Ok(false);
            }
            return self.finish_image_offer(pending, offer);
        }
        #[cfg(feature = "experimental-panel-transfer")]
        if self.connection.is_panel_transfer() {
            return self.complete_panel_transfer(pending, offer);
        }
        if self.renderer.uses_dma_buf() {
            use sophia_image_producer::OfferState;
            let info = self
                .connection
                .image_adapter()
                .and_then(|a| a.dma_offer(offer))
                .ok_or("DMA offer vanished before settlement")?;
            match info.state {
                OfferState::Settled
                    if info.disposition == 2
                        && info.status
                            == Some(sophia_image_producer::ResourceStatusKind::Accepted) => {}
                OfferState::Settled | OfferState::Refused | OfferState::Unknown => {
                    return Err(format!(
                        "DMA source ended without capture completion: {:?}",
                        info.state
                    ));
                }
                _ => return Ok(false),
            }
            return self.finish_image_offer(pending, offer);
        }
        let info = self
            .connection
            .image_ring_offer(offer)
            .ok_or("image offer vanished before settlement")?;
        use sophia_shell_client::RingOfferState;
        match info.state {
            RingOfferState::Settled => {
                if info.status != Some(sophia_image_producer::ResourceStatusKind::Accepted) {
                    return Err("image settled without an Accepted status".into());
                }
                self.finish_image_offer(pending, offer)
            }
            RingOfferState::Refused | RingOfferState::Unknown => Err(format!(
                "image offer ended in {:?} before settlement",
                info.state
            )),
            RingOfferState::Pending => Ok(false),
        }
    }

    fn finish_image_offer(
        &mut self,
        pending: &mut PendingPresentation,
        offer: u64,
    ) -> Result<bool, String> {
        if !self.pull_mode() {
            self.connection
                .image_forget(offer)
                .map_err(|error| format!("image forget: {error:?}"))?;
        }
        // A cancelled bundled image may already have been released while its
        // independent source offer was still settling.
        if !pending.discard {
            self.panels[pending.panel].resources[pending.slot_index].state =
                ResourceState::Accepted;
        }
        self.after_source_release(pending)
    }

    pub(super) fn after_source_release(
        &mut self,
        pending: &mut PendingPresentation,
    ) -> Result<bool, String> {
        // Dropping a DMA frame is permitted only after CaptureComplete above.
        pending.content = None;
        pending.fill = None;
        pending.offer = None;
        pending
            .update
            .jobs
            .pop_front()
            .ok_or("settled image has no planned job")?;
        #[cfg(feature = "experimental-frame-transactions")]
        if pending.frame.is_some() {
            if !pending.update.jobs.is_empty() {
                return Err("SFT admitted more than one new image".into());
            }
            return Ok(true);
        }
        if let Some(job) = pending.update.jobs.front() {
            pending.slot_index = job.slot;
            let slot = self.panels[pending.panel].resources[job.slot];
            pending.resource = ContentResourceId {
                id: slot.id,
                generation: slot.generation,
            };
            pending.offer = None;
            pending.accepted = false;
            pending.phase = PresentationPhase::AwaitRender;
            pending.deadline = Instant::now() + RESPONSE_TIMEOUT;
            Ok(true)
        } else if pending.demand_sent_at.is_some() {
            pending.phase = PresentationPhase::DemandSent;
            pending.deadline = Instant::now() + RESPONSE_TIMEOUT;
            self.advance_demand(pending)
        } else {
            pending.phase = PresentationPhase::ResourceAccepted;
            self.advance_demand_enqueue(pending)
        }
    }
}
