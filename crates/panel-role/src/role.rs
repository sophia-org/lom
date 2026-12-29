//! The live role owns both the receiver and the only route to the worker.
mod confirmation;
mod initial;
mod publication;
use super::{Action, BUDGET, Duration, Instant, Settings, Status, TIMEOUT, Wait, error};
use initial::{InitialClaim, Pending};
use lom::{
    model::Model,
    panel_sheet::Receiver,
    render::GpuGrant,
    render::panel::{Binding, Key, SessionIssuer, SessionSheet, SheetLayout, SheetWorker},
    service::{
        RenderIdentity,
        panel::{self, CustodyWatch},
    },
};
use publication::{Draw, Publication};
use sophia_shell_client::{
    ContentActionDispatch, ContentLifecycle, ShellConnection, panel_sheet::Layout,
};
use sophia_shell_protocol::{ShellContentRecord as Record, ShellIndicatorSnapshot, TransactionId};
use std::os::fd::{AsFd, OwnedFd};

// The issuer must verify the actual retained object, live generation, full
// allocation and exclusive write interval before sealing this exact input.
// Peer equality and matching public metadata alone cannot issue a sheet.
#[cfg(test)]
type Issue = dyn FnOnce(
    &ShellConnection,
    Binding,
    OwnedFd,
    SheetLayout,
    GpuGrant,
) -> Result<SessionSheet, String>;

pub(super) enum Issuer {
    Owner(Box<SessionIssuer>),
    #[cfg(test)]
    Supplied(Box<Issue>),
}

pub(super) struct Lease {
    pub(super) role: crate::SocketId,
    pub(super) relay: crate::SocketId,
    pub(super) grant: GpuGrant,
    issue: Option<Issuer>,
    verifier: crate::UnixStream,
}

impl crate::SocketId {
    // The private r17 connection permits socket identity checks.
    fn check_role(&self, connection: &ShellConnection) -> Result<(), String> {
        if *self != crate::SocketId::read(connection.as_fd())? {
            return Err("protected sheet role changed".into());
        }
        Ok(())
    }
}

#[derive(Default)]
struct Delivery {
    object: Option<OwnedFd>,
    layout: Option<Layout>,
}
impl Delivery {
    fn check(&self, binding: Binding) -> Result<Option<(InitialClaim, SheetLayout)>, String> {
        let (Some(fd), Some(l)) = (&self.object, self.layout) else {
            return Ok(None);
        };
        let id = binding.identity;
        if (
            l.grant,
            l.output,
            l.allocation,
            l.scale_generation,
            l.topology,
            (l.width, l.height),
        ) != (
            id.grant,
            id.output,
            id.allocation,
            id.scale_generation,
            binding.topology,
            binding.pixels,
        ) {
            return Err("sheet changed allocation identity".into());
        }
        let bytes = rustix::fs::seek(fd, rustix::fs::SeekFrom::End(0)).map_err(error)?;
        if bytes != l.bytes {
            return Err("sheet length differs from discovery".into());
        }
        Ok(Some((
            InitialClaim::new(fd, l)?,
            SheetLayout {
                render: (l.render_major, l.render_minor),
                pixels: binding.pixels,
                fourcc: l.fourcc,
                modifier: 0,
                planes: 1,
                offset: 0,
                pitch: l.pitch.into(),
                bytes,
            },
        )))
    }
}

pub(super) struct Role {
    running: Option<Running>,
    pending: Option<Pending>,
    publication: Publication,
    max_targets: usize,
    max_candidate_bytes: u32,
    max_actions: usize,
    receiver: Receiver,
    connection: ShellConnection,
    lifecycle: ContentLifecycle,
    custody: CustodyWatch,
    transaction: u64,
    deadline: Instant,
    topology: Option<u64>,
    binding: Option<Binding>,
    delivery: Delivery,
    indicators: Option<ShellIndicatorSnapshot>,
    // Drop the worker and role before giving up the launch relay.
    relay: crate::Pipeline,
    lease: Lease,
}

impl Role {
    pub fn new(
        mut connection: ShellConnection,
        settings: &Settings,
        now: Instant,
        lease: Lease,
        relay: crate::Pipeline,
    ) -> Result<Self, String> {
        let Some((_, Record::Limits(limits))) = connection.take_content().map_err(error)? else {
            return Err("missing initial sheet limits".into());
        };
        limits
            .validate()
            .map_err(|e| format!("invalid limits: {e:?}"))?;
        if limits.grant.connection_epoch != connection.connection_epoch() {
            return Err("stale limits".into());
        }
        if lease.grant.epoch != connection.connection_epoch() {
            return Err("protected GPU grant belongs to another connection".into());
        }
        lease.role.check_role(&connection)?;
        let max_candidate_bytes = limits.max_candidate_bytes;
        let max_targets = limits.max_candidate_targets as usize;
        let max_actions = limits.max_pending_actions as usize;
        let lifecycle =
            ContentLifecycle::new(limits).map_err(|e| format!("sheet lifecycle: {e:?}"))?;
        // The server may send the descriptor as soon as allocation is requested.
        let receiver = Receiver::connect(&settings.path, connection.as_fd()).map_err(error)?;
        Ok(Self {
            connection,
            lifecycle,
            receiver,
            custody: CustodyWatch::default(),
            transaction: 1,
            deadline: now + TIMEOUT,
            topology: None,
            binding: None,
            delivery: Delivery::default(),
            indicators: None,
            running: None,
            lease,
            pending: None,
            relay,
            publication: Publication::default(),
            max_targets,
            max_candidate_bytes,
            max_actions,
        })
    }

    fn next(&mut self) -> Result<TransactionId, String> {
        let id = self.transaction;
        self.transaction = id.checked_add(1).ok_or("transaction exhausted")?;
        Ok(TransactionId::from_raw(id))
    }

    fn expiry(&self) -> Option<Instant> {
        let stage = match &self.running {
            Some(run) => run.worker.deadline(),
            None => Some(self.deadline),
        };
        [stage, self.custody.deadline(), self.publication.deadline()]
            .into_iter()
            .flatten()
            .min()
    }

    fn observe(
        &mut self,
        settings: &Settings,
        now: Instant,
        actions: &mut Vec<Action>,
    ) -> Result<(), String> {
        if self.expiry().is_some_and(|until| now >= until) {
            return Err("sheet service deadline expired".into());
        }
        self.receiver
            .check_live(self.connection.as_fd())
            .map_err(error)?;
        self.custody.observe(&self.connection)?;
        self.connection.dispatch(now, BUDGET).map_err(error)?;
        self.custody.observe(&self.connection)?;
        for _ in 0..64 {
            let Some((_, snapshot)) = self.connection.take_indicators().map_err(error)? else {
                break;
            };
            if snapshot.connection_epoch != self.connection.connection_epoch() {
                return Err("stale indicators".into());
            }
            if let Some(run) = &mut self.running {
                let (pixels, interaction) = panel::indicators(&mut run.model, &snapshot);
                run.redraw.dirty |= pixels || interaction;
            } else {
                self.indicators = Some(snapshot);
            }
        }
        self.outcomes(actions)?;
        for _ in 0..64 {
            let Some((tx, record)) = self.connection.take_content().map_err(error)? else {
                break;
            };
            let dispatch = self
                .lifecycle
                .dispatch(tx, record)
                .map_err(|e| format!("sheet lifecycle: {e:?}"))?;
            match dispatch.record {
                Record::OutputFacts(facts) if self.topology.is_none() => {
                    let [output] = facts.outputs.as_slice() else {
                        return Err("expected one panel output".into());
                    };
                    let request = panel::request(&settings.config, facts.grant, output, 1)?;
                    self.send(request)?;
                    self.topology = Some(facts.facts_generation);
                }
                Record::AllocationResult(a)
                    if self.binding.is_none() && a.allocation_request_id == 1 =>
                {
                    panel::check(&settings.config, &a, 1, settings.allowance)?;
                    self.binding = Some(Binding {
                        identity: RenderIdentity {
                            grant: a.grant,
                            output: a.output,
                            allocation: a.allocation,
                            scale_generation: a.scale_generation,
                        },
                        topology: self.topology.ok_or("allocation before output")?,
                        pixels: (a.pixel.width, a.pixel.height),
                        scale: f64::from(a.scale_numerator) / f64::from(a.scale_denominator),
                    });
                    self.publication.allocation = Some(a);
                    self.connection.begin_panel_sheet().map_err(error)?;
                }
                Record::FramePermit(p) => self.permit(p, now)?,
                Record::CandidateOutcome(o) => self.outcome(o, now, actions)?,
                Record::ResourceReleased(r) => self.retired(r.resource, r.reason)?,
                Record::Action(action) => {
                    self.input(&action, dispatch.action, now)?;
                    actions.push(Action::Input(action));
                }
                _ => return Err("unexpected sheet metadata or output change".into()),
            }
        }
        Ok(())
    }

    fn delivery(&mut self) -> Result<Option<(Binding, InitialClaim, SheetLayout)>, String> {
        if self.delivery.object.is_none() {
            self.delivery.object = self
                .receiver
                .receive(self.connection.as_fd())
                .map_err(error)?;
        }
        let Some(binding) = self.binding else {
            return Ok(None);
        };
        if self.delivery.layout.is_none() {
            self.delivery.layout = self.connection.take_panel_sheet_layout().map_err(error)?;
        }
        self.receiver
            .check_live(self.connection.as_fd())
            .map_err(error)?;
        Ok(self
            .delivery
            .check(binding)?
            .map(|(claim, layout)| (binding, claim, layout)))
    }

    pub fn turn(
        &mut self,
        settings: &Settings,
        now: Instant,
        actions: &mut Vec<Action>,
    ) -> Result<(), String> {
        crate::wait::live(self.relay.as_fd())?;
        if self.pending.is_none() {
            self.lease.check_owner()?;
        }
        self.observe(settings, now, actions)?;
        // A pending N keeps the SDK immediately ready even before FD delivery.
        // The initial draw is already dirty and reads the latest freshness.
        let redraw = self.connection.take_panel_sheet_redraw().is_some();
        if let Some(run) = &mut self.running {
            if redraw {
                run.redraw.request();
            }
            if let Some(draw) =
                run.turn(&mut self.connection, now, actions, &mut self.publication)?
            {
                self.copied(draw, now)?;
            }
            return Ok(());
        }
        if let Some((binding, sheet)) = self.confirmed()? {
            let epoch = binding.identity.grant.connection_epoch;
            let mut model = panel::model(
                &settings.config,
                &settings.theme,
                binding.identity.output.id,
                self.indicators.take().as_ref(),
            );
            model.epoch = epoch;
            let worker = SheetWorker::start(&settings.config, binding, sheet)?;
            self.running = Some(Running {
                worker,
                model,
                redraw: Redraw {
                    dirty: true,
                    retry: None,
                },
                phase: Phase::Opening,
                key: Key {
                    identity: binding.identity,
                    topology: binding.topology,
                    number: 0,
                    freshness: 0,
                },
                tick: now,
            });
        }
        Ok(())
    }

    pub fn watch<'a>(&'a self, wait: &mut Wait<'a>) -> Result<(), String> {
        wait.hangup(self.relay.as_fd());
        wait.wire(
            Some(self.connection.as_fd()),
            self.connection.io_interest().map_err(error)?,
        )?;
        wait.by(self.connection.wake_deadline());
        wait.verifier(
            self.lease.verifier.as_fd(),
            self.pending.as_ref().is_some_and(|p| p.exchange.writing()),
        );
        if let Some(fd) = self.receiver.socket() {
            wait.read(fd)
        }
        if let Some(run) = &self.running {
            wait.by(Some(run.tick));
            // A reply can be consumed before its eventfd notification arrives.
            // Only poll it in phases that can drain the worker mailbox.
            match run.phase {
                Phase::Opening | Phase::Drawing(_) | Phase::Releasing(_) => {
                    wait.read(run.worker.completion_fd());
                }
                Phase::Idle if self.publication.ready() => wait.by(run.redraw.retry),
                Phase::Idle | Phase::Offered => {}
            }
        }
        wait.by(self.expiry());
        Ok(())
    }
}

enum Phase {
    Opening,
    Idle,
    Drawing(Box<Model>),
    Offered,
    Releasing(Status),
}

#[derive(Default)]
struct Redraw {
    dirty: bool,
    retry: Option<Instant>,
}

impl Redraw {
    fn request(&mut self) {
        self.dirty = true;
        self.retry = None;
    }

    fn released(&mut self, status: Status, current: bool, now: Instant) {
        // A newer N already requests the latest model without this delay.
        if status == Status::Late && current {
            self.retry = Some(now + Duration::from_millis(100));
        }
    }

    fn take(&mut self, now: Instant) -> bool {
        if self.retry.is_some_and(|at| now < at) {
            return false;
        }
        let ready = self.dirty || self.retry.is_some();
        *self = Self::default();
        ready
    }
}

struct Running {
    worker: SheetWorker,
    model: Model,
    redraw: Redraw,
    phase: Phase,
    key: Key,
    tick: Instant,
}
impl Running {
    fn turn(
        &mut self,
        role: &mut ShellConnection,
        now: Instant,
        actions: &mut Vec<Action>,
        publication: &mut Publication,
    ) -> Result<Option<Draw>, String> {
        if now >= self.tick {
            self.redraw.dirty |= panel::tick(&mut self.model);
            self.tick = now + Duration::from_secs(1);
        }
        self.phase = match std::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Opening if self.worker.poll_ready()? => Phase::Idle,
            Phase::Drawing(model) => {
                if let Some((key, targets)) = self.worker.poll_draw()? {
                    if key != self.key {
                        return Err("sheet draw changed".into());
                    }
                    self.worker.offer(role, key)?;
                    actions.push(Action::Offered(key.number));
                    publication.offered(Draw { model, targets }, now)?;
                    Phase::Offered
                } else {
                    Phase::Drawing(model)
                }
            }
            Phase::Offered => {
                if let Some(release) = role.take_panel_sheet_release() {
                    let status = self.worker.release(release)?;
                    actions.push(Action::Released(self.key.number, status));
                    self.phase = Phase::Releasing(status);
                    return publication.released(status);
                }
                Phase::Offered
            }
            Phase::Releasing(status) if self.worker.poll_release()? => {
                self.redraw.released(
                    status,
                    role.panel_sheet_freshness() == Some(self.key.freshness),
                    now,
                );
                Phase::Idle
            }
            phase => phase,
        };
        if publication.ready() && matches!(self.phase, Phase::Idle) && self.redraw.take(now) {
            self.key.number = self
                .key
                .number
                .checked_add(1)
                .ok_or("offer number exhausted")?;
            self.key.freshness = role
                .panel_sheet_freshness()
                .ok_or("missing sheet freshness")?;
            self.worker.draw(self.key, self.model.clone())?;
            self.phase = Phase::Drawing(Box::new(self.model.clone()));
        }
        Ok(None)
    }
}

#[cfg(test)]
#[path = "../tests/support/role.rs"]
mod tests;
