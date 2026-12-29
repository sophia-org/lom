//! Private r17 service and signed panel entry.
#![cfg(all(target_os = "linux", feature = "experimental-panel-sheet"))]
#![warn(missing_docs)]
#![forbid(unsafe_code)]

mod entry;
mod restricted;
mod role;
mod wait;
pub use entry::run_entry;
use lom::config::{PanelConfig, Renderer, Theme};
use restricted::RestrictedRole;
use role::Role;
use sophia_9p_client::pipeline::Pipeline;
use sophia_launch_client::Client;
use sophia_shell_client::{
    Connecting,
    panel_sheet::{self, Status},
};
use sophia_shell_protocol::ContentAction;
use std::{
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    time::{Duration, Instant},
};
use wait::Wait;

const TIMEOUT: Duration = Duration::from_secs(5);
const BUDGET: usize = 64 * 1024;

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Observations for the entry loop. None confer presentation or release authority.
#[derive(Debug)]
pub enum Action {
    /// A final host decision on a submitted candidate.
    Publication(sophia_shell_protocol::ContentCandidateOutcome),
    /// Matched response to an indicator activation, including refusals.
    Activation(sophia_shell_protocol::ShellIndicatorActivationOutcome),
    /// Observed input. Only a separate activation outcome confirms success.
    Input(ContentAction),
    /// One fence-completed offer entered the SDK queue.
    Offered(u64),
    /// Session returned this exact offer.
    Released(u64, Status),
}

struct Settings {
    path: PathBuf,
    config: PanelConfig,
    theme: Theme,
    allowance: u32,
}

/// One protected shell/bar launch.
///
/// The login owner must independently authenticate the supervisor, client and
/// Session, bind these exclusive channels and fixed settings to that launch,
/// and provide the same generation's direct GPU grant and object lease.
/// The issuer must record both socket identities while retaining exclusive
/// ownership through handoff. Socket identity alone cannot prove authority.
/// The role connector disables incoming rights before connect. Only the
/// protected sibling socket may deliver a sheet.
pub struct ProtectedLaunch {
    role: RestrictedRole,
    relay: UnixStream,
    settings: Settings,
    lease: role::Lease,
}

#[derive(Debug, PartialEq, Eq)]
struct SocketId(u64, u64);

impl SocketId {
    fn read(socket: std::os::fd::BorrowedFd<'_>) -> Result<Self, String> {
        let stat = rustix::fs::fstat(socket).map_err(error)?;
        Ok(Self(stat.st_dev, stat.st_ino))
    }
}

struct Attaching {
    connect: Connecting,
    relay: Pipeline,
    lease: role::Lease,
}

enum Stage {
    Launch(Box<Client>, role::Lease),
    Attach(Box<Attaching>),
    Live(Box<Role>),
}

/// Single-owner loop. A failed turn drops both channels and retires the worker.
pub struct Service {
    settings: Settings,
    origin: Instant,
    stage: Option<Stage>,
}

impl Service {
    /// Consume both channels and the single-use authority together.
    pub fn from_protected_launch(launch: ProtectedLaunch) -> Result<Self, String> {
        let ProtectedLaunch {
            role,
            relay,
            settings,
            lease,
        } = launch;
        if !settings.path.is_absolute()
            || settings.config.renderer != Renderer::Gpu
            || settings.allowance == 0
            || lease.grant.epoch == 0
        {
            return Err("invalid protected sheet settings".into());
        }
        lom::runtime::validate_theme(&settings.config, &settings.theme)?;
        // Check before SDK ownership. Generic pipeline borrows allow only
        // readiness monitoring. The SDK moves both channels through Attach.
        if lease.role == lease.relay
            || lease.role != SocketId::read(role.as_fd())?
            || lease.relay != SocketId::read(relay.as_fd())?
        {
            return Err("protected launch channels changed".into());
        }
        lom::panel_sheet::check_launch_peer(role.as_fd(), relay.as_fd())
            .map_err(|_| "protected launch peer mismatch")?;
        for stream in [role.as_fd(), relay.as_fd()] {
            rustix::io::fcntl_setfd(stream, rustix::io::FdFlags::CLOEXEC).map_err(error)?;
        }
        let origin = Instant::now();
        let auth = role.into_client(&settings.path, relay)?;
        Ok(Self {
            settings,
            origin,
            stage: Some(Stage::Launch(Box::new(auth), lease)),
        })
    }

    /// Own the service until cancellation or a terminal error.
    ///
    /// Supply a dedicated cancellation descriptor. Readability or peer closure
    /// stops the service without consuming the signal. Cancellation wins over
    /// simultaneous work. The observer receives each completed turn in order
    /// and must return promptly. Dropping the owner never implies release.
    pub fn run(
        mut self,
        cancel: BorrowedFd<'_>,
        mut observe: impl FnMut(Action),
    ) -> Result<(), String> {
        let mut maximum = Duration::ZERO;
        loop {
            if self.wait_inner(maximum, Some(cancel))? {
                return Ok(());
            }
            for action in self.dispatch()? {
                observe(action);
            }
            maximum = TIMEOUT;
        }
    }

    /// Retire the worker and close both channels without assuming release.
    pub fn stop(&mut self) {
        self.stage = None;
    }

    /// Perform one bounded, nonblocking turn. Errors are terminal.
    pub fn dispatch(&mut self) -> Result<Vec<Action>, String> {
        self.dispatch_at(Instant::now())
    }

    fn dispatch_at(&mut self, now: Instant) -> Result<Vec<Action>, String> {
        let ms = now.saturating_duration_since(self.origin).as_millis() as u64;
        let mut actions = Vec::new();
        let stage = self.stage.take().ok_or("sheet service stopped")?;
        self.stage = Some(match stage {
            Stage::Launch(mut auth, lease) => {
                lease.check_owner()?;
                auth.dispatch(ms, BUDGET).map_err(error)?;
                if auth.ready() {
                    let admitted = auth.into_authenticated().map_err(error)?;
                    let connect = Connecting::attached(
                        admitted.role,
                        admitted.root,
                        panel_sheet::options(TIMEOUT),
                        ms,
                        ms + 5000,
                    )
                    .map_err(error)?;
                    Stage::Attach(Box::new(Attaching {
                        connect,
                        relay: admitted.relay,
                        lease,
                    }))
                } else {
                    Stage::Launch(auth, lease)
                }
            }
            Stage::Attach(mut pending) => {
                pending.lease.check_owner()?;
                wait::live(pending.relay.as_fd())?;
                pending.connect.dispatch(ms, BUDGET).map_err(error)?;
                if let Some(connection) = pending.connect.take_connection() {
                    Stage::Live(Box::new(Role::new(
                        connection,
                        &self.settings,
                        now,
                        pending.lease,
                        pending.relay,
                    )?))
                } else {
                    Stage::Attach(pending)
                }
            }
            Stage::Live(mut role) => {
                role.turn(&self.settings, now, &mut actions)?;
                Stage::Live(role)
            }
        });
        Ok(actions)
    }

    /// Wait only for current interests, SDK deadlines or the entry's own bound.
    pub fn wait(&mut self, maximum: Duration) -> Result<(), String> {
        let result = self.wait_inner(maximum, None).map(|_| ());
        if result.is_err() {
            self.stop();
        }
        result
    }

    fn wait_inner(
        &self,
        maximum: Duration,
        cancel: Option<BorrowedFd<'_>>,
    ) -> Result<bool, String> {
        let mut wait = Wait::new(maximum);
        match self.stage.as_ref().ok_or("sheet service stopped")? {
            Stage::Launch(auth, lease) => {
                lease.watch_owner(&mut wait);
                wait.wire(auth.role_fd(), auth.role_interest())?;
                wait.wire(auth.relay_fd(), auth.relay_interest())?;
                wait.by(auth
                    .next_wake()
                    .map(|t| self.origin + Duration::from_millis(t)));
            }
            Stage::Attach(pending) => {
                pending.lease.watch_owner(&mut wait);
                wait.hangup(pending.relay.as_fd());
                let connect = &pending.connect;
                wait.wire(connect.fd(), connect.io_interest().map_err(error)?)?;
                wait.by(connect
                    .wake_deadline()
                    .map(|t| self.origin + Duration::from_millis(t)));
            }
            Stage::Live(role) => role.watch(&mut wait)?,
        }
        wait.sleep(cancel)
    }
}
