//! Trial only, never merged: measures the delay from a click to a changed picture.
//!
//! A comment in the panel configuration turns it on, because the sandbox passes
//! nothing else through: `// hover-trial <bar|popout|both> [busy] [delay<ms>]`.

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
    pub(crate) delay: Duration,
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
        delay: Duration::ZERO,
    };
    for word in words {
        match word {
            "busy" => trial.busy = true,
            other => {
                trial.delay = other
                    .strip_prefix("delay")
                    .and_then(|ms| ms.parse().ok())
                    .map(Duration::from_millis)
                    .ok_or_else(|| format!("unknown hover trial switch {other}"))?;
            }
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

/// The same month a year away and back: new days, but every button stays put.
pub(crate) fn change_days(model: &mut Model) {
    let year = chrono::Months::new(12);
    let next = if model.month > model.time.date_naive() {
        model.month.checked_sub_months(year)
    } else {
        model.month.checked_add_months(year)
    };
    model.month = next.expect("the trial's fixed date has neighbours");
}

/// A fixed date, so the layout is the same on every day of measuring.
pub(crate) fn fixed_time() -> Option<chrono::DateTime<chrono::FixedOffset>> {
    get().map(|_| {
        chrono::DateTime::parse_from_rfc3339("2026-12-15T06:00:00+00:00")
            .expect("a constant date is valid")
    })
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
    if let Some(trial) = get() {
        std::thread::sleep(trial.delay);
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
        assert!(trial.cell == Cell::Both && trial.busy && trial.delay.is_zero());
        let trial = parse("// hover-trial bar delay120").unwrap().unwrap();
        assert_eq!(trial.delay, Duration::from_millis(120));
        assert!(parse("// hover-trial bar delya\n").is_err());
        assert!(parse("// hover-trial\n").unwrap().is_none());
    }
}
