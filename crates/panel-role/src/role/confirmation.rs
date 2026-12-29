//! Single initial exchange on the launch owner's private stream.
use super::*;
use rustix::{
    io::Errno,
    net::{RecvFlags, SendFlags, recv, send},
};
use std::{os::fd::BorrowedFd, task::Poll};

impl Lease {
    pub(crate) fn watch_owner<'a>(&'a self, wait: &mut Wait<'a>) {
        wait.read(self.verifier.as_fd());
    }

    pub(crate) fn check_owner(&self) -> Result<(), String> {
        quiet(self.verifier.as_fd())
    }

    // The caller must already trust this exclusive owner and nonblocking issuer.
    // A positive decision only lets the issuer try the original handoff.
    pub(crate) fn new(
        role: crate::SocketId,
        relay: crate::SocketId,
        grant: GpuGrant,
        issue: Issuer,
        verifier: crate::UnixStream,
    ) -> Result<Self, String> {
        let id = crate::SocketId::read(verifier.as_fd())?;
        if id == role || id == relay {
            return Err("verifier must be a separate channel".into());
        }
        quiet(verifier.as_fd())?;
        Ok(Self {
            role,
            relay,
            grant,
            issue: Some(issue),
            verifier,
        })
    }
}

pub(super) fn quiet(fd: BorrowedFd<'_>) -> Result<(), String> {
    match recv(fd, &mut [0], RecvFlags::DONTWAIT | RecvFlags::PEEK) {
        Err(Errno::AGAIN) => Ok(()),
        Ok((0, _)) => Err("verifier closed".into()),
        Ok(_) => Err("unexpected verifier data".into()),
        Err(e) => Err(error(e)),
    }
}

pub(super) enum Exchange<T> {
    Claim([u8; 144], usize),
    Probe,
    Witness,
    Decision([u8; 65], usize),
    Accept(T),
    Refuse,
    Spent,
}

impl<T> Exchange<T> {
    pub(super) fn new(claim: &InitialClaim) -> Self {
        let mut bytes = [0; 144];
        bytes[..8].copy_from_slice(&claim.dev.to_le_bytes());
        bytes[8..16].copy_from_slice(&claim.ino.to_le_bytes());
        bytes[16..].copy_from_slice(&claim.discovery);
        Self::Claim(bytes, 0)
    }

    pub(super) fn writing(&self) -> bool {
        matches!(
            self,
            Self::Claim(..) | Self::Witness | Self::Accept(_) | Self::Refuse
        )
    }

    pub(super) fn poll(
        &mut self,
        fd: BorrowedFd<'_>,
        issue: impl FnOnce(&[u8; 64]) -> Result<T, String>,
    ) -> Result<Poll<T>, String> {
        let state = std::mem::replace(self, Self::Spent);
        let next = match state {
            Self::Probe => {
                let mut bytes = [0; 2];
                match recv(fd, &mut bytes, RecvFlags::DONTWAIT) {
                    Err(Errno::AGAIN) => Self::Probe,
                    Err(e) => return Err(error(e)),
                    Ok((0, _)) => return Err("verifier closed".into()),
                    Ok((1, _)) if bytes[0] == b'P' => {
                        quiet(fd)?;
                        Self::Witness
                    }
                    _ => return Err("invalid verifier probe".into()),
                }
            }
            Self::Decision(mut bytes, used) => {
                match recv(fd, &mut bytes[used..], RecvFlags::DONTWAIT) {
                    Err(Errno::AGAIN) => Self::Decision(bytes, used),
                    Err(e) => return Err(error(e)),
                    Ok((0, _)) => return Err("verifier closed".into()),
                    Ok((n, _)) => match (bytes[0], used + n) {
                        (b'N', 1) => {
                            quiet(fd)?;
                            Self::Refuse
                        }
                        (b'Y', 65) => {
                            quiet(fd)?;
                            Self::Accept(issue(bytes[1..].try_into().unwrap())?)
                        }
                        (b'Y', count) => Self::Decision(bytes, count),
                        _ => return Err("invalid verifier decision".into()),
                    },
                }
            }
            Self::Spent => return Err("confirmation spent".into()),
            Self::Claim(bytes, sent) => {
                let sent = sent + write(fd, &bytes[sent..])?;
                if sent == bytes.len() {
                    Self::Probe
                } else {
                    Self::Claim(bytes, sent)
                }
            }
            Self::Witness => {
                if write(fd, b"W")? == 1 {
                    Self::Decision([0; 65], 0)
                } else {
                    Self::Witness
                }
            }
            Self::Accept(sheet) => {
                if write(fd, b"I")? == 1 {
                    return Ok(Poll::Ready(sheet));
                }
                Self::Accept(sheet)
            }
            Self::Refuse => {
                if write(fd, b"R")? == 1 {
                    return Err("initial confirmation refused".into());
                }
                Self::Refuse
            }
        };
        *self = next;
        Ok(Poll::Pending)
    }
}

fn write(fd: BorrowedFd<'_>, bytes: &[u8]) -> Result<usize, String> {
    quiet(fd)?;
    match send(fd, bytes, SendFlags::DONTWAIT | SendFlags::NOSIGNAL) {
        Err(Errno::AGAIN) => Ok(0),
        Err(e) => Err(error(e)),
        Ok(0) => Err("verifier write failed".into()),
        Ok(n) => Ok(n),
    }
}
