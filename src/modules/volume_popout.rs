//! The volume popout as rows of cells. The view and the click targets both come
//! from here, so a cell always does what it shows.
use crate::{
    model::{ModuleId, Volume},
    update::Msg,
};
use sophia_service_client::protocol::{Action, Change, Direction, Endpoint};

/// Popout content width in logical pixels.
pub(crate) const WIDTH: u32 = 320;
/// Height of one row, and the space below it.
pub(crate) const ROW: (u32, u32) = (24, 4);
/// The most click targets that a popout uses, so that the panel's own always fit
/// beside them: two levels in fine steps with six devices, two mutes and a close.
pub(crate) const MAX_TARGETS: usize = 49;
const FEW_DEVICES: usize = 6;

/// How a cell is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fill {
    Plain,
    /// The part of a level that is not reached, or a button.
    Raised,
    /// The part of a level that is reached.
    Active,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cell {
    pub(crate) text: String,
    pub(crate) width: u32,
    pub(crate) fill: Fill,
    pub(crate) message: Option<Msg>,
}

/// shortcut: a level is set by clicking one of its steps, because Sophia reports
/// clicks to a shell but no drag; replace the steps when it reports positions.
pub(crate) fn rows(owner: ModuleId, volume: &Volume) -> Vec<Vec<Cell>> {
    build(owner, volume, true)
}

/// Levels and mutes alone, for a popout that has its own close button.
pub(crate) fn levels(owner: ModuleId, volume: &Volume) -> Vec<Vec<Cell>> {
    build(owner, volume, false)
}

fn build(owner: ModuleId, volume: &Volume, whole: bool) -> Vec<Vec<Cell>> {
    let facts = &volume.facts;
    // With one default for both directions, one list chooses it.
    let listed = |endpoint: &Endpoint, linked: bool| {
        whole && endpoint.can_set_default && endpoint.devices.len() > 1 && !linked
    };
    let sides = [
        ("Speakers", Direction::Output, &facts.output, false),
        ("Microphone", Direction::Input, &facts.input, facts.linked),
    ];
    let devices: usize = sides
        .iter()
        .filter(|(_, _, endpoint, linked)| listed(endpoint, *linked))
        .map(|(_, _, endpoint, _)| endpoint.devices.len())
        .sum();
    let steps = if devices <= FEW_DEVICES { 20 } else { 10 };

    let mut rows = Vec::new();
    for (title, direction, endpoint, linked) in sides {
        let Some(default) = endpoint.default else {
            continue;
        };
        let change = |device, change| {
            let action = Action {
                direction,
                device,
                change,
            };
            Some(Msg::ChangeVolume(owner, volume.target, action))
        };
        let muted = endpoint.muted == Some(true);
        let level = endpoint.level_permille;
        let percent = level.map_or(String::new(), |level| format!(" {}%", (level + 5) / 10));
        let mut heading = vec![Cell {
            text: format!("{title}{percent}"),
            width: WIDTH - 104,
            fill: Fill::Plain,
            message: None,
        }];
        heading.push(Cell {
            text: match (endpoint.can_set_mute, muted) {
                (true, true) => "Unmute".into(),
                (true, false) => "Mute".into(),
                (false, true) => "Muted".into(),
                (false, false) => String::new(),
            },
            width: 72,
            fill: if endpoint.can_set_mute {
                Fill::Raised
            } else {
                Fill::Plain
            },
            message: endpoint
                .can_set_mute
                .then(|| change(default, Change::Mute(!muted)))
                .flatten(),
        });
        // Only the first heading closes the popout.
        let closes = whole && rows.is_empty();
        heading.push(Cell {
            text: if closes { "×" } else { "" }.into(),
            width: 32,
            fill: Fill::Plain,
            message: closes.then_some(Msg::Dismiss(owner)),
        });
        rows.push(heading);
        if let Some(level) = level {
            let step = 1000 / steps;
            rows.push(
                (1..=steps)
                    .map(|at| Cell {
                        text: String::new(),
                        width: WIDTH / u32::from(steps),
                        fill: if !muted && level + step / 2 >= at * step {
                            Fill::Active
                        } else {
                            Fill::Raised
                        },
                        message: endpoint
                            .can_set_level
                            .then(|| change(default, Change::Level(at * step)))
                            .flatten(),
                    })
                    .collect(),
            );
        }
        if listed(endpoint, linked) {
            rows.extend(endpoint.devices.iter().map(|device| {
                let chosen = device.id == default;
                vec![Cell {
                    text: format!("{} {}", if chosen { "●" } else { "○" }, device.name),
                    width: WIDTH,
                    fill: Fill::Plain,
                    message: (!chosen)
                        .then(|| change(device.id, Change::Default))
                        .flatten(),
                }]
            }));
        }
    }
    rows
}

#[cfg(test)]
#[path = "../../tests/support/volume_popout.rs"]
mod tests;
