use crate::{
    config::{Color as ModelColor, ModuleKind, Position, Region, Style},
    model::{Model, ModuleId},
    modules::{self, volume_popout},
    update::Msg,
};
use chrono::Datelike;
use masonry::{
    kurbo::Axis,
    layout::AsUnit,
    layout::{Dim, UnitPoint},
    parley::style::FontWeight,
    peniko::Color,
    properties::{LineBreaking, Padding},
};
use std::collections::VecDeque;
use xilem_masonry::{
    AnyWidgetView, WidgetView,
    style::Style as _,
    view::{
        MainAxisAlignment, ZStackExt as _, button, flex, flex_col, flex_row, label, portal,
        sized_box, zstack,
    },
};

/// UI owner state. Callbacks enqueue semantic messages; hosts drain before rebuilding.
pub struct UiState {
    /// The application model, kept separate from toolkit state.
    pub model: Model,
    messages: VecDeque<Msg>,
    overflow: bool,
}
impl UiState {
    /// Create an adapter state with a finite message queue.
    pub fn new(model: Model) -> Self {
        Self {
            model,
            messages: VecDeque::new(),
            overflow: false,
        }
    }
    /// Take pending widget messages. Saturation is an explicit preview failure.
    pub fn take_messages(&mut self) -> Result<Vec<Msg>, &'static str> {
        if self.overflow {
            return Err("widget message queue exceeded 64 entries");
        }
        Ok(self.messages.drain(..).collect())
    }
    fn queue(&mut self, message: Msg) {
        if self.messages.len() == 64 {
            self.overflow = true;
        } else {
            self.messages.push_back(message);
        }
    }
}
pub(crate) fn color(value: ModelColor) -> Color {
    Color::from_rgb8(value.0[0], value.0[1], value.0[2])
}
type BoxView = Box<AnyWidgetView<UiState>>;
fn text(value: String, style: &Style) -> impl WidgetView<UiState> + use<> {
    label(value)
        .font("DejaVu Sans Mono, Lom Icons")
        .text_size(style.font_size as f32)
        .weight(if style.bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        })
        .line_break_mode(LineBreaking::Clip)
        .color(color(style.foreground))
}
fn control(
    value: String,
    style: &Style,
    message: Msg,
    height: f64,
) -> impl WidgetView<UiState, Widget = masonry::widgets::Button> + use<> {
    button(text(value, style), move |state: &mut UiState| {
        state.queue(message.clone())
    })
    .padding(Padding::horizontal(f64::from(style.padding).px()))
    .height(height.px())
    .corner_radius(0.px())
    .border_width(0.px())
}
/// A panel button, which carries its module's border and corners itself.
fn panel_control(
    value: String,
    style: &Style,
    message: Msg,
    height: f64,
    fill: ModelColor,
) -> BoxView {
    let button = control(value, style, message, height);
    if !style.framed() {
        return button.background_color(color(fill)).boxed();
    }
    button
        .corner_radius(f64::from(style.corner_radius).px())
        .border(
            color(style.border_color),
            f64::from(style.border_width).px(),
        )
        .background_color(color(fill))
        .boxed()
}
/// Text on the panel, in its own box when the theme gives it one.
fn panel_text(value: String, style: &Style, height: f64, fill: ModelColor) -> BoxView {
    let content = text(value, style);
    if !style.framed() {
        return content.boxed();
    }
    sized_box(flex_row((content,)))
        .padding(Padding::horizontal(f64::from(style.padding).px()))
        .height(height.px())
        .corner_radius(f64::from(style.corner_radius).px())
        .border(
            color(style.border_color),
            f64::from(style.border_width).px(),
        )
        .background_color(color(fill))
        .boxed()
}

/// Produce a complete panel view from current state. Dimensions are local preview facts.
pub fn panel_view(model: &Model, width: f64, height: f64) -> impl WidgetView<UiState> + use<> {
    let vertical = matches!(model.config.position, Position::Left | Position::Right);
    let axis = if vertical {
        Axis::Vertical
    } else {
        Axis::Horizontal
    };
    let group_width = if vertical { width } else { width / 3.0 };
    let group_height = if vertical { height / 3.0 } else { height };
    let groups: Vec<BoxView> = [Region::Start, Region::Center, Region::End]
        .into_iter()
        .map(|region| {
            let mut first = true;
            let children: Vec<BoxView> = model
                .config
                .modules
                .iter()
                .enumerate()
                .filter(|(_, config)| config.region == region)
                .filter_map(|(index, config)| {
                    let style = model.theme.resolve(config);
                    let id = model.module_id(index);
                    let view: BoxView = match config.kind {
                        ModuleKind::Workspaces => {
                            let entries: Vec<BoxView> = modules::workspaces(model, config)
                                .into_iter()
                                .map(|(entry, title)| {
                                    let (fill, underline) =
                                        crate::modules::workspace_colors(entry, &style);
                                    let content: BoxView =
                                        if let Some(action) = entry.action.filter(|a| *a != 0) {
                                            let message = Msg::ActivateWorkspace {
                                                owner: id,
                                                epoch: model.workspaces.epoch,
                                                generation: model.workspaces.generation,
                                                indicator: entry.id,
                                                action,
                                            };
                                            let height = f64::from(model.config.height);
                                            if style.framed() {
                                                panel_control(title, &style, message, height, fill)
                                            } else {
                                                control(title, &style, message, height).boxed()
                                            }
                                        } else if style.framed() {
                                            panel_text(
                                                title,
                                                &style,
                                                f64::from(model.config.height),
                                                fill,
                                            )
                                        } else {
                                            sized_box(text(title, &style))
                                                .padding(Padding::horizontal(
                                                    f64::from(style.padding).px(),
                                                ))
                                                .height(f64::from(model.config.height).px())
                                                .boxed()
                                        };
                                    let line = sized_box(label(""))
                                        .dims((Dim::Stretch, 1.px()))
                                        .background_color(color(underline));
                                    if style.framed() {
                                        // The corner is about half its radius wide at the line.
                                        let clear =
                                            style.corner_radius.div_ceil(2) + style.border_width;
                                        let line = sized_box(line)
                                            .padding(Padding::horizontal(f64::from(clear).px()));
                                        return zstack((
                                            content,
                                            line.alignment(UnitPoint::BOTTOM),
                                        ))
                                        .boxed();
                                    }
                                    zstack((content, line.alignment(UnitPoint::BOTTOM)))
                                        .background_color(color(fill))
                                        .boxed()
                                })
                                .collect();
                            flex(axis, entries).gap(0.px()).boxed()
                        }
                        ModuleKind::Clock if !popout_fits(model, id) => panel_text(
                            model.time.format(&config.format).to_string(),
                            &style,
                            f64::from(model.config.height),
                            style.background,
                        ),
                        // Only a button, so nothing remains when it cannot open.
                        ModuleKind::ControlCenter if !popout_fits(model, id) => return None,
                        ModuleKind::Clock => panel_control(
                            model.time.format(&config.format).to_string(),
                            &style,
                            Msg::TogglePopout(id),
                            f64::from(model.config.height),
                            style.background,
                        ),
                        ModuleKind::ControlCenter => panel_control(
                            if model.config.icons {
                                super::icons::CONTROLS.into()
                            } else {
                                "MENU".into()
                            },
                            &style,
                            Msg::TogglePopout(id),
                            f64::from(model.config.height),
                            style.background,
                        ),
                        ModuleKind::Label => panel_text(
                            modules::shorten(&config.text, config.truncate),
                            &style,
                            f64::from(model.config.height),
                            style.background,
                        ),
                        _ => {
                            let observation = if model.fixture {
                                let value = model.fixture_values.get(&config.name);
                                value.map(|value| modules::shorten(value, config.truncate))
                            } else if config.kind == ModuleKind::SysInfo {
                                let facts = model.system.as_ref();
                                facts.and_then(|facts| modules::system(facts, model.config.icons))
                            } else if config.kind == ModuleKind::Battery {
                                let facts = model.battery.as_ref();
                                facts.and_then(|facts| modules::battery(facts, model.config.icons))
                            } else if config.kind == ModuleKind::Network {
                                let facts = model.network.as_ref();
                                facts.map(|facts| modules::network(facts, model.config.icons))
                            } else if config.kind == ModuleKind::Volume {
                                volume_button(model)
                            } else {
                                None
                            };
                            if observation.is_none() && config.visible_when_available {
                                return None;
                            }
                            let opens = config.kind == ModuleKind::Volume
                                && !model.fixture
                                && popout_fits(model, id);
                            match observation {
                                Some(value) if opens => panel_control(
                                    value,
                                    &style,
                                    Msg::TogglePopout(id),
                                    f64::from(model.config.height),
                                    style.background,
                                ),
                                value => panel_text(
                                    value.unwrap_or_else(|| {
                                        format!("{} unavailable", config.kind.name())
                                    }),
                                    &style,
                                    f64::from(model.config.height),
                                    style.background,
                                ),
                            }
                        }
                    };
                    // Gaps belong to individual modules so kind/instance overrides remain meaningful.
                    // Framed modules need one in every group, or their borders touch.
                    let framed = style.framed();
                    let spaced = !first && (region == Region::End || framed);
                    first = false;
                    Some(
                        sized_box(view)
                            .padding(if spaced {
                                Padding::left(f64::from(style.gap).px())
                            } else {
                                Padding::ZERO
                            })
                            // A frame paints its own fill, inside its corners.
                            .background_color(color(if framed {
                                model.theme.defaults.background
                            } else {
                                style.background
                            }))
                            .boxed(),
                    )
                })
                .collect();
            let alignment = match region {
                Region::Start => MainAxisAlignment::Start,
                Region::Center => MainAxisAlignment::Center,
                Region::End => MainAxisAlignment::End,
            };
            portal(
                flex(axis, children)
                    .main_axis_alignment(alignment)
                    .gap(0.px()),
            )
            .constrain_horizontal(true)
            .constrain_vertical(true)
            .must_fill(true)
            .dims((group_width.px(), group_height.px()))
            .boxed()
        })
        .collect();
    flex(axis, groups)
        .gap(0.px())
        .dims((width.px(), height.px()))
        .background_color(color(model.theme.defaults.background))
}

/// The panel's volume text, which is also a button, for a live observation.
pub(super) fn volume_button(model: &Model) -> Option<String> {
    let volume = model.volume.as_ref().filter(|_| !model.fixture)?;
    modules::volume(&volume.facts, model.config.icons)
}

/// The open popout's messages, in the order of its buttons.
pub(super) fn popout_buttons(model: &Model) -> Option<(ModuleId, Vec<Msg>)> {
    if let Some((id, messages)) = calendar_buttons(model) {
        return Some((id, messages.into()));
    }
    let (id, rows) = popout_rows(model)?;
    let messages = rows.into_iter().flatten().filter_map(|cell| cell.message);
    Some((id, messages.collect()))
}

fn popout_rows(model: &Model) -> Option<(ModuleId, Vec<Vec<volume_popout::Cell>>)> {
    let id = model.popout.filter(|id| model.owns(*id))?;
    let rows = match model.config.modules[id.index].kind {
        ModuleKind::Volume => volume_popout::rows(id, model.volume.as_ref()?),
        ModuleKind::ControlCenter => modules::control_center::rows(id, model),
        _ => return None,
    };
    Some((id, rows))
}

/// Logical size to ask for when the popout opens.
pub(crate) fn popout_size(model: &Model) -> (u32, u32) {
    popout_rows(model).map_or((340, 280), |(_, rows)| {
        let (height, gap) = volume_popout::ROW;
        let rows = rows.len() as u32 * (height + gap);
        (volume_popout::WIDTH + 20, rows - gap + 20)
    })
}

/// The most click targets that a module's popout uses.
pub(crate) fn popout_targets(model: &Model, id: ModuleId) -> usize {
    match model.config.modules[id.index].kind {
        ModuleKind::Volume | ModuleKind::ControlCenter => volume_popout::MAX_TARGETS,
        _ => 3,
    }
}

/// Whether the grant has room for a module's popout, so its button would work.
pub(crate) fn popout_fits(model: &Model, id: ModuleId) -> bool {
    let Some(room) = model.popout_room else {
        return true;
    };
    let opens = |kind| {
        matches!(
            kind,
            ModuleKind::Clock | ModuleKind::Volume | ModuleKind::ControlCenter
        )
    };
    if !opens(model.config.modules[id.index].kind) {
        return false;
    }
    let bar: usize = model
        .config
        .modules
        .iter()
        .map(|config| match config.kind {
            ModuleKind::Workspaces => modules::workspaces(model, config)
                .into_iter()
                .filter(|(entry, _)| entry.action.is_some_and(|action| action != 0))
                .count(),
            kind => usize::from(opens(kind)),
        })
        .sum();
    let (width, height) = popout_size(&Model {
        popout: Some(id),
        ..model.clone()
    });
    let pixels = |logical: u32| {
        (u64::from(logical) * u64::from(room.scale.0)).div_ceil(u64::from(room.scale.1))
    };
    let (width, height) = (pixels(width), pixels(height));
    width <= u64::from(room.extent.0)
        && height <= u64::from(room.extent.1)
        && width * height <= room.area
        && bar + popout_targets(model, id) <= room.targets
}

/// Content of whichever popout is open.
pub(super) fn popout_view(model: &Model) -> Box<AnyWidgetView<UiState>> {
    match popout_rows(model) {
        Some((id, rows)) => rows_view(model, id, rows).boxed(),
        None => calendar_view(model).boxed(),
    }
}

fn rows_view(
    model: &Model,
    id: ModuleId,
    rows: Vec<Vec<volume_popout::Cell>>,
) -> impl WidgetView<UiState> + use<> {
    let style = model.theme.resolve(&model.config.modules[id.index]);
    let (height, gap) = volume_popout::ROW;
    let rows: Vec<BoxView> = rows
        .into_iter()
        .map(|cells| {
            let cells: Vec<BoxView> = cells
                .into_iter()
                .map(|cell| {
                    let fill = color(match cell.fill {
                        volume_popout::Fill::Plain => style.background,
                        volume_popout::Fill::Raised => style.selected,
                        volume_popout::Fill::Active => style.active,
                    });
                    // A button centres its text. A whole row starts at the left.
                    let content = text(cell.text, &style);
                    let content = if cell.width == volume_popout::WIDTH {
                        sized_box(content).width(cell.width.px()).boxed()
                    } else {
                        content.boxed()
                    };
                    match cell.message {
                        Some(message) => button(content, move |state: &mut UiState| {
                            state.queue(message.clone())
                        })
                        .padding(Padding::ZERO)
                        .corner_radius(0.px())
                        .border_width(0.px())
                        .background_color(fill)
                        .dims((cell.width.px(), height.px()))
                        .boxed(),
                        // Level with the centred text of the buttons beside it.
                        None => sized_box(content)
                            .padding(Padding::top(5.px()))
                            .background_color(fill)
                            .dims((cell.width.px(), height.px()))
                            .boxed(),
                    }
                })
                .collect();
            flex_row(cells).gap(0.px()).boxed()
        })
        .collect();
    flex_col(rows)
        .gap(gap.px())
        .padding(10.px())
        .background_color(color(model.theme.defaults.background))
}

/// Keep the live hit map in the same order as the header's buttons.
pub(super) fn calendar_buttons(model: &Model) -> Option<(ModuleId, [Msg; 3])> {
    let id = model.popout.filter(|id| model.owns(*id))?;
    (model.config.modules[id.index].kind == ModuleKind::Clock).then_some((
        id,
        [
            Msg::CalendarStep(id, -1),
            Msg::CalendarStep(id, 1),
            Msg::Dismiss(id),
        ],
    ))
}

/// Calendar content for the current local popout intent; no allocation is implied.
pub fn calendar_view(model: &Model) -> impl WidgetView<UiState> + use<> {
    let mut rows: Vec<BoxView> = Vec::new();
    if let Some((id, [previous, next, dismiss])) = calendar_buttons(model) {
        let config = &model.config.modules[id.index];
        let style = model.theme.resolve(config);
        let mut header_style = style.clone();
        header_style.font_size *= 2;
        rows.push(
            text(
                model.time.format(&config.format_popup).to_string(),
                &header_style,
            )
            .boxed(),
        );
        rows.push(
            flex_row((
                control("‹".into(), &style, previous, 24.0),
                text(model.month.format("%B %Y").to_string(), &style),
                control("›".into(), &style, next, 24.0),
                control("×".into(), &style, dismiss, 24.0),
            ))
            .gap(4.px())
            .boxed(),
        );
        let mut headings: Vec<BoxView> = Vec::new();
        if config.show_week_numbers {
            headings.push(sized_box(text("Wk".into(), &style)).width(30.px()).boxed());
        }
        for name in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] {
            headings.push(sized_box(text(name.into(), &style)).width(30.px()).boxed());
        }
        rows.push(flex_row(headings).gap(0.px()).boxed());
        for week in modules::calendar(model.month).chunks(7) {
            let mut cells: Vec<BoxView> = Vec::new();
            if config.show_week_numbers {
                cells.push(
                    sized_box(text(
                        week[0].map_or(String::new(), |d| d.iso_week().week().to_string()),
                        &style,
                    ))
                    .dims((30.px(), 24.px()))
                    .boxed(),
                );
            }
            for date in week {
                let shown = date.filter(|date| date.month() == model.month.month());
                let today = shown == Some(model.time.date_naive());
                cells.push(
                    sized_box(text(
                        shown.map_or(String::new(), |date| date.day().to_string()),
                        &style,
                    ))
                    .dims((30.px(), 24.px()))
                    .background_color(color(if today {
                        style.active
                    } else {
                        style.background
                    }))
                    .boxed(),
                );
            }
            rows.push(flex_row(cells).gap(0.px()).boxed());
        }
    }
    flex_col(rows)
        .gap(4.px())
        .padding(10.px())
        .background_color(color(model.theme.defaults.background))
}
