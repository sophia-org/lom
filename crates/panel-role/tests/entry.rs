#![cfg(all(target_os = "linux", feature = "experimental-panel-sheet"))]
#![forbid(unsafe_code)]

use std::{io::ErrorKind, os::unix::net::UnixListener, process::Command};

#[test]
fn entry_rejects_ordinary_and_environment_launches_without_connecting() {
    let path = std::env::temp_dir().join(format!("lom-closed-{}", std::process::id()));
    let socket = UnixListener::bind(&path).unwrap();
    socket.set_nonblocking(true).unwrap();
    let pin_error = lom::render::panel::OwnerKey::pinned().err();
    for (args, environment, reason) in [
        (
            &[][..],
            false,
            pin_error
                .as_deref()
                .unwrap_or("missing protected launch channel"),
        ),
        (
            &[][..],
            true,
            pin_error
                .as_deref()
                .unwrap_or("invalid SOPHIA_LAUNCH_AUTH_FD"),
        ),
        (&["--serve"][..], true, "no arguments accepted"),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lom-panel-sheet"));
        command.env_clear().args(args);
        if environment {
            command
                .env("SOPHIA_SHELL_9P_SOCKET", &path)
                .env("SOPHIA_SHELL_CONFIG", &path)
                .env("SOPHIA_LAUNCH_AUTH_FD", "invalid")
                .env("SOPHIA_SHELL_GPU_MODE", "direct")
                .env("SOPHIA_PANEL_OWNER_PUBLIC_KEY", "00".repeat(32));
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(
            output.stderr,
            format!("lom-panel-sheet: {reason}\n").as_bytes()
        );
        assert_eq!(socket.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
    std::fs::remove_file(path).unwrap();
}
