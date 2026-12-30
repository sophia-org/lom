//! Coalesced worker notifications and deadline-bounded owner waits.
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, mpsc::SyncSender};
use std::time::Duration;

/// A nonblocking socket pair, which every Unix has: readable once notified.
pub(crate) struct Wake {
    reader: UnixStream,
    writer: UnixStream,
}

impl Wake {
    pub(crate) fn new() -> io::Result<Self> {
        let (reader, writer) = UnixStream::pair()?;
        reader.set_nonblocking(true)?;
        writer.set_nonblocking(true)?;
        Ok(Self { reader, writer })
    }

    pub(crate) fn notify(&self) -> io::Result<()> {
        match (&self.writer).write_all(&[1]) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()), // Already readable.
            result => result,
        }
    }

    pub(crate) fn clear(&self) -> io::Result<()> {
        let mut pending = [0; 64];
        loop {
            match (&self.reader).read(&mut pending) {
                // A short read may still leave a newer notice, so read until empty.
                Ok(1..) => continue,
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Err(error) => match error.kind() {
                    io::ErrorKind::Interrupted => continue,
                    io::ErrorKind::WouldBlock => return Ok(()),
                    _ => return Err(error),
                },
            }
        }
    }
}

impl AsFd for Wake {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.reader.as_fd()
    }
}

/// Drop the sender before notifying, including on a worker panic.
pub(crate) struct Sender<T> {
    sender: Option<SyncSender<T>>,
    wake: Arc<Wake>,
}

impl<T> Sender<T> {
    pub(crate) fn new(sender: SyncSender<T>, wake: Arc<Wake>) -> Self {
        Self {
            sender: Some(sender),
            wake,
        }
    }
    pub(crate) fn send(&self, value: T) -> Result<(), String> {
        self.sender
            .as_ref()
            .expect("live sender")
            .send(value)
            .map_err(|_| "worker receiver closed".to_string())?;
        self.wake
            .notify()
            .map_err(|error| format!("worker wake: {error}"))
    }
}

impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        drop(self.sender.take());
        let _ = self.wake.notify();
    }
}

pub(crate) fn interest(fd: BorrowedFd<'_>, events: i16) -> libc::pollfd {
    libc::pollfd {
        fd: fd.as_raw_fd(),
        events,
        revents: 0,
    }
}

#[cfg(not(target_vendor = "apple"))]
fn poll(fds: &mut [libc::pollfd], timeout: Option<Duration>) -> libc::c_int {
    let time = timeout.map(|duration| libc::timespec {
        tv_sec: duration.as_secs().min(i64::MAX as u64) as libc::time_t,
        tv_nsec: duration.subsec_nanos().into(),
    });
    // SAFETY: fds and the optional timeout remain valid for this synchronous call.
    unsafe {
        libc::ppoll(
            fds.as_mut_ptr(),
            fds.len() as libc::nfds_t,
            time.as_ref().map_or(std::ptr::null(), |value| value),
            std::ptr::null(),
        )
    }
}

/// Apple has no `ppoll`. Round up, so a deadline is never reported early.
#[cfg(target_vendor = "apple")]
fn poll(fds: &mut [libc::pollfd], timeout: Option<Duration>) -> libc::c_int {
    let millis = timeout.map_or(-1, |duration| {
        i32::try_from(duration.as_nanos().div_ceil(1_000_000)).unwrap_or(i32::MAX)
    });
    // SAFETY: fds remain valid for this synchronous call.
    unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, millis) }
}

/// Returns true for readiness or interruption, false for an expired timeout.
pub(crate) fn wait(fds: &mut [libc::pollfd], timeout: Option<Duration>) -> Result<bool, String> {
    let result = poll(fds, timeout);
    if result < 0 {
        let error = io::Error::last_os_error();
        if error.kind() == io::ErrorKind::Interrupted {
            return Ok(true);
        }
        return Err(format!("owner readiness wait: {error}"));
    }
    if fds.iter().any(|fd| fd.revents & libc::POLLNVAL != 0) {
        return Err("owner readiness descriptor became invalid".into());
    }
    Ok(result != 0)
}
