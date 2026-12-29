//! Private panel entry. No ordinary shell or standalone fallback.
#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    let result = lom_panel_role::run_entry();
    #[cfg(not(target_os = "linux"))]
    let result: Result<(), String> = Err("Linux required".into());

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lom-panel-sheet: {error}");
            ExitCode::from(2)
        }
    }
}
