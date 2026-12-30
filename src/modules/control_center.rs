//! The control center: system use, network, battery, sound and the
//! calendar in one popout.
//! Like the volume popout, its rows are both the view and the click targets.
use super::volume_popout::{Cell, Fill, WIDTH, levels};
use crate::{
    model::{Model, ModuleId},
    update::Msg,
};
use chrono::Datelike;

/// Choosing a device stays in the volume popout, so there are never more than
/// 16 rows, which fit a small output, nor more targets than that popout has.
pub(crate) fn rows(owner: ModuleId, model: &Model) -> Vec<Vec<Cell>> {
    let line = |text: String| {
        vec![Cell {
            text,
            width: WIDTH,
            fill: Fill::Plain,
            message: None,
        }]
    };
    let button = |text: &str, message| Cell {
        text: text.into(),
        width: 32,
        fill: Fill::Plain,
        message: Some(message),
    };
    let heading = |text: String, width| Cell {
        text,
        width,
        fill: Fill::Plain,
        message: None,
    };
    let icons = model.config.icons;
    let today = model.time.date_naive();
    let mut rows = vec![vec![
        heading(today.format("%A %-d %B %Y").to_string(), WIDTH - 32),
        button("×", Msg::Dismiss(owner)),
    ]];
    let system = model.system.as_ref();
    let system = system.and_then(|facts| super::system(facts, icons));
    rows.push(line(
        system.unwrap_or_else(|| "System use unavailable".into()),
    ));
    let network = model.network.as_ref();
    let network = network.map(|facts| super::network(facts, icons));
    rows.push(line(
        network.unwrap_or_else(|| "Network unavailable".into()),
    ));
    // Many hosts have no battery, so that is not worth a line.
    let battery = model.battery.as_ref();
    rows.extend(
        battery
            .and_then(|facts| super::battery(facts, icons))
            .map(line),
    );
    let sound = model.volume.as_ref().map(|volume| levels(owner, volume));
    match sound.filter(|rows| !rows.is_empty()) {
        Some(sound) => rows.extend(sound),
        None => rows.push(line("Sound unavailable".into())),
    }
    rows.push(vec![
        button("‹", Msg::CalendarStep(owner, -1)),
        heading(model.month.format("%B %Y").to_string(), WIDTH - 64),
        button("›", Msg::CalendarStep(owner, 1)),
    ]);
    let day = |at: usize, text: String, fill| Cell {
        text,
        // Seven columns do not divide the width evenly.
        width: if at == 6 { WIDTH - 6 * 45 } else { 45 },
        fill,
        message: None,
    };
    let names = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
    let names = names.into_iter().enumerate();
    rows.push(
        names
            .map(|(at, name)| day(at, name.into(), Fill::Plain))
            .collect(),
    );
    for week in super::calendar(model.month).chunks(7) {
        let days = week.iter().enumerate().map(|(at, date)| {
            let shown = date.filter(|date| date.month() == model.month.month());
            let fill = if shown == Some(today) {
                Fill::Active
            } else {
                Fill::Plain
            };
            let text = shown.map_or(String::new(), |date| format!("{:>2}", date.day()));
            day(at, text, fill)
        });
        rows.push(days.collect());
    }
    rows
}

#[cfg(test)]
#[path = "../../tests/support/control_center.rs"]
mod tests;
