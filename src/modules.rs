//! Pure module projections shared by views and behavioral tests.

use crate::{
    config::ModuleConfig,
    model::{Model, Workspace},
};
use chrono::{Datelike, Days, NaiveDate};
use sophia_service_client::protocol::{BatteryFacts, BatteryFlow, SystemFacts, Usage, VolumeFacts};

/// Return name-sorted workspace entries after this module's filtering.
pub fn workspaces<'a>(model: &'a Model, config: &ModuleConfig) -> Vec<(&'a Workspace, String)> {
    let mut entries: Vec<_> = model
        .workspaces
        .entries
        .iter()
        .filter(|entry| {
            (config.all_monitors || entry.output == model.output)
                && !config.hidden.contains(&entry.name)
        })
        .map(|entry| {
            (
                entry,
                config.names.get(&entry.name).unwrap_or(&entry.name).clone(),
            )
        })
        .collect();
    entries.sort_by(
        |(left, a), (right, b)| match (a.parse::<u64>(), b.parse::<u64>()) {
            (Ok(a), Ok(b)) => a.cmp(&b).then(left.id.cmp(&right.id)),
            (Ok(_), Err(_)) => std::cmp::Ordering::Less,
            (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
            _ => a.cmp(b).then(left.id.cmp(&right.id)),
        },
    );
    entries
}

/// Host figures as text. A figure the host could not measure is left out, as is
/// swap on a host without any; `None` means nothing is left to show.
pub fn system(facts: &SystemFacts) -> Option<String> {
    let share = |usage: Usage| {
        (usage.total_bytes != 0)
            .then(|| u128::from(usage.used_bytes) * 100 / u128::from(usage.total_bytes))
    };
    let figures = [
        (
            facts.cpu_busy_permille.map(|busy| u128::from(busy / 10)),
            "CPU",
        ),
        (facts.memory.and_then(share), "RAM"),
        (facts.swap.and_then(share), "SWAP"),
    ];
    // Two columns for each number keep the panel still between most samples.
    let text: Vec<_> = figures
        .into_iter()
        .filter_map(|(percent, name)| percent.map(|percent| format!("{percent:>2}% {name}")))
        .collect();
    (!text.is_empty()).then(|| text.join("  "))
}

/// Charge, power state and the host's own time estimate as text. A fact the host
/// could not measure is left out; `None` means nothing is left to show.
pub fn battery(facts: &BatteryFacts) -> Option<String> {
    let charge = facts
        .charge_permille
        .map(|charge| format!("{:>2}%", charge / 10));
    let state = match facts.flow {
        Some(BatteryFlow::Charging) => Some("charging"),
        Some(BatteryFlow::Full) => Some("full"),
        Some(BatteryFlow::Discharging) => None,
        Some(BatteryFlow::Holding) => Some("plugged in"),
        None => facts
            .external_power
            .unwrap_or(false)
            .then_some("plugged in"),
    };
    let time = facts
        .time_left_seconds
        .map(|seconds| format!("{}:{:02}", seconds / 3600, seconds / 60 % 60));
    if charge.is_none() && state.is_none() && time.is_none() {
        return None;
    }
    let parts = [charge, Some("BAT".into()), state.map(Into::into), time];
    Some(parts.into_iter().flatten().collect::<Vec<_>>().join(" "))
}

/// The speakers' level as text; `None` without a default output.
pub fn volume(facts: &VolumeFacts) -> Option<String> {
    let output = &facts.output;
    output.default?;
    Some(match (output.muted, output.level_permille) {
        (Some(true), _) => "muted VOL".into(),
        (_, Some(level)) => format!("{:>2}% VOL", (level + 5) / 10),
        (_, None) => "VOL".into(),
    })
}

/// Six Monday-first calendar rows; adjacent-month dates are retained for layout.
pub fn calendar(month: NaiveDate) -> Vec<Option<NaiveDate>> {
    let first = month.with_day(1).expect("first day exists");
    let start =
        first.checked_sub_days(Days::new(u64::from(first.weekday().num_days_from_monday())));
    (0..42)
        .map(|offset| start.and_then(|date| date.checked_add_days(Days::new(offset))))
        .collect()
}

/// Workspace appearance, shared by the view and visual invalidation.
pub fn workspace_colors(
    entry: &Workspace,
    style: &crate::config::Style,
) -> (crate::config::Color, crate::config::Color) {
    let fill = if entry.urgent {
        style.urgent
    } else if entry.active || entry.visible {
        style.selected
    } else {
        style.background
    };
    (fill, if entry.active { style.active } else { fill })
}

/// Compare only panel-visible inputs; publication identities are interaction
/// state. Module filtering, labels and colors are the same projections as UI.
pub fn same_panel_pixels(left: &Model, right: &Model) -> bool {
    panel_changes::panel_changes(left, right) == panel_changes::PanelChanges::Unchanged
}

mod panel_changes;
pub(crate) mod volume_popout;
pub(crate) use panel_changes::{PanelChanges, panel_changes};
