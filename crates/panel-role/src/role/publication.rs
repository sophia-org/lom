//! Own at most the shown destination and its replacement. A source release
//! never transfers input authority. Only the ordered Presented outcome can.
use super::*;
use lom::ui::ContentTargetLayout;
use sophia_shell_protocol::{
    ContentAction, ContentAllocationResult, ContentCandidateOutcome, ContentFrameDemand,
    ContentFramePermit, ContentReason, ContentResourceId, ContentResourceRetire,
    ShellIndicatorActivation,
};
use std::collections::BTreeMap;

pub(super) struct Draw {
    pub model: Box<Model>,
    pub targets: Vec<ContentTargetLayout>,
}

struct Shown {
    draw: Draw,
    candidate: u64,
    epoch: u64,
    resource: ContentResourceId,
}

enum Pending {
    Source(Draw),
    Permit { draw: Draw, sent: Instant },
    Candidate(Draw),
    Retiring(ContentResourceId),
}

#[derive(Default)]
pub(super) struct Publication {
    pub allocation: Option<ContentAllocationResult>,
    generations: panel::TargetGenerations,
    copied: u64,
    candidate: u64,
    pending: Option<(Pending, Instant)>,
    shown: Option<Shown>,
    activations: BTreeMap<u64, (TransactionId, ShellIndicatorActivation, Instant)>,
}

impl Publication {
    pub fn offered(&mut self, draw: Draw, now: Instant) -> Result<(), String> {
        if !self.ready() {
            return Err("another sheet already outstanding".into());
        }
        self.pending = Some((Pending::Source(draw), now + TIMEOUT));
        Ok(())
    }
    pub fn released(&mut self, status: Status) -> Result<Option<Draw>, String> {
        let Some((Pending::Source(draw), _)) = self.pending.take() else {
            return Err("missing sheet source".into());
        };
        Ok((status == Status::Copied).then_some(draw))
    }
    pub fn ready(&self) -> bool {
        self.pending.is_none()
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.pending
            .iter()
            .map(|(_, until)| *until)
            .chain(self.activations.values().map(|(_, _, until)| *until))
            .min()
    }
    fn resource(&self) -> ContentResourceId {
        ContentResourceId {
            id: 1,
            generation: self.copied,
        }
    }
}

impl Role {
    pub(super) fn send(&mut self, record: Record) -> Result<(), String> {
        self.custody.reserve(1).map_err(error)?;
        let tx = self.next()?;
        self.custody.record(
            self.connection
                .enqueue_content_tracked(tx, &record)
                .map_err(error)?,
        );
        Ok(())
    }

    pub(super) fn copied(&mut self, draw: Draw, now: Instant) -> Result<(), String> {
        if !self.publication.ready() {
            return Err("sheet destination still outstanding".into());
        }
        let id = self.binding.ok_or("copy before allocation")?.identity;
        let n = self
            .publication
            .copied
            .checked_add(1)
            .ok_or("sheet generations exhausted")?;
        self.send(Record::FrameDemand(ContentFrameDemand {
            grant: id.grant,
            output: id.output,
            allocation: id.allocation,
            demand_id: n,
            reason: 1,
        }))?;
        self.publication.copied = n;
        self.publication.pending = Some((Pending::Permit { draw, sent: now }, now + TIMEOUT));
        Ok(())
    }

    pub(super) fn permit(&mut self, p: ContentFramePermit, now: Instant) -> Result<(), String> {
        let Some((Pending::Permit { mut draw, sent }, _)) = self.publication.pending.take() else {
            return Err("unexpected sheet permit".into());
        };
        let allocation = self
            .publication
            .allocation
            .as_ref()
            .ok_or("missing allocation")?;
        if p.output != allocation.output
            || p.demand_id != self.publication.copied
            || p.state != 1
            || p.reason != ContentReason::None as u16
            || p.permit_id == 0
            || now.saturating_duration_since(sent) >= Duration::from_millis(p.ttl_ms.into())
        {
            return Err("refused, stale or expired sheet permit".into());
        }
        // This profile owns only the panel. Never advertise a calendar popout.
        draw.targets
            .retain(|t| matches!(t.message, lom::update::Msg::ActivateWorkspace { .. }));
        self.publication
            .generations
            .prepare(&draw.model, &mut draw.targets, self.max_targets)?;
        let n = self
            .publication
            .candidate
            .checked_add(1)
            .ok_or("candidate identity exhausted")?;
        let candidate = panel::candidate(
            draw.model.config.position,
            allocation,
            self.topology.ok_or("missing topology")?,
            self.publication.resource(),
            n,
            p.permit_id,
            &draw.targets,
        )?;
        // File candidate envelope plus the Begin transaction and encoded rows.
        let bytes =
            sophia_shell_protocol::shell::encoding::content::content_candidate_bytes(&candidate)
                .map_err(|e| format!("candidate size: {e:?}"))?
                .checked_add(
                    sophia_shell_protocol::shell_files::SHELL_FILE_HEADER_BYTES + size_of::<u64>(),
                )
                .ok_or("candidate size overflow")?;
        if bytes > self.max_candidate_bytes.min(p.max_candidate_bytes) as usize
            || sent.elapsed() >= Duration::from_millis(p.ttl_ms.into())
        {
            return Err("sheet candidate exceeds permit".into());
        }
        self.custody.reserve(1).map_err(error)?;
        let tx = self.next()?;
        self.custody.record(
            self.connection
                .enqueue_candidate_tracked(&mut self.lifecycle, tx, &candidate.parts())
                .map_err(error)?,
        );
        self.publication.candidate = n;
        self.publication.pending = Some((Pending::Candidate(draw), now + TIMEOUT));
        Ok(())
    }

    // ContentLifecycle has already correlated Begin transaction, output and grant.
    pub(super) fn outcome(
        &mut self,
        outcome: ContentCandidateOutcome,
        now: Instant,
        actions: &mut Vec<Action>,
    ) -> Result<(), String> {
        let Some((Pending::Candidate(draw), until)) = self.publication.pending.take() else {
            return Err("unexpected sheet outcome".into());
        };
        let resource = self.publication.resource();
        let retire = match outcome.kind {
            1 => {
                self.publication.pending = Some((Pending::Candidate(draw), until));
                return Ok(());
            }
            2 => self
                .publication
                .shown
                .replace(Shown {
                    draw,
                    candidate: outcome.candidate_generation,
                    epoch: outcome.presentation_epoch,
                    resource,
                })
                .map(|old| old.resource),
            3 | 4 => Some(resource),
            _ => return Err("unknown candidate outcome".into()),
        };
        if let Some(resource) = retire {
            self.send(Record::ResourceRetire(ContentResourceRetire {
                grant: outcome.grant,
                resource,
            }))?;
            self.publication.pending = Some((Pending::Retiring(resource), now + TIMEOUT));
        }
        actions.push(Action::Publication(outcome));
        Ok(())
    }

    pub(super) fn retired(
        &mut self,
        resource: ContentResourceId,
        reason: u16,
    ) -> Result<(), String> {
        if !matches!(self.publication.pending,Some((Pending::Retiring(expected),_)) if expected==resource && reason==0)
        {
            return Err("unmatched sheet retirement".into());
        }
        self.publication.pending = None;
        Ok(())
    }

    pub(super) fn input(
        &mut self,
        action: &ContentAction,
        dispatch: Option<ContentActionDispatch>,
        now: Instant,
    ) -> Result<(), String> {
        if dispatch == Some(ContentActionDispatch::Cancelled) {
            return Ok(());
        }
        let eligible = dispatch == Some(ContentActionDispatch::Eligible);
        let activation = if eligible {
            self.publication.shown.as_ref().and_then(|shown| {
                panel::activation(
                    action,
                    self.publication.allocation.as_ref()?,
                    &shown.draw.model,
                    &shown.draw.targets,
                    shown.candidate,
                    shown.epoch,
                )
            })
        } else {
            None
        };
        if activation.is_some() && self.publication.activations.len() >= self.max_actions {
            return Err("too many pending activations".into());
        }
        self.custody
            .reserve(1 + usize::from(activation.is_some()))
            .map_err(error)?;
        let ack = panel::ack(action, activation.is_some());
        let tx = self.next()?;
        let request = activation
            .as_ref()
            .map(|a| self.next().map(|tx| (tx, a)))
            .transpose()?;
        self.custody.record(
            self.connection
                .enqueue_indicator_action_response_tracked(tx, &ack, request)
                .map_err(error)?,
        );
        if let Some((tx, a)) = request {
            self.publication
                .activations
                .insert(action.event_id, (tx, *a, now + TIMEOUT));
        } else if eligible {
            self.lifecycle.finish_action(action.event_id)
        }
        Ok(())
    }

    pub(super) fn outcomes(&mut self, actions: &mut Vec<Action>) -> Result<(), String> {
        for _ in 0..64 {
            let Some((tx, result)) = self
                .connection
                .take_indicator_activation_outcome()
                .map_err(error)?
            else {
                break;
            };
            let (expected, a, _) = self
                .publication
                .activations
                .remove(&result.event_id)
                .ok_or("unsolicited activation outcome")?;
            if tx != expected
                || a.connection_epoch != result.connection_epoch
                || a.snapshot_generation != result.snapshot_generation
            {
                return Err("activation outcome changed identity".into());
            }
            self.lifecycle.finish_action(result.event_id);
            actions.push(Action::Activation(result));
        }
        Ok(())
    }
}
