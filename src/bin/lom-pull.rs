//! One protected CPU panel with a retained SP1 source.
fn main() -> Result<(), String> {
    if !std::env::args_os().skip(1).eq(["--serve"]) {
        return Err("usage: lom-pull --serve".into());
    }
    // SAFETY: the protected entry owns the inherited source from startup.
    unsafe { lom::cli::run_pull() }
}
