//! One private sheet worker per launch. Only the owner runs the protocol.
use super::{GPU_JOB_TIMEOUT, GPU_STARTUP_TIMEOUT, RenderIdentity};
use crate::{
    config::{PanelConfig, Renderer},
    model::Model,
    ui::{ContentTargetLayout, PreviewDriver, PreviewScene},
    wake::{Sender, Wake},
};
use sophia_shell_client::{
    ShellConnection,
    panel_sheet::{Offer, Release, Status},
};
use std::{
    os::fd::{AsFd, BorrowedFd},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    time::Instant,
};

/// Immutable acknowledged panel allocation and output facts.
#[derive(Clone, Copy)]
pub struct Binding {
    /// Exact connection, grant, output, allocation and scale generation.
    pub identity: RenderIdentity,
    /// Output facts generation.
    pub topology: u64,
    /// Physical panel size.
    pub pixels: (u32, u32),
    /// Acknowledged scale.
    pub scale: f64,
}

/// One increasing offer within this sheet's lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// Exact allocation lifetime.
    pub identity: RenderIdentity,
    /// Output facts generation.
    pub topology: u64,
    /// Unique increasing offer number.
    pub number: u64,
    /// Freshness latched when drawing started.
    pub freshness: u64,
}

trait Panel {
    type Loan;
    fn render(&mut self, scene: &mut PreviewScene) -> Result<Self::Loan, String>;
    fn release(&mut self, loan: &Self::Loan) -> Result<(), String>;
}

enum Command {
    Draw(Key, Box<Model>),
    Release(Key),
}
enum Reply {
    Ready,
    Drawn(Key, Vec<ContentTargetLayout>),
    Released(Key),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Opening,
    Idle,
    Drawing,
    Loaned,
    Releasing,
    Stopped,
}

/// Dedicated sheet mailbox. No ordinary renderer or CPU submission interface.
pub struct SheetWorker {
    wake: Arc<Wake>,
    requests: SyncSender<Command>,
    replies: Receiver<Result<Reply, String>>,
    binding: Binding,
    key: Key,
    outstanding: Option<(Key, Offer, bool)>,
    state: State,
    deadline: Option<Instant>,
}

pub use sophia_shell_gpu::panel_sheet::{OwnerKey, SessionIssuer, SessionSheet, SheetLayout};
use sophia_shell_gpu::panel_sheet::{SheetLoan, WorkerPanel};

impl Panel for WorkerPanel {
    type Loan = SheetLoan;
    fn render(&mut self, scene: &mut PreviewScene) -> Result<SheetLoan, String> {
        self.render(&mut scene.scene)
    }
    fn release(&mut self, loan: &SheetLoan) -> Result<(), String> {
        self.release(loan)
    }
}

fn serve<B: Panel>(
    mut panel: B,
    binding: Binding,
    rx: Receiver<Command>,
    tx: &Sender<Result<Reply, String>>,
) -> Result<(), String> {
    let (width, height) = binding.pixels;
    let mut host: Option<PreviewDriver> = None;
    let mut loan = None;
    tx.send(Ok(Reply::Ready))?;
    while let Ok(command) = rx.recv() {
        let reply = match command {
            Command::Draw(key, model) if loan.is_none() => {
                let driver = match &mut host {
                    Some(driver) => {
                        driver.reconcile_model(*model);
                        driver
                    }
                    None => host.insert(PreviewDriver::new(
                        *model,
                        width,
                        height,
                        binding.scale,
                        false,
                    )?),
                };
                let (mut scene, targets) = driver.scene_and_targets();
                loan = Some((key, panel.render(&mut scene)?));
                Reply::Drawn(key, targets)
            }
            Command::Release(key) => {
                let (expected, token) = loan.as_ref().ok_or("no outstanding sheet")?;
                if key != *expected {
                    return Err("worker sheet loan changed".into());
                }
                panel.release(token)?;
                loan = None;
                Reply::Released(key)
            }
            Command::Draw(..) => return Err("outstanding sheet loan".into()),
        };
        tx.send(Ok(reply))?;
    }
    Ok(())
}

impl SheetWorker {
    /// Start the launch's only sheet worker. Device startup and import run there.
    pub fn start(
        config: &PanelConfig,
        binding: Binding,
        sheet: SessionSheet,
    ) -> Result<Self, String> {
        static STARTED: AtomicBool = AtomicBool::new(false);
        Self::spawn(config, binding, &STARTED, move || {
            sheet.open(binding.identity.grant.connection_epoch, binding.pixels)
        })
    }
    fn spawn<B: Panel>(
        config: &PanelConfig,
        binding: Binding,
        once: &AtomicBool,
        open: impl FnOnce() -> Result<B, String> + Send + 'static,
    ) -> Result<Self, String> {
        let id = binding.identity;
        let (width, height) = binding.pixels;
        if config.renderer != Renderer::Gpu
            || !(0.5..=4.0).contains(&binding.scale)
            || !(1..=8192).contains(&width)
            || !(1..=4096).contains(&height)
            || [
                binding.topology,
                id.grant.connection_epoch,
                id.grant.content_grant_epoch,
                id.output.id,
                id.output.generation,
                id.allocation.id,
                id.allocation.generation,
                id.scale_generation,
            ]
            .contains(&0)
        {
            return Err("expected a current GPU panel allocation".into());
        }
        if once.swap(true, Ordering::Relaxed) {
            return Err("sheet startup already attempted".into());
        }
        let wake = Arc::new(Wake::new().map_err(|e| e.to_string())?);
        let (requests, rx) = mpsc::sync_channel(1);
        let (tx, replies) = mpsc::sync_channel(1);
        let tx = Sender::new(tx, wake.clone());
        std::thread::Builder::new()
            .name("lom-sheet".into())
            .spawn(move || {
                if let Err(error) = open().and_then(|panel| serve(panel, binding, rx, &tx)) {
                    let _ = tx.send(Err(error));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            wake,
            requests,
            replies,
            binding,
            key: Key {
                identity: binding.identity,
                topology: binding.topology,
                number: 0,
                freshness: 0,
            },
            outstanding: None,
            state: State::Opening,
            deadline: Some(Instant::now() + GPU_STARTUP_TIMEOUT),
        })
    }
    /// Monitor for reply or thread exit while a deadline is active.
    pub fn completion_fd(&self) -> BorrowedFd<'_> {
        self.wake.as_fd()
    }
    /// Poll by this deadline even without a wake.
    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    fn send(&mut self, command: Command, state: State) -> Result<(), String> {
        if self.requests.try_send(command).is_err() {
            self.state = State::Stopped;
            return Err("sheet worker unavailable".into());
        }
        self.state = state;
        self.deadline = Some(Instant::now() + GPU_JOB_TIMEOUT);
        Ok(())
    }
    fn poll(&mut self, expected: State) -> Result<Option<Reply>, String> {
        if self.state != expected {
            return Err("wrong sheet worker phase".into());
        }
        self.state = State::Stopped;
        let deadline = self.deadline.take().ok_or("missing sheet deadline")?;
        self.wake.clear().map_err(|e| e.to_string())?;
        let reply = self.replies.try_recv();
        if Instant::now() >= deadline {
            return Err("sheet worker expired".into());
        }
        match reply {
            Ok(result) => result.map(Some),
            Err(TryRecvError::Empty) => {
                self.state = expected;
                self.deadline = Some(deadline);
                Ok(None)
            }
            Err(TryRecvError::Disconnected) => Err("sheet worker stopped".into()),
        }
    }
    /// Poll for completion of admission and import.
    pub fn poll_ready(&mut self) -> Result<bool, String> {
        match self.poll(State::Opening)? {
            None => Ok(false),
            Some(Reply::Ready) => {
                self.state = State::Idle;
                Ok(true)
            }
            _ => Err("missing sheet admission".into()),
        }
    }
    /// Queue one draw for the bound panel only.
    pub fn draw(&mut self, key: Key, model: Model) -> Result<(), String> {
        if self.state != State::Idle
            || self.key.number.checked_add(1) != Some(key.number)
            || key.freshness < self.key.freshness
            || key.identity != self.binding.identity
            || key.topology != self.binding.topology
            || model.config.renderer != Renderer::Gpu
            || model.popout.is_some()
            || model.output != key.identity.output.id
            || model.epoch != key.identity.grant.connection_epoch
        {
            return Err("sheet draw mismatches allocation or current loan".into());
        }
        self.send(Command::Draw(key, Box::new(model)), State::Drawing)?;
        self.key = key;
        Ok(())
    }
    /// Collect only a fence-completed draw and its matching hit targets.
    pub fn poll_draw(&mut self) -> Result<Option<(Key, Vec<ContentTargetLayout>)>, String> {
        match self.poll(State::Drawing)? {
            None => Ok(None),
            Some(Reply::Drawn(key, targets)) if key == self.key => {
                self.state = State::Loaned;
                Ok(Some((key, targets)))
            }
            _ => Err("missing sheet draw".into()),
        }
    }
    /// Owner side only. Queue a completed draw with its original freshness.
    pub fn offer(&mut self, role: &mut ShellConnection, key: Key) -> Result<(), String> {
        let freshness = key.freshness;
        if role.connection_epoch() != key.identity.grant.connection_epoch
            || self.state != State::Loaned
            || self.key != key
            || self.outstanding.is_some()
        {
            return Err("no completed draw to offer".into());
        }
        let current = role
            .panel_sheet_freshness()
            .ok_or("sheet freshness unavailable")?;
        let superseded = freshness < current;
        let offer = if superseded {
            role.offer_superseded_panel_sheet(key.number, freshness)
        } else {
            role.offer_panel_sheet(key.number, freshness)
        }
        .map_err(|e| e.to_string())?;
        self.outstanding = Some((key, offer, superseded));
        Ok(())
    }

    /// Only the owner of the exact SDK offer may retire the corresponding loan.
    ///
    /// ```compile_fail
    /// use lom::render::panel::{Key, SheetWorker};
    /// fn forged(worker: &mut SheetWorker, key: Key) { let _ = worker.release(key); }
    /// ```
    pub fn release(&mut self, release: Release) -> Result<Status, String> {
        let (key, offer, superseded) = self.outstanding.take().ok_or("missing sheet offer")?;
        if !offer.matches(&release)
            || release.number() != key.number
            || release.freshness() != key.freshness
            || (superseded && release.status() != Status::Withdrawn)
        {
            self.state = State::Stopped;
            return Err("wrong sheet release or superseded status".into());
        }
        self.release_key(key)?;
        Ok(release.status())
    }

    fn release_key(&mut self, key: Key) -> Result<(), String> {
        if self.state != State::Loaned || self.key != key {
            return Err("wrong or stale sheet release".into());
        }
        self.send(Command::Release(key), State::Releasing)
    }
    /// Poll for retirement of the GPU token before accepting another draw.
    pub fn poll_release(&mut self) -> Result<bool, String> {
        match self.poll(State::Releasing)? {
            None => Ok(false),
            Some(Reply::Released(key)) if key == self.key => {
                self.state = State::Idle;
                Ok(true)
            }
            _ => Err("missing sheet release".into()),
        }
    }
}
#[cfg(test)]
#[path = "../../../tests/support/sheet_worker.rs"]
mod tests;
