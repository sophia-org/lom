//! Semantic changes in the fixed start/center/end view groups. This is not
//! permission to tile: geometry, actual opacity and retained custody are separate.
//! Containment comes from the groups' fixed clipping portals. Text-shape and
//! label restrictions are conservative policy, not proof of resolved layout;
//! future sub-group or target reuse must compare actual layout output.
use super::{battery, control_center, network, system, volume, workspace_colors, workspaces};
use crate::{
    config::{ModuleKind, Region},
    model::{Model, Workspace},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PanelChanges {
    Unchanged,
    Regions([bool; 3]),
    Full,
}

/// Compare the referenced raster's model directly with the next model. Today
/// reuse references Presented; a future tile ledger may reference an in-flight
/// resident set. Intermediate observations must not erase unpresented changes.
pub(crate) fn panel_changes(left: &Model, right: &Model) -> PanelChanges {
    // Adding model state must prompt a review of its pixel effects.
    let Model {
        config,
        theme,
        generation,
        output,
        epoch,
        workspaces: _,
        time: _,
        system: _,
        battery: _,
        network: _,
        volume: _,
        popout,
        popout_room,
        month,
        fixture_values,
        fixture,
    } = left;
    if config != &right.config
        || theme != &right.theme
        || *generation != right.generation
        || *output != right.output
        || *epoch != right.epoch
        || *popout != right.popout
        || *popout_room != right.popout_room
        || *month != right.month
        || *fixture != right.fixture
        || fixture_values != &right.fixture_values
    {
        return PanelChanges::Full;
    }
    if popout_room.is_some()
        && (0..left.config.modules.len())
            .map(|index| left.module_id(index))
            .any(|id| crate::ui::popout_fits(left, id) != crate::ui::popout_fits(right, id))
    {
        return PanelChanges::Full;
    }
    let mut changed = [false; 3];
    for (index, config) in left.config.modules.iter().enumerate() {
        let differs = match config.kind {
            ModuleKind::Workspaces => {
                let style = left.theme.resolve(config);
                let project = |model: &Model| {
                    workspaces(model, config)
                        .into_iter()
                        .map(|(entry, label)| {
                            let Workspace {
                                id: _,
                                output: _,
                                name: _,
                                active: _,
                                visible: _,
                                urgent: _,
                                action,
                            } = entry;
                            (
                                label,
                                workspace_colors(entry, &style),
                                action.is_some_and(|id| id != 0),
                            )
                        })
                        .collect::<Vec<_>>()
                };
                let before = project(left);
                let after = project(right);
                if before == after {
                    continue;
                }
                if before.len() != after.len()
                    || before
                        .iter()
                        .zip(&after)
                        .any(|(a, b)| a.0 != b.0 || a.2 != b.2)
                {
                    return PanelChanges::Full;
                }
                true
            }
            ModuleKind::Clock => {
                if left.popout == Some(left.module_id(index))
                    && (left.time.date_naive() != right.time.date_naive()
                        || left.time.format(&config.format_popup).to_string()
                            != right.time.format(&config.format_popup).to_string())
                {
                    return PanelChanges::Full;
                }
                let before = left.time.format(&config.format).to_string();
                let after = right.time.format(&config.format).to_string();
                if before == after {
                    continue;
                }
                // shortcut: only fixed-length numeric clock text; widen after
                // layout and glyph-boundary proofs for other formats.
                if before.len() != after.len()
                    || !before
                        .bytes()
                        .chain(after.bytes())
                        .all(|byte| byte.is_ascii_digit() || b":-/ .".contains(&byte))
                {
                    return PanelChanges::Full;
                }
                true
            }
            ModuleKind::SysInfo
            | ModuleKind::Battery
            | ModuleKind::Volume
            | ModuleKind::Network => {
                // The popout shows more than the panel, and names its target.
                if config.kind == ModuleKind::Volume
                    && left.popout == Some(left.module_id(index))
                    && left.volume != right.volume
                {
                    return PanelChanges::Full;
                }
                // Equal on both sides, or the whole panel has already changed.
                let icons = left.config.icons;
                let text = |model: &Model| match config.kind {
                    ModuleKind::Battery => {
                        let facts = model.battery.as_ref();
                        facts.and_then(|facts| battery(facts, icons))
                    }
                    ModuleKind::Network => {
                        model.network.as_ref().map(|facts| network(facts, icons))
                    }
                    ModuleKind::Volume => {
                        model.volume.as_ref().and_then(|v| volume(&v.facts, icons))
                    }
                    _ => model.system.as_ref().and_then(|facts| system(facts, icons)),
                };
                let (before, after) = (text(left), text(right));
                if before == after {
                    continue;
                }
                // Only the digits may differ, as for the clock.
                let digits = |text: Option<String>| {
                    text.map(|text| text.replace(|c: char| c.is_ascii_digit(), " "))
                };
                if digits(before) != digits(after) {
                    return PanelChanges::Full;
                }
                true
            }
            // Its button never changes. Its open popout is redrawn whole.
            ModuleKind::ControlCenter => {
                let owner = left.module_id(index);
                if left.popout == Some(owner)
                    && control_center::rows(owner, left) != control_center::rows(owner, right)
                {
                    return PanelChanges::Full;
                }
                false
            }
            ModuleKind::Label | ModuleKind::Focused | ModuleKind::Tray => false,
        };
        if differs {
            if left.popout.is_some() {
                return PanelChanges::Full;
            }
            changed[match config.region {
                Region::Start => 0,
                Region::Center => 1,
                Region::End => 2,
            }] = true;
        }
    }
    if changed == [false; 3] {
        PanelChanges::Unchanged
    } else {
        PanelChanges::Regions(changed)
    }
}

/// Whether the bar alone looks the same, whatever its popout does.
#[cfg(feature = "experimental-panel-pull")]
pub(crate) fn same_bar_pixels(left: &Model, right: &Model) -> bool {
    panel_changes(&bar_alone(left, left.month), &bar_alone(right, left.month))
        == PanelChanges::Unchanged
}

#[cfg(feature = "experimental-panel-pull")]
pub(crate) fn bar_alone(model: &Model, month: chrono::NaiveDate) -> Model {
    Model {
        popout: None,
        month,
        ..model.clone()
    }
}

/// Whether an open popout must be drawn again. It may be, needlessly, but
/// never misses a change.
#[cfg(feature = "experimental-panel-pull")]
pub(crate) fn popout_changed(left: &Model, right: &Model) -> bool {
    let Some(id) = left.popout.filter(|id| left.owns(*id)) else {
        return true;
    };
    if left.popout != right.popout
        || left.generation != right.generation
        || left.config != right.config
        || left.theme != right.theme
    {
        return true;
    }
    let config = &left.config.modules[id.index];
    match config.kind {
        ModuleKind::Clock => {
            let shown = |model: &Model| {
                (
                    model.month,
                    model.time.date_naive(),
                    model.time.format(&config.format_popup).to_string(),
                )
            };
            shown(left) != shown(right)
        }
        ModuleKind::Volume => left.volume != right.volume,
        ModuleKind::ControlCenter => {
            control_center::rows(id, left) != control_center::rows(id, right)
        }
        _ => true,
    }
}

#[cfg(test)]
#[path = "../../tests/support/panel_changes.rs"]
mod tests;
