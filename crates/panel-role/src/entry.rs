//! One inherited launch. No standalone mode or alternate owner path.
use super::{
    Action, ProtectedLaunch, RestrictedRole, Service, Settings, SocketId, error,
    role::{Issuer, Lease},
};
use lom::{
    cli,
    config::Renderer,
    render::{GpuGrant, panel::OwnerKey},
};
use std::{
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixStream,
    },
    path::Path,
};

const OWNER: &str = "/run/sophia-panel/owner.sock";

/// Start only the protected no-argument executable.
pub fn run_entry() -> Result<(), String> {
    if std::env::args_os().nth(1).is_some() {
        return Err("no arguments accepted".into());
    }
    let key = OwnerKey::pinned()?;
    cli::with_sheet_startup(|relay, cancel| {
        let launch = admit(key, relay)?;
        run_admitted(launch, cancel, |_| {})
    })
}

fn admit(key: OwnerKey, relay: UnixStream) -> Result<ProtectedLaunch, String> {
    let (path, config, theme) = cli::settings()?;
    if config.renderer != Renderer::Gpu {
        return Err("sheet launch requires the GPU renderer".into());
    }
    let settings = Settings {
        path: path.into(),
        config,
        theme,
        allowance: cli::allowance()?,
    };
    let epoch = std::env::var("SOPHIA_SHELL_GPU_GRANT_EPOCH")
        .ok()
        .and_then(|v| v.parse().ok())
        .ok_or("missing or invalid GPU grant epoch")?;
    // A proposal until both r17 and the signed owner decision bind this grant.
    let grant = GpuGrant::from_environment(epoch)?;
    let role = RestrictedRole::connect(&settings.path)?;
    let session = lom::panel_sheet::launch_session(role.as_fd(), relay.as_fd()).map_err(error)?;
    let verifier = cli::sheet_stream(Path::new(OWNER)).map_err(error)?;
    let issuer = key.begin(verifier.as_fd(), session, grant.clone())?;
    let lease = Lease::new(
        SocketId::read(role.as_fd())?,
        SocketId::read(relay.as_fd())?,
        grant,
        Issuer::Owner(Box::new(issuer)),
        verifier,
    )?;
    Ok(ProtectedLaunch {
        role,
        relay,
        settings,
        lease,
    })
}

pub(super) fn run_admitted(
    launch: ProtectedLaunch,
    cancel: BorrowedFd<'_>,
    observe: impl FnMut(Action),
) -> Result<(), String> {
    Service::from_protected_launch(launch)?.run(cancel, observe)
}
