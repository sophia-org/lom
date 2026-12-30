//! Which surface is drawn next, and what stays on screen meanwhile. No Session.
use super::*;
use crate::{
    config::parse_shell_config,
    model::{PopoutRoom, Workspace, WorkspaceSnapshot},
    ui::{PreviewDriver, popout_size},
    update::Msg,
};

const BAR: u64 = 1;
const POPOUT: u64 = 2;

fn allocation(id: u64, width: u32, height: u32) -> ContentAllocationResult {
    ContentAllocationResult {
        grant: sophia_shell_protocol::ContentGrant {
            connection_epoch: 1,
            content_grant_epoch: 1,
        },
        allocation_request_id: id,
        status: 1,
        reason: 0,
        output: sophia_shell_protocol::ContentOutputId {
            id: 1,
            generation: 1,
        },
        allocation: ContentAllocationId { id, generation: 1 },
        parent: ContentAllocationId::default(),
        scale_generation: 1,
        logical: Default::default(),
        pixel: regions::full_rect(width, height),
        scale_numerator: 1,
        scale_denominator: 1,
        allowed_reservation_extent: 0,
        margins: Default::default(),
        acknowledged_anchor: Default::default(),
    }
}

/// A shown bar with a clock, on slot zero.
fn panel() -> Panel {
    panel_with("")
}

fn panel_with(module: &str) -> Panel {
    let (config, theme) = parse_shell_config(&format!(
        "version 1\npanel \"p\" {{ height 24; start {{ workspaces \"w\"; }}; end {{ clock \"c\" {{ format \"%H:%M:%S\"; format-popup \"%B\"; }}; {module} }}; }}\ntheme \"t\" {{ defaults {{ font-size 13; }}; }}"
    ))
    .unwrap();
    let time = DateTime::parse_from_rfc3339("2026-12-30T12:00:00Z").unwrap();
    let mut model = Model::new(config, theme, 1, time);
    model.epoch = 1;
    workspaces(&mut model, 1, 10);
    let mut panel = Panel {
        frame: Default::default(),
        calendar: Default::default(),
        target_generations: Default::default(),
        output: ContentOutputFactsEntry {
            output: allocation(BAR, 1, 1).output,
            local_width: 800,
            local_height: 600,
            scale_numerator: 1,
            scale_denominator: 1,
            scale_generation: 1,
        },
        allocation: allocation(BAR, 800, 24),
        model,
        dirty: true,
        interaction_dirty: true,
        retry_at: None,
        current: RasterSet::default(),
        regions_disabled: false,
        presented: None,
        resources: [ResourceSlot {
            id: 0,
            generation: 1,
            bytes: 0,
            popout: false,
            state: ResourceState::Free,
            release_deadline: None,
        }; regions::RESOURCE_SLOTS],
    };
    assert_eq!(turn(&mut panel), Some(false));
    panel
}

fn workspaces(model: &mut Model, generation: u64, id: u64) {
    model.workspaces = WorkspaceSnapshot {
        epoch: 1,
        generation,
        active_output: Some(1),
        entries: vec![Workspace {
            id,
            output: 1,
            name: "one".into(),
            active: true,
            visible: true,
            urgent: false,
            action: Some(id),
        }],
    };
}

fn open(panel: &mut Panel) {
    let clock = panel.model.module_id(1);
    crate::update::update(&mut panel.model, Msg::TogglePopout(clock));
    assert_eq!(panel.model.popout, Some(clock));
    let (width, height) = popout_size(&panel.model);
    panel.calendar.allocation = Some(allocation(POPOUT, width, height));
}

/// Draw and show the next surface as the service does. True names the popout.
fn turn(panel: &mut Panel) -> Option<bool> {
    let plan = panel.pull_plan(true)?;
    assert_eq!(plan.jobs.len(), 1, "one copy for one loan");
    assert!(plan.old.len() <= 1, "one retirement for one commit");
    let job = plan.jobs[0];
    let popout = plan.next.popout == Some(job);
    let old = plan.old.clone();
    panel.resources[job.slot].popout = popout;
    panel.resources[job.slot].state = ResourceState::Staging;
    panel.began_pull(job.slot, panel.interaction_dirty);
    let mut model = panel.model.clone();
    if !popout {
        model.popout = None;
    }
    let mut driver =
        PreviewDriver::new(model, job.rect.width, job.rect.height, 1.0, popout).unwrap();
    let drawn = driver.scene_and_targets().1;
    let targets = panel.pull_targets(plan.next, &panel.model, Some((popout, &drawn)));
    let mut pending = PendingPresentation::reused(
        0,
        (job.slot, panel.resources[job.slot]),
        plan,
        targets,
        RasterSummary {
            width: job.rect.width,
            height: job.rect.height,
            bytes: 0,
            checksum: None,
            opaque: true,
        },
        panel.model.clone(),
    );
    pending.uploads = 1;
    commit(panel, pending);
    for slot in old {
        panel.resources[slot].state = ResourceState::Free;
    }
    Some(popout)
}

fn commit(panel: &mut Panel, mut pending: PendingPresentation) {
    panel
        .target_generations
        .prepare(&pending.model, &mut pending.targets, 64)
        .unwrap();
    let epoch = panel
        .presented
        .as_ref()
        .map_or(1, |p| p.presentation_epoch + 1);
    panel.show(&pending, epoch, true);
    panel.current = pending.update.next;
    for placement in panel.current.placements() {
        panel.resources[placement.slot].state = ResourceState::Resident;
    }
}

fn tick(panel: &mut Panel) {
    panel.model.time += chrono::Duration::seconds(1);
}

fn next_month(panel: &mut Panel) {
    let clock = panel.model.module_id(1);
    crate::update::update(&mut panel.model, Msg::CalendarStep(clock, 1));
}

fn controls(panel: &Panel) -> Vec<ContentTargetLayout> {
    let targets = &panel.presented.as_ref().unwrap().targets;
    let popout = |target: &&ContentTargetLayout| calendar::is_control(&target.message);
    targets.iter().filter(popout).cloned().collect()
}

#[test]
fn a_new_popout_is_drawn_first_and_then_nothing_is_left() {
    let mut panel = panel();
    assert_eq!(turn(&mut panel), None);
    open(&mut panel);
    tick(&mut panel);
    assert_eq!(turn(&mut panel), Some(true));
    assert!(panel.dirty, "the clock still waits");
    assert_eq!(turn(&mut panel), Some(false));
    assert!(!panel.dirty);
    assert_eq!(turn(&mut panel), None);
}

#[test]
fn surfaces_that_both_keep_changing_take_turns() {
    let mut panel = panel();
    open(&mut panel);
    let mut drawn = Vec::new();
    for _ in 0..8 {
        tick(&mut panel);
        next_month(&mut panel);
        drawn.push(turn(&mut panel).unwrap());
    }
    assert_eq!(drawn, [true, false].repeat(4));
}

#[test]
fn a_popout_that_cannot_be_offered_yet_never_holds_up_the_bar() {
    let mut panel = panel();
    open(&mut panel);
    assert!(panel.pull_plan(false).is_none());
    tick(&mut panel);
    let plan = panel.pull_plan(false).unwrap();
    assert!(plan.next.popout.is_none());
}

#[test]
fn a_clock_tick_copies_only_the_bar_and_keeps_every_popout_click() {
    let mut panel = panel();
    open(&mut panel);
    turn(&mut panel);
    let (picture, before) = (panel.current.popout, controls(&panel));
    assert_eq!(before.len(), 3);
    for _ in 0..3 {
        tick(&mut panel);
        assert_eq!(turn(&mut panel), Some(false));
        assert_eq!(panel.current.popout, picture);
        // Same ids, bounds and target generations, so a press stays valid.
        assert_eq!(controls(&panel), before);
    }
}

#[test]
fn a_popout_change_leaves_the_bars_picture_and_what_it_was_drawn_from() {
    let mut panel = panel();
    open(&mut panel);
    turn(&mut panel);
    let picture = panel.current.panel[0];
    let time = panel.presented.as_ref().unwrap().model.time;
    next_month(&mut panel);
    tick(&mut panel);
    // The clock waits: the bar was drawn last only before the popout opened.
    panel.calendar.drew_popout = false;
    assert_eq!(turn(&mut panel), Some(true));
    assert_eq!(panel.current.panel[0], picture);
    assert_eq!(panel.presented.as_ref().unwrap().model.time, time);
    assert_eq!(turn(&mut panel), Some(false));
}

#[test]
fn bar_and_popout_never_share_a_picture_slot() {
    let mut panel = panel();
    open(&mut panel);
    for _ in 0..12 {
        tick(&mut panel);
        next_month(&mut panel);
        turn(&mut panel).unwrap();
        assert!(panel.current.panel[0].unwrap().slot < 2);
        assert!(panel.current.popout.is_none_or(|p| p.slot >= 2));
    }
}

#[test]
fn a_closed_popout_is_hidden_before_anything_else_is_drawn() {
    for by_session in [false, true] {
        let mut panel = panel();
        open(&mut panel);
        turn(&mut panel);
        if by_session {
            panel.calendar.invalidated = true;
        } else {
            let clock = panel.model.module_id(1);
            crate::update::update(&mut panel.model, Msg::Dismiss(clock));
        }
        tick(&mut panel);
        assert!(!panel.popout_live());
        assert!(panel.pull_plan(true).is_none());
        let next = RasterSet {
            popout: None,
            ..panel.current
        };
        let targets = panel.pull_targets(next, &panel.model, None);
        assert!(!targets.is_empty());
        assert!(!targets.iter().any(|t| calendar::is_control(&t.message)));
    }
}

#[test]
fn a_workspace_may_take_a_number_that_the_open_popout_used() {
    let mut panel = panel();
    open(&mut panel);
    turn(&mut panel);
    let taken = controls(&panel)[0].indicator;
    workspaces(&mut panel.model, 2, taken);
    // The number is not drawn, so new targets are committed without a copy.
    assert_eq!(turn(&mut panel), None);
    let targets = panel.pull_targets(panel.current, &panel.model, None);
    assert_eq!(targets.len(), 5);
    let ids: std::collections::BTreeSet<_> = targets.iter().map(|t| t.indicator).collect();
    assert_eq!(ids.len(), targets.len());
    assert!(ids.contains(&taken));
}

#[test]
fn a_popout_without_room_has_no_button() {
    let mut model = panel().model;
    let clock = model.module_id(1);
    let (width, height) = popout_size(&model);
    let toggles = |model: &Model| {
        let mut driver = PreviewDriver::new(model.clone(), 800, 24, 1.0, false).unwrap();
        let targets = driver.scene_and_targets().1;
        targets
            .iter()
            .any(|target| target.message == Msg::TogglePopout(clock))
    };
    assert!(toggles(&model), "no room is stated outside pull");
    let room = PopoutRoom {
        scale: (1, 1),
        extent: (width, height),
        area: u64::from(width) * u64::from(height),
        targets: 5,
    };
    for (room, fits) in [
        (room, true),
        (
            PopoutRoom {
                extent: (width, height - 1),
                ..room
            },
            false,
        ),
        (
            PopoutRoom {
                extent: (width - 1, height),
                ..room
            },
            false,
        ),
        (
            PopoutRoom {
                area: room.area - 1,
                ..room
            },
            false,
        ),
        (PopoutRoom { targets: 4, ..room }, false),
        (
            PopoutRoom {
                scale: (3, 2),
                ..room
            },
            false,
        ),
    ] {
        let before = model.clone();
        model.popout_room = Some(room);
        assert_eq!(toggles(&model), fits, "{room:?}");
        assert!(!crate::modules::same_panel_pixels(&before, &model));
    }
}

#[test]
fn another_default_device_at_the_same_level_redraws_the_open_volume_popout() {
    use sophia_service_client::protocol::{Device, Endpoint, VolumeFacts};
    let sound = |target, default| {
        let output = Endpoint {
            devices: [(1, "Speakers"), (2, "Headphones")]
                .map(|(id, name)| Device {
                    id,
                    name: name.into(),
                })
                .into(),
            default: Some(default),
            level_permille: Some(200),
            muted: Some(false),
            can_set_level: true,
            can_set_mute: true,
            can_set_default: true,
        };
        let facts = VolumeFacts {
            linked: false,
            input: output.clone(),
            output,
        };
        Msg::Volume(Some(crate::model::Volume { target, facts }))
    };
    let mut panel = panel_with("volume \"v\" { visible-when \"available\"; };");
    crate::update::update(&mut panel.model, sound(1, 1));
    let volume = panel.model.module_id(2);
    crate::update::update(&mut panel.model, Msg::TogglePopout(volume));
    let (width, height) = popout_size(&panel.model);
    panel.calendar.allocation = Some(allocation(POPOUT, width, height));
    while turn(&mut panel).is_some() {}
    let speakers = controls(&panel);

    let before = panel.model.clone();
    crate::update::update(&mut panel.model, sound(2, 2));
    assert!(!crate::modules::same_panel_pixels(&before, &panel.model));
    assert_eq!(turn(&mut panel), Some(true));
    assert_eq!(turn(&mut panel), None);
    let messages = |targets: Vec<ContentTargetLayout>| {
        let messages = targets.into_iter().map(|target| target.message);
        messages.collect::<Vec<_>>()
    };
    assert_ne!(messages(controls(&panel)), messages(speakers));
}
