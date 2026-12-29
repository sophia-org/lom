//! Private, transfer-only entry for the one- or two-output rehearsal.
use std::process::ExitCode;
fn main() -> ExitCode {
    match lom::cli::run_panel_trial(std::env::args_os().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(2),
    }
}
