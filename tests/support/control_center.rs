use super::*;
use crate::{
    config::parse_shell_config,
    model::{Model, Volume},
    modules::{same_panel_pixels, volume_popout::MAX_TARGETS},
    ui::{PreviewDriver, popout_size},
    update::{Effect, update},
};
use sophia_service_client::protocol::{
    Action, BatteryFacts, Change, Connection, Device, Direction, Endpoint, NetworkFacts,
    SystemFacts, VOLUME_DEVICES, VolumeFacts,
};

fn endpoint() -> Endpoint {
    Endpoint {
        devices: (1..=VOLUME_DEVICES as u32)
            .map(|id| Device {
                id,
                name: format!("Device {id}"),
            })
            .collect(),
        default: Some(1),
        level_permille: Some(450),
        muted: Some(false),
        can_set_level: true,
        can_set_mute: true,
        can_set_default: true,
    }
}

fn sound() -> Volume {
    Volume {
        target: 7,
        facts: VolumeFacts {
            linked: false,
            output: endpoint(),
            input: endpoint(),
        },
    }
}

/// An open control center with every part present.
fn open() -> (Model, ModuleId) {
    let (config, theme) = parse_shell_config(
        "version 1\npanel \"p\" { height 24; icons #true; end { control-center \"c\"; }; }\ntheme \"t\" { defaults { font-size 13; }; }",
    )
    .unwrap();
    let time = chrono::DateTime::parse_from_rfc3339("2026-12-30T12:00:00Z").unwrap();
    let mut model = Model::new(config, theme, 1, time);
    update(&mut model, Msg::Volume(Some(sound())));
    let system = SystemFacts {
        cpu_busy_permille: Some(120),
        ..SystemFacts::default()
    };
    update(&mut model, Msg::System(Some(system)));
    let network = NetworkFacts {
        connection: Connection::Wifi,
        received_bytes_per_second: Some(1_250_000),
        sent_bytes_per_second: Some(38_000),
    };
    update(&mut model, Msg::Network(Some(network)));
    let battery = BatteryFacts {
        charge_permille: Some(620),
        ..BatteryFacts::default()
    };
    update(&mut model, Msg::Battery(Some(battery)));
    let id = model.module_id(0);
    let effects = update(&mut model, Msg::TogglePopout(id));
    assert_eq!(effects, [Effect::RequestPopout(id)]);
    (model, id)
}

#[test]
fn it_fits_a_small_output_and_the_target_limit_with_every_device() {
    let (model, id) = open();
    let rows = rows(id, &model);
    assert_eq!(rows.len(), 16);
    for row in &rows {
        assert_eq!(row.iter().map(|cell| cell.width).sum::<u32>(), WIDTH);
    }
    let targets = rows.iter().flatten().filter(|cell| cell.message.is_some());
    assert_eq!(targets.count(), 45);
    const { assert!(45 <= MAX_TARGETS) };
    assert_eq!(popout_size(&model), (340, 464));
}

#[test]
fn each_target_does_what_its_cell_shows_and_has_a_reviewable_snapshot() {
    use imaging_vello_cpu::VelloCpuRenderer;
    use masonry::imaging::render::ImageRenderer;
    let (model, id) = open();
    let expected: Vec<_> = rows(id, &model)
        .into_iter()
        .flatten()
        .filter_map(|cell| cell.message)
        .collect();
    assert_eq!(expected[0], Msg::Dismiss(id));
    let mut driver = PreviewDriver::new(model, 680, 928, 2.0, true).unwrap();
    let (mut scene, targets) = driver.scene_and_targets();
    let shown: Vec<_> = targets.into_iter().map(|target| target.message).collect();
    assert_eq!(shown, expected);

    let image = VelloCpuRenderer::new(680, 928)
        .render_source(&mut scene.scene, 680, 928)
        .unwrap();
    let image = image::RgbaImage::from_raw(680, 928, image.data).unwrap();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/snapshots/control-center.png"
    );
    if std::env::var_os("LOM_UPDATE_SNAPSHOTS").is_some_and(|value| value == "1") {
        image.save(path).unwrap();
    }
    assert!(image == image::open(path).unwrap().to_rgba8(), "{path}");
}

#[test]
fn a_change_is_sent_once_and_only_while_it_is_open() {
    let (mut model, id) = open();
    let action = Action {
        direction: Direction::Output,
        device: 1,
        change: Change::Mute(true),
    };
    let change = Msg::ChangeVolume(id, 7, action);
    assert!(
        rows(id, &model)
            .iter()
            .flatten()
            .any(|cell| cell.message.as_ref() == Some(&change))
    );
    assert_eq!(
        update(&mut model, change.clone()),
        [Effect::ChangeVolume(7, action)]
    );
    update(&mut model, Msg::Dismiss(id));
    assert!(update(&mut model, change).is_empty());
}

#[test]
fn missing_facts_are_said_and_a_changed_height_closes_it() {
    let (mut model, id) = open();
    let texts = |model: &Model| -> Vec<String> {
        let cells = rows(id, model).into_iter().flatten();
        cells.map(|cell| cell.text).collect()
    };
    assert!(update(&mut model, Msg::System(None)).is_empty());
    assert!(texts(&model).contains(&"System use unavailable".into()));
    assert!(update(&mut model, Msg::Network(None)).is_empty());
    assert!(texts(&model).contains(&"Network unavailable".into()));
    assert_eq!(
        update(&mut model, Msg::Volume(None)),
        [Effect::WithdrawPopout(id)]
    );
    assert!(texts(&model).contains(&"Sound unavailable".into()));
    update(&mut model, Msg::TogglePopout(id));
    assert_eq!(
        update(&mut model, Msg::Battery(None)),
        [Effect::WithdrawPopout(id)]
    );
}

#[test]
fn only_an_open_control_center_redraws_for_new_facts() {
    let (model, id) = open();
    let mut next = model.clone();
    update(&mut next, Msg::System(None));
    assert!(!same_panel_pixels(&model, &next));
    let (mut model, mut next) = (model, next);
    update(&mut model, Msg::Dismiss(id));
    update(&mut next, Msg::Dismiss(id));
    assert!(same_panel_pixels(&model, &next));
}
