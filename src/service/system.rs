//! Host figures from Sophia's services role, over their own connection. Losing
//! it hides the figures and leaves the panel running.
use super::*;
use crate::model::Volume;
use crate::update::{Msg, update};
use sophia_9p_client::{pipeline::Pipeline, records::Fid};
use sophia_service_client::{
    Error, Object, Session,
    protocol::{Action, BatteryFacts, NetworkFacts, Profile, State, SystemFacts},
};

/// What Sophia shows of the host now; `None` for each service it does not.
#[derive(Clone, Debug, Default, PartialEq)]
struct Facts {
    system: Option<SystemFacts>,
    battery: Option<BatteryFacts>,
    network: Option<NetworkFacts>,
    volume: Option<Volume>,
}

/// Session allows ten seconds from launch to negotiation.
const NEGOTIATION_MS: u64 = 10_000;
const TURN_BYTES: usize = 64 * 1024;

pub(crate) struct SystemReader {
    session: Session,
    origin: Instant,
    /// The newest change asked for while another was still on its way.
    wanted: Option<(u64, Action)>,
}

impl SystemReader {
    /// Take over an authenticated reader connection.
    pub(crate) fn new(role: Pipeline, root: Fid) -> Result<Self, String> {
        let session = Session::new(role, root, Profile::Reader, 0, NEGOTIATION_MS)
            .map_err(|error| error.to_string())?;
        Ok(Self {
            session,
            origin: Instant::now(),
            wanted: None,
        })
    }

    /// Do the ready I/O and return the current facts of each service.
    fn poll(&mut self) -> Result<Facts, String> {
        let now = self.origin.elapsed().as_millis() as u64;
        self.session
            .dispatch(now, TURN_BYTES)
            .map_err(|error| error.to_string())?;
        if let Some((target, action)) = self.wanted {
            match self.session.act(target, action, now) {
                Ok(()) => self.wanted = None,
                Err(Error::Busy) => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        let system = match self.session.system().map(|system| system.state) {
            Some(State::Available(facts)) => Some(facts),
            _ => None,
        };
        let battery = match self.session.battery().map(|battery| battery.state) {
            Some(State::Available(facts)) => Some(facts),
            _ => None,
        };
        let network = match self.session.network().map(|network| network.state) {
            Some(State::Available(facts)) => Some(facts),
            _ => None,
        };
        let volume = self
            .session
            .volume()
            .and_then(|object| match &object.state {
                State::Available(facts) => Some(Volume {
                    target: object.target_generation,
                    facts: facts.clone(),
                }),
                _ => None,
            });
        Ok(Facts {
            system,
            battery,
            network,
            volume,
        })
    }

    /// The newest versions of the panel's settings and the session's theme.
    fn documents(&self) -> [Option<(u64, &[u8])>; 2] {
        [self.session.settings(), self.session.theme()].map(|object| match object {
            Some(Object {
                state: State::Available(contents),
                ..
            }) => Some((contents.version, contents.bytes)),
            _ => None,
        })
    }

    /// Sent at the next turn, once. A newer choice replaces one still waiting.
    pub(super) fn change_volume(&mut self, target: u64, action: Action) {
        self.wanted = Some((target, action));
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        let at = self.session.next_wake()?;
        self.origin.checked_add(Duration::from_millis(at))
    }

    /// What to wait for, or `None` when there is work to do first.
    pub(super) fn interest(&self) -> Option<libc::pollfd> {
        let interest = self.session.io_interest().ok()?;
        let fd = self.session.fd().filter(|_| !interest.immediate)?;
        Some(crate::wake::interest(
            fd,
            if interest.readable { libc::POLLIN } else { 0 }
                | if interest.writable { libc::POLLOUT } else { 0 },
        ))
    }
}

impl<R: ContentRenderer> ShellService<R> {
    /// Show this connection's figures from now on.
    pub(crate) fn attach_system(&mut self, reader: SystemReader) {
        self.system = Some(reader);
    }

    pub(super) fn observe_system(&mut self) {
        let Some(reader) = &mut self.system else {
            return;
        };
        let facts = reader.poll().unwrap_or_else(|error| {
            eprintln!("lom_system schema=1 status=ended reason={error:?}");
            self.system = None;
            Facts::default()
        });
        if !self.live_model_inputs() {
            return;
        }
        if let Some(reader) = &self.system {
            let [settings, theme] = reader.documents();
            if let Some(document) = self.configuration.offer(settings, theme) {
                self.configure(document);
            }
        }
        for panel in &mut self.panels {
            panel.dirty |= observe(&mut panel.model, &facts);
        }
    }
}

/// Apply the facts, reporting whether the panel looks different.
fn observe(model: &mut Model, facts: &Facts) -> bool {
    if model.system == facts.system
        && model.battery == facts.battery
        && model.network == facts.network
        && model.volume == facts.volume
    {
        return false;
    }
    let mut next = model.clone();
    update(&mut next, Msg::System(facts.system));
    update(&mut next, Msg::Battery(facts.battery));
    update(&mut next, Msg::Network(facts.network));
    update(&mut next, Msg::Volume(facts.volume.clone()));
    let changed = !crate::modules::same_panel_pixels(model, &next);
    *model = next;
    changed
}

#[cfg(test)]
#[path = "../../tests/support/service_system.rs"]
mod tests;
