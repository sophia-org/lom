//! Adopt the supervisor's exclusive generation channel before opening a role.
use crate::service::SystemReader;
use sophia_9p_client::pipeline::Pipeline;
use sophia_launch_client::{Authenticated, Client};
use sophia_shell_client::{ShellClientOptions, ShellConnection};
use std::{ffi::OsStr, os::fd::FromRawFd, os::unix::net::UnixStream, path::Path, time::Duration};

/// Parse the exclusive launch channel number without adopting it.
pub fn descriptor(value: &OsStr) -> Result<i32, String> {
    let value = value.to_str().ok_or("non-UTF-8 SOPHIA_LAUNCH_AUTH_FD")?;
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err("invalid SOPHIA_LAUNCH_AUTH_FD".into());
    }
    value
        .parse::<i32>()
        .ok()
        .filter(|fd| *fd >= 3)
        .ok_or_else(|| "SOPHIA_LAUNCH_AUTH_FD must name a non-stdio descriptor".into())
}

pub(super) fn adopt(fd: i32) -> Result<UnixStream, String> {
    // The launch contract transfers this fd exclusively to the process.
    // Validate before opening anything that could reuse a closed descriptor.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags < 0 {
        return Err(format!(
            "launch channel: {}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: the validated inherited fd is exclusively owned by this startup
    // path. The environment advertises custody, never principal authority.
    let stream = unsafe { UnixStream::from_raw_fd(fd) };
    if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
        return Err(format!(
            "launch channel CLOEXEC: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(stream)
}

pub(super) fn connect(
    path: impl AsRef<Path>,
    options: ShellClientOptions,
    mut stopping: impl FnMut() -> bool,
) -> Result<(ShellConnection, Option<Pipeline>), String> {
    let Some(value) = std::env::var_os("SOPHIA_LAUNCH_AUTH_FD") else {
        if options.minimum_revision == 19 {
            return Err("pull requires a protected relay".into());
        }
        // Supplied standalone conformance transport only. Protected Session
        // launches always provision the channel; no error reaches this branch.
        return ShellConnection::connect_files(path, options)
            .map(|connection| (connection, None))
            .map_err(|error| error.to_string());
    };
    let relay = adopt(descriptor(&value)?)?;
    if stopping() {
        return Err("shell stopping".into());
    }
    #[cfg(feature = "experimental-panel-transfer")]
    let role = if options == sophia_shell_client::panel_trial::options(options.handshake_timeout) {
        crate::panel_stream::connect(path.as_ref())
    } else {
        UnixStream::connect(path)
    };
    #[cfg(not(feature = "experimental-panel-transfer"))]
    let role = UnixStream::connect(path);
    let role = role.map_err(|error| error.to_string())?;
    #[cfg(feature = "experimental-panel-pull")]
    let _pins = if options.minimum_revision == 19 {
        use std::os::fd::{AsFd, AsRawFd};
        // SAFETY: geteuid has no arguments or preconditions.
        let uid = unsafe { libc::geteuid() };
        Some(
            sophia_image_producer::PullSource::session_pins(role.as_fd(), relay.as_raw_fd(), uid)
                .map_err(|e| format!("panel Session identity: {e}"))?,
        )
    } else {
        None
    };
    let auth = Client::with_timeout(role, relay, b"shell", b"bar", options.handshake_timeout)
        .map_err(|error| error.to_string())?;
    let admitted = complete(auth, stopping)?;
    let connection = ShellConnection::from_attached(admitted.role, admitted.root, options)
        .map_err(|error| error.to_string())?;
    Ok((connection, Some(admitted.relay)))
}

/// Sign in as a reader of host services over the launch channel the panel has
/// finished with. A failed conversation leaves `relay` empty.
pub(super) fn system_reader(
    path: impl AsRef<Path>,
    relay: &mut Option<Pipeline>,
    stopping: impl FnMut() -> bool,
) -> Result<SystemReader, String> {
    let role = UnixStream::connect(path).map_err(|error| error.to_string())?;
    let channel = relay.take().ok_or("no launch channel")?;
    let auth = Client::over_relay(role, channel, b"service", b"reader")
        .map_err(|error| error.to_string())?;
    let admitted = complete(auth, stopping)?;
    *relay = Some(admitted.relay);
    SystemReader::new(admitted.role, admitted.root)
}

fn complete(mut auth: Client, mut stopping: impl FnMut() -> bool) -> Result<Authenticated, String> {
    while !auth.ready() {
        if stopping() {
            return Err("shell stopping".into());
        }
        auth.poll().map_err(|error| error.to_string())?;
        if !auth.ready() {
            auth.wait_for_io(Duration::from_millis(50))
                .map_err(|error| error.to_string())?;
        }
    }
    if stopping() {
        return Err("shell stopping".into());
    }
    auth.into_authenticated().map_err(|error| error.to_string())
}

#[cfg(test)]
#[path = "../../tests/support/authentication.rs"]
mod tests;

#[cfg(feature = "experimental-panel-pull")]
pub(super) fn panel_source() -> Result<sophia_image_producer::ExclusivePanel, String> {
    let get =
        |name: &str| descriptor(&std::env::var_os(name).ok_or_else(|| format!("missing {name}"))?);
    let relay = get("SOPHIA_LAUNCH_AUTH_FD")?;
    let fd = get("SOPHIA_PIXEL_SOURCE_FD")?;
    // SAFETY: these no-argument checks borrow the inherited descriptors before
    // any sockets or worker threads can reuse missing numbers.
    if fd == relay
        || unsafe { libc::fcntl(relay, libc::F_GETFD) } < 0
        || unsafe { libc::fcntl(fd, libc::F_GETFD) } < 0
    {
        return Err("invalid panel launch descriptors".into());
    }
    // SAFETY: the protected launcher supplies a dedicated initialized source,
    // never reads while painting, and retains no other writer. No fork or
    // second mapping. The service hands it back only after the worker returns.
    unsafe { sophia_image_producer::ExclusivePanel::inherit(fd) }
        .map_err(|e| format!("panel source: {e}"))
}
