//! The claim identifies a proposal. Only the issuer can authorize first use.
use super::*;
use std::task::Poll;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct InitialClaim {
    pub(super) dev: u64,
    pub(super) ino: u64,
    pub(super) discovery: [u8; 128],
}

impl InitialClaim {
    pub(super) fn new(fd: &OwnedFd, l: Layout) -> Result<Self, String> {
        let stat = rustix::fs::fstat(fd).map_err(error)?;
        // SDK67b checks every SS1D word, including zero extension of u32s.
        let mut discovery = [0; 128];
        discovery[..4].copy_from_slice(b"SS1D");
        discovery[4..8].copy_from_slice(&128u32.to_le_bytes());
        let words = [
            l.grant.connection_epoch,
            l.grant.content_grant_epoch,
            l.topology,
            l.output.id,
            l.output.generation,
            l.allocation.id,
            l.allocation.generation,
            l.scale_generation,
            l.width.into(),
            l.height.into(),
            l.render_major.into(),
            l.render_minor.into(),
            l.pitch.into(),
            l.bytes,
            l.fourcc.into(),
        ];
        for (chunk, value) in discovery[8..].chunks_exact_mut(8).zip(words) {
            chunk.copy_from_slice(&value.to_le_bytes());
        }
        Ok(Self {
            dev: stat.st_dev,
            ino: stat.st_ino,
            discovery,
        })
    }
}

pub(super) struct Pending {
    pub(super) exchange: confirmation::Exchange<SessionSheet>,
    claim: InitialClaim,
}

impl Role {
    pub(super) fn confirmed(&mut self) -> Result<Option<(Binding, SessionSheet)>, String> {
        if self.pending.is_none() {
            let Some((binding, claim, layout)) = self.delivery()? else {
                return Ok(None);
            };
            let lease = &self.lease;
            if binding.identity.grant.connection_epoch != lease.grant.epoch
                || layout.render != (lease.grant.device_major, lease.grant.device_minor)
            {
                return Err("sheet does not match protected GPU grant".into());
            }
            lease.role.check_role(&self.connection)?;
            crate::wait::live(self.relay.as_fd())?;
            self.pending = Some(Pending {
                exchange: confirmation::Exchange::new(&claim),
                claim,
            });
        }
        let mut pending = self.pending.take().unwrap();
        let binding = self.binding.ok_or("missing initial allocation")?;
        let result = pending
            .exchange
            .poll(self.lease.verifier.as_fd(), |signature| {
                let (claim, layout) = self.delivery.check(binding)?.ok_or("lost initial sheet")?;
                if claim != pending.claim {
                    return Err("initial sheet changed".into());
                }
                self.receiver
                    .check_live(self.connection.as_fd())
                    .map_err(error)?;
                crate::wait::live(self.relay.as_fd())?;
                self.lease.role.check_role(&self.connection)?;
                if Instant::now() >= self.deadline {
                    return Err("sheet service deadline expired".into());
                }
                let issue = self.lease.issue.take().ok_or("sheet lease spent")?;
                let fd = self.delivery.object.take().unwrap();
                self.delivery.layout = None;
                match issue {
                    Issuer::Owner(issuer) => issuer.issue(fd, &claim.discovery, layout, signature),
                    #[cfg(test)]
                    Issuer::Supplied(issue) => issue(
                        &self.connection,
                        binding,
                        fd,
                        layout,
                        self.lease.grant.clone(),
                    ),
                }
            })?;
        match result {
            Poll::Ready(sheet) => Ok(Some((binding, sheet))),
            Poll::Pending => {
                self.pending = Some(pending);
                Ok(None)
            }
        }
    }
}
