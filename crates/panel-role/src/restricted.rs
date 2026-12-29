//! The metadata channel is restricted before its first possible inbound byte.
use super::{Client, UnixStream, error};
use std::{
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
};

pub(super) struct RestrictedRole {
    stream: UnixStream,
    path: PathBuf,
}

impl RestrictedRole {
    pub(super) fn connect(path: &Path) -> Result<Self, String> {
        if !path.is_absolute() {
            return Err("protected role path must be absolute".into());
        }
        Ok(Self {
            stream: lom::cli::sheet_stream(path).map_err(error)?,
            path: path.to_owned(),
        })
    }

    pub(super) fn into_client(self, path: &Path, relay: UnixStream) -> Result<Client, String> {
        if self.path.as_os_str() != path.as_os_str() {
            return Err("protected role path changed".into());
        }
        Client::new(self.stream, relay, b"shell", b"bar", 0, 5000).map_err(error)
    }
}

impl AsFd for RestrictedRole {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }
}
