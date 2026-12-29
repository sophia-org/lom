//! Keep the launch and role descriptors private, even during readiness waits.
use super::{Duration, Instant, error};
use rustix::event::{PollFd, PollFlags as Flags, Timespec, poll};
use sophia_9p_client::pipeline::IoInterest;
use std::os::fd::BorrowedFd;
pub(super) fn live(fd: BorrowedFd<'_>) -> Result<(), String> {
    let mut fds = [PollFd::from_borrowed_fd(fd, Flags::RDHUP)];
    if poll(&mut fds, Some(&Timespec::default())).map_err(error)? != 0 {
        return Err("launch relay closed".into());
    }
    Ok(())
}
pub(super) struct Wait<'a> {
    fds: Vec<PollFd<'a>>,
    timeout: Duration,
}
impl<'a> Wait<'a> {
    pub fn new(timeout: Duration) -> Self {
        Self {
            fds: Vec::with_capacity(5),
            timeout,
        }
    }
    pub fn by(&mut self, at: Option<Instant>) {
        if let Some(at) = at {
            self.timeout = self
                .timeout
                .min(at.saturating_duration_since(Instant::now()))
        }
    }
    pub fn hangup(&mut self, fd: BorrowedFd<'a>) {
        self.fds.push(PollFd::from_borrowed_fd(fd, Flags::RDHUP))
    }
    pub fn read(&mut self, fd: BorrowedFd<'a>) {
        self.fds.push(PollFd::from_borrowed_fd(fd, Flags::IN))
    }
    pub fn verifier(&mut self, fd: BorrowedFd<'a>, writing: bool) {
        let mut flags = Flags::IN | Flags::RDHUP;
        if writing {
            flags |= Flags::OUT;
        }
        self.fds.push(PollFd::from_borrowed_fd(fd, flags));
    }
    pub fn wire(&mut self, fd: Option<BorrowedFd<'a>>, interest: IoInterest) -> Result<(), String> {
        let mut flags = Flags::RDHUP;
        if interest.readable {
            flags |= Flags::IN
        }
        if interest.writable {
            flags |= Flags::OUT
        }
        if interest.immediate {
            self.timeout = Duration::ZERO
        }
        self.fds.push(PollFd::from_borrowed_fd(
            fd.ok_or("missing role socket")?,
            flags,
        ));
        Ok(())
    }
    pub fn sleep(mut self, cancel: Option<BorrowedFd<'a>>) -> Result<bool, String> {
        let index = self.fds.len();
        if let Some(fd) = cancel {
            self.fds
                .push(PollFd::from_borrowed_fd(fd, Flags::IN | Flags::RDHUP));
        }
        let timeout = Timespec::try_from(self.timeout).map_err(error)?;
        match poll(&mut self.fds, Some(&timeout)) {
            Ok(_) => Ok(self
                .fds
                .get(index)
                .is_some_and(|fd| !fd.revents().is_empty())),
            Err(rustix::io::Errno::INTR) => Ok(false),
            Err(e) => Err(error(e)),
        }
    }
}
