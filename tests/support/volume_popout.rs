use super::*;
use crate::{
    config::parse_shell_config,
    model::Model,
    modules::same_panel_pixels,
    ui::{PreviewDriver, popout_size},
    update::{Effect, update},
};
use sophia_service_client::protocol::{Device, VOLUME_DEVICES, VolumeFacts};

fn endpoint(first: u32, devices: usize, level: u16) -> Endpoint {
    Endpoint {
        devices: (0..devices as u32)
            .map(|at| Device {
                id: first + at,
                name: format!("Device {}", first + at),
            })
            .collect(),
        default: Some(first),
        level_permille: Some(level),
        muted: Some(false),
        can_set_level: true,
        can_set_mute: true,
        can_set_default: true,
    }
}

fn volume(outputs: usize, inputs: usize) -> Volume {
    Volume {
        target: 7,
        facts: VolumeFacts {
            linked: false,
            output: endpoint(1, outputs, 450),
            input: endpoint(20, inputs, 1000),
        },
    }
}

/// A panel with a live volume module, and that module's identity.
fn model(volume: Volume) -> (Model, ModuleId) {
    let (config, theme) = parse_shell_config(
        "version 1\npanel \"main\" { height 24; end { volume \"sound\" { visible-when \"available\"; }; clock \"clock\"; }; }\ntheme \"plain\" { defaults { font-size 13; }; }",
    )
    .unwrap();
    let time = chrono::DateTime::UNIX_EPOCH.fixed_offset();
    let mut model = Model::new(config, theme, 1, time);
    update(&mut model, Msg::Volume(Some(volume)));
    let id = model.module_id(0);
    (model, id)
}

fn open(volume: Volume) -> (Model, ModuleId) {
    let (mut model, id) = model(volume);
    let effects = update(&mut model, Msg::TogglePopout(id));
    assert_eq!(effects, [Effect::RequestPopout(id)]);
    (model, id)
}

fn messages(rows: &[Vec<Cell>]) -> Vec<Msg> {
    let cells = rows.iter().flatten();
    cells.filter_map(|cell| cell.message.clone()).collect()
}

#[test]
fn every_device_list_leaves_room_for_the_panels_own_targets() {
    let (_, id) = model(volume(1, 1));
    for outputs in 1..=VOLUME_DEVICES {
        for inputs in 1..=VOLUME_DEVICES {
            let rows = rows(id, &volume(outputs, inputs));
            assert!(messages(&rows).len() <= MAX_TARGETS, "{outputs} {inputs}");
            assert!(
                rows.iter()
                    .all(|row| row.iter().map(|cell| cell.width).sum::<u32>() == WIDTH)
            );
        }
    }
}

/// Saves the popout for a person to look at, if asked.
fn draw(mut scene: crate::ui::PreviewScene) {
    if let Some(path) = std::env::var_os("LOM_VOLUME_PNG") {
        let mut renderer =
            imaging_vello_cpu::VelloCpuRenderer::new(scene.width as u16, scene.height as u16);
        let image = masonry::imaging::render::ImageRenderer::render_source(
            &mut renderer,
            &mut scene.scene,
            scene.width,
            scene.height,
        )
        .unwrap();
        image::RgbaImage::from_raw(image.width, image.height, image.data)
            .unwrap()
            .save(path)
            .unwrap();
    }
}

#[test]
fn each_click_target_carries_what_its_cell_shows() {
    let sound = volume(3, 1);
    let (model, id) = open(sound.clone());
    let expected = messages(&rows(id, &sound));
    let (width, height) = popout_size(&model);
    let mut popout = PreviewDriver::new(model, width, height, 1.0, true).unwrap();
    let (scene, targets) = popout.scene_and_targets();
    draw(popout.scene());
    let shown: Vec<_> = targets.iter().map(|t| t.message.clone()).collect();
    assert_eq!(shown, expected);
    for target in &targets {
        assert!(target.x as u32 + target.width <= scene.width);
        assert!(target.y as u32 + target.height <= scene.height);
    }
    // The first level row: twenty equal steps, left to right.
    let steps = &targets[2..22];
    assert!(
        steps
            .windows(2)
            .all(|pair| { pair[0].y == pair[1].y && pair[0].x + 16 == pair[1].x })
    );
    let Msg::ChangeVolume(_, 7, action) = steps[9].message else {
        panic!("a step changes the level");
    };
    assert_eq!((action.device, action.change), (1, Change::Level(500)));
}

#[test]
fn a_fractional_scale_neither_loses_nor_overlaps_a_target() {
    let sound = volume(VOLUME_DEVICES, VOLUME_DEVICES);
    let (model, id) = open(sound.clone());
    let (width, height) = popout_size(&model);
    let scaled = |size: u32| (f64::from(size) * 1.3).ceil() as u32;
    let mut popout = PreviewDriver::new(model, scaled(width), scaled(height), 1.3, true).unwrap();
    let targets = popout.scene_and_targets().1;
    assert_eq!(targets.len(), messages(&rows(id, &sound)).len());
    for (at, one) in targets.iter().enumerate() {
        for other in &targets[at + 1..] {
            let apart = one.x + one.width as i32 <= other.x
                || other.x + other.width as i32 <= one.x
                || one.y + one.height as i32 <= other.y
                || other.y + other.height as i32 <= one.y;
            assert!(apart, "{one:?} {other:?}");
        }
    }
}

#[test]
fn the_level_bar_fills_to_the_nearest_step_and_empties_when_muted() {
    let (_, id) = model(volume(1, 1));
    let filled = |sound: &Volume| {
        let steps = &rows(id, sound)[1];
        steps
            .iter()
            .filter(|cell| cell.fill == Fill::Active)
            .count()
    };
    let mut sound = volume(1, 1);
    for (level, steps) in [(0, 0), (24, 0), (25, 1), (450, 9), (1000, 20)] {
        sound.facts.output.level_permille = Some(level);
        assert_eq!(filled(&sound), steps, "{level}");
    }
    sound.facts.output.muted = Some(true);
    assert_eq!(filled(&sound), 0);
}

#[test]
fn a_device_that_cannot_change_offers_nothing_to_click() {
    let (_, id) = model(volume(1, 1));
    let mut sound = volume(3, 1);
    sound.facts.input = Endpoint::default();
    let output = &mut sound.facts.output;
    (output.can_set_level, output.can_set_mute) = (false, false);
    output.can_set_default = false;
    assert_eq!(messages(&rows(id, &sound)), [Msg::Dismiss(id)]);
}

#[test]
fn one_shared_default_is_chosen_from_one_list() {
    let (_, id) = model(volume(1, 1));
    let mut sound = volume(2, 2);
    sound.facts.input = sound.facts.output.clone();
    sound.facts.linked = true;
    let choices = messages(&rows(id, &sound))
        .into_iter()
        .filter(|msg| matches!(msg, Msg::ChangeVolume(_, _, a) if a.change == Change::Default));
    assert_eq!(choices.count(), 1);
}

#[test]
fn a_change_goes_out_once_and_only_for_what_was_shown() {
    let sound = volume(1, 1);
    let (mut model, id) = open(sound.clone());
    let click = messages(&rows(id, &sound))[2].clone();
    let effects = update(&mut model, click.clone());
    assert!(matches!(effects[..], [Effect::ChangeVolume(7, _)]));
    assert_eq!(
        model.volume,
        Some(sound.clone()),
        "only Sophia says it changed"
    );
    let newer = Volume { target: 8, ..sound };
    update(&mut model, Msg::Volume(Some(newer)));
    assert!(update(&mut model, click.clone()).is_empty());
    // Losing the service closes its popout.
    let effects = update(&mut model, Msg::Volume(None));
    assert_eq!(effects, [Effect::WithdrawPopout(id)]);
    assert!(update(&mut model, Msg::TogglePopout(id)).is_empty());
    assert!(update(&mut model, click).is_empty());
}

#[test]
fn only_an_open_popout_redraws_for_what_the_panel_does_not_show() {
    let (closed, _) = model(volume(1, 1));
    let (shown, _) = open(volume(1, 1));
    for (before, redrawn) in [(closed, false), (shown, true)] {
        let mut after = before.clone();
        after.volume.as_mut().unwrap().facts.input.level_permille = Some(300);
        assert_eq!(!same_panel_pixels(&before, &after), redrawn);
        after.volume.as_mut().unwrap().facts.output.level_permille = Some(300);
        assert!(!same_panel_pixels(&before, &after));
    }
}
