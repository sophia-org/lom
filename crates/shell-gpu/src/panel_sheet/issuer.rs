//! The only production route from a Session object to a worker input.
use super::{SessionSheet, SheetLayout};
use crate::GpuGrant;
use ed25519_dalek::{Signature, VerifyingKey};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{SeekFrom, fstat, fstatfs, seek},
    net::{SendFlags, send},
    rand::{GetRandomFlags, getrandom},
};
use std::os::fd::{BorrowedFd, OwnedFd};

/// Login owner pinned into this build. Never read a key from process settings.
pub struct OwnerKey(VerifyingKey);

/// One hello on one live Session. No caller-supplied nonce or reusable receipt.
pub struct SessionIssuer {
    key: OwnerKey,
    hello: [u8; 76],
    session: OwnedFd,
    grant: GpuGrant,
}

fn error(e: rustix::io::Errno) -> String {
    e.to_string()
}

fn live(session: &OwnedFd) -> Result<(), String> {
    let mut watch = [PollFd::new(session, PollFlags::IN)];
    if poll(&mut watch, Some(&Timespec::default())).map_err(error)? != 0 {
        return Err("sheet Session retired".into());
    }
    Ok(())
}

impl OwnerKey {
    /// Refuse a missing, malformed or weak public pin before adopting any channel.
    pub fn pinned() -> Result<Self, String> {
        Self::parse(option_env!("SOPHIA_PANEL_OWNER_PUBLIC_KEY").ok_or("missing panel owner pin")?)
    }

    fn parse(text: &str) -> Result<Self, String> {
        let invalid = "invalid panel owner pin";
        if text.len() != 64
            || !text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(invalid.into());
        }
        let mut bytes = [0; 32];
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).map_err(|_| invalid)?;
        }
        let key = VerifyingKey::from_bytes(&bytes).map_err(|_| invalid)?;
        if key.is_weak() {
            return Err(invalid.into());
        }
        Ok(Self(key))
    }

    /// Send exactly one hello. No response is expected before authenticated attach.
    pub fn begin(
        self,
        verifier: BorrowedFd<'_>,
        session: OwnedFd,
        grant: GpuGrant,
    ) -> Result<SessionIssuer, String> {
        if fstatfs(&session).map_err(error)?.f_type as u64 != 0x50494446 || grant.epoch == 0 {
            return Err("invalid panel launch identity".into());
        }
        live(&session)?;
        let stat = fstat(&session).map_err(error)?;
        let mut hello = [0; 76];
        hello[..4].copy_from_slice(b"LOM1");
        if getrandom(&mut hello[4..36], GetRandomFlags::empty()).map_err(error)? != 32 {
            return Err("short panel nonce".into());
        }
        for (word, value) in hello[36..].chunks_exact_mut(8).zip([
            stat.st_dev,
            stat.st_ino,
            grant.epoch,
            u64::from(grant.device_major),
            u64::from(grant.device_minor),
        ]) {
            word.copy_from_slice(&value.to_le_bytes());
        }
        // A short write on the fresh stream abandons this launch, never resends.
        if send(verifier, &hello, SendFlags::DONTWAIT | SendFlags::NOSIGNAL).map_err(error)?
            != hello.len()
        {
            return Err("short panel owner hello".into());
        }
        Ok(SessionIssuer {
            key: self,
            hello,
            session,
            grant,
        })
    }
}

impl SessionIssuer {
    fn verify(
        &self,
        object: &OwnedFd,
        discovery: &[u8; 128],
        layout: &SheetLayout,
        signature: &[u8; 64],
    ) -> Result<(), String> {
        let stat = fstat(object).map_err(error)?;
        let mut transcript = [0; 221];
        transcript[..76].copy_from_slice(&self.hello);
        transcript[76..84].copy_from_slice(&stat.st_dev.to_le_bytes());
        transcript[84..92].copy_from_slice(&stat.st_ino.to_le_bytes());
        transcript[92..220].copy_from_slice(discovery);
        transcript[220] = b'Y';
        self.key
            .0
            .verify_strict(&transcript, &Signature::from_bytes(signature))
            .map_err(|_| "invalid panel owner signature")?;
        let word =
            |i: usize| u64::from_le_bytes(discovery[8 + i * 8..16 + i * 8].try_into().unwrap());
        if &discovery[..8] != b"SS1D\x80\0\0\0"
            || word(0) != self.grant.epoch
            || layout.render != (self.grant.device_major, self.grant.device_minor)
            || word(8) != u64::from(layout.pixels.0)
            || word(9) != u64::from(layout.pixels.1)
            || word(10) != u64::from(layout.render.0)
            || word(11) != u64::from(layout.render.1)
            || word(12) != layout.pitch
            || word(13) != layout.bytes
            || word(14) != u64::from(layout.fourcc)
            || layout.fourcc != u32::from_le_bytes(*b"XR24")
            || (layout.modifier, layout.planes, layout.offset) != (0, 1, 0)
            || seek(object, SeekFrom::End(0)).map_err(error)? != layout.bytes
        {
            return Err("signed panel allocation mismatch".into());
        }
        live(&self.session)
    }

    /// Consume one owner verdict for the held object and exact r17 discovery.
    pub fn issue(
        self,
        object: OwnedFd,
        discovery: &[u8; 128],
        layout: SheetLayout,
        signature: &[u8; 64],
    ) -> Result<SessionSheet, String> {
        self.verify(&object, discovery, &layout, signature)?;
        // SAFETY: the pinned owner signs only this launch's retained, idle allocation
        // after checking the protected client and live Session. Its exclusive interval
        // starts before Y. Session waits for I and the matching offer before access,
        // and completes foreign access before releasing that exact offer.
        Ok(unsafe { SessionSheet::from_session(object, layout, self.grant) })
    }
}

#[cfg(test)]
#[path = "../../tests/support/panel_issuer.rs"]
mod tests;
