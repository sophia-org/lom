//! No Session. Check the worker loan against an exclusively owned launch file.
#![cfg(feature = "experimental-panel-pull")]
use sophia_image_producer::{ExclusivePanel, PanelLoans};
use std::{
    fs::File,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::FileExt,
    },
};

fn fixed(bytes: usize) -> File {
    // SAFETY: constant name and a fresh owned descriptor on success.
    let fd = unsafe {
        libc::memfd_create(
            c"panel".as_ptr(),
            libc::MFD_ALLOW_SEALING | libc::MFD_CLOEXEC,
        )
    };
    assert!(fd >= 3);
    // SAFETY: the freshly created fd is owned exactly once.
    let file = unsafe { File::from_raw_fd(fd) };
    file.set_len(bytes as u64).unwrap();
    // SAFETY: fd remains open and the third argument contains only seal flags.
    assert_eq!(
        unsafe {
            libc::fcntl(
                fd,
                libc::F_ADD_SEALS,
                libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL,
            )
        },
        0
    );
    file
}

#[test]
fn single_worker_and_exact_source() {
    let short = fixed(ExclusivePanel::CAPACITY - 1);
    let file = fixed(ExclusivePanel::CAPACITY);
    let other = fixed(ExclusivePanel::CAPACITY);
    let bind = |file: &File| {
        // SAFETY: each private test descriptor is mapped once. No concurrent access.
        unsafe { ExclusivePanel::inherit(file.as_raw_fd()) }.map(PanelLoans::new)
    };
    assert!(bind(&short).is_err());
    let mut loans = bind(&file).unwrap();
    let mut wrong = bind(&other).unwrap();
    let mut foreign = wrong.lend(4).unwrap();
    let n = 1366 * 38 * 4;
    assert!(loans.lend(0).is_none());
    assert!(loans.lend(ExclusivePanel::CAPACITY + 4).is_none());
    let mut payload = loans.lend(n).unwrap();
    assert!(loans.lend(n).is_none());
    assert!(!loans.reclaim(&mut foreign));
    assert!(!wrong.reclaim(&mut payload));
    let mut payload = std::thread::spawn(move || {
        let pixels = payload.pixels_mut().unwrap();
        assert_eq!(pixels.len(), n);
        pixels.fill(197);
        payload
    })
    .join()
    .unwrap();
    assert!(loans.reclaim(&mut payload));
    assert!(payload.pixels_mut().is_err());
    let mut bytes = vec![0; n + 1];
    file.read_exact_at(&mut bytes, 0).unwrap();
    assert!(bytes[..n].iter().all(|b| *b == 197));
    assert_eq!(bytes[n], 0);
    drop(loans.lend(n).unwrap());
    assert!(loans.lend(n).is_none());
}

#[test]
fn protected_entry_refuses_unbound_start_and_legacy_flags() {
    for args in [
        &["--serve"][..],
        &["--serve", "--frame-protocol", "legacy"],
        &["--serve", "--renderer", "gpu"],
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_lom-pull"))
            .env_clear()
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let expected = if args.len() == 1 {
            "SOPHIA_LAUNCH_AUTH_FD"
        } else {
            "usage:"
        };
        assert!(String::from_utf8_lossy(&output.stderr).contains(expected));
    }
}
