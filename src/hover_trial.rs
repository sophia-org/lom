//! Trial only, never merged: measures the delay from a click to a changed picture.
//!
//! A comment in the panel configuration turns it on, because the sandbox passes
//! nothing else through: `// hover-trial <bar|popout|both> [busy] [delay]`.

use crate::model::Model;
use std::{
    sync::OnceLock,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Cell {
    /// A click on the bar changes the bar.
    Bar,
    /// A click in the popout changes the popout.
    Popout,
    /// A click in the popout changes both pictures.
    Both,
}

#[derive(Clone, Copy)]
pub(crate) struct Trial {
    pub(crate) cell: Cell,
    pub(crate) busy: bool,
    pub(crate) delay: bool,
}

static TRIAL: OnceLock<Trial> = OnceLock::new();
/// The newest click the model holds, and the newest one the last raster shows.
static LATEST: AtomicU64 = AtomicU64::new(0);
static DRAWN: AtomicU64 = AtomicU64::new(0);

fn parse(source: &str) -> Result<Option<Trial>, String> {
    let Some(words) = source
        .lines()
        .find_map(|line| line.strip_prefix("// hover-trial "))
    else {
        return Ok(None);
    };
    let mut words = words.split_whitespace();
    let mut trial = Trial {
        cell: match words.next() {
            Some("bar") => Cell::Bar,
            Some("popout") => Cell::Popout,
            Some("both") => Cell::Both,
            other => return Err(format!("unknown hover trial cell {other:?}")),
        },
        busy: false,
        delay: false,
    };
    for word in words {
        match word {
            "busy" => trial.busy = true,
            "delay" => trial.delay = true,
            other => return Err(format!("unknown hover trial switch {other}")),
        }
    }
    Ok(Some(trial))
}

pub(crate) fn configure(source: &str) -> Result<(), String> {
    if let Some(trial) = parse(source)? {
        let _ = TRIAL.set(trial);
    }
    Ok(())
}

pub(crate) fn get() -> Option<Trial> {
    TRIAL.get().copied()
}

/// Swap two colors, so every click gives a picture that differs from the last.
pub(crate) fn change_look(model: &mut Model) {
    let style = &mut model.theme.defaults;
    std::mem::swap(&mut style.background, &mut style.selected);
}

pub(crate) fn accepted(event: u64) {
    LATEST.store(event, Relaxed);
}

pub(crate) fn drawing() {
    DRAWN.store(LATEST.load(Relaxed), Relaxed);
}

pub(crate) fn drawn() -> u64 {
    DRAWN.load(Relaxed)
}

pub(crate) fn wait_before_painting() {
    if get().is_some_and(|trial| trial.delay) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(crate) fn record(fields: std::fmt::Arguments<'_>) {
    if get().is_none() {
        return;
    }
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `now` is a valid out-pointer for the duration of the call.
    let failed = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut now) } != 0;
    assert!(!failed, "a trial needs CLOCK_MONOTONIC");
    let usec = now.tv_sec * 1_000_000 + now.tv_nsec / 1_000;
    use std::io::Write;
    let line = format!("hover_trial schema=1 {fields} monotonic_usec={usec}\n");
    let _ = std::io::stderr().lock().write_all(line.as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_cell_and_switches_from_one_comment() {
        assert!(parse("version 1\n").unwrap().is_none());
        let trial = parse("version 1\n// hover-trial both busy\n")
            .unwrap()
            .unwrap();
        assert!(trial.cell == Cell::Both && trial.busy && !trial.delay);
        assert!(parse("// hover-trial bar delya\n").is_err());
        assert!(parse("// hover-trial\n").unwrap().is_none());
    }
}
