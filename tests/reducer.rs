//! Offline regression evidence for the Minimal port.

mod support;
use chrono::{DateTime, Datelike, NaiveDate};
use lom::{
    model::ModuleId,
    modules::{calendar, workspaces},
    update::{Effect, Msg, update},
};

#[test]
fn calendar_open_navigate_tick_dismiss_and_reopen() {
    let mut model = support::model();
    let id = model.module_id(5);
    assert_eq!(
        update(&mut model, Msg::TogglePopout(id)),
        vec![Effect::RequestPopout(id)]
    );
    update(&mut model, Msg::CalendarStep(id, 1));
    assert_eq!(model.month.month(), 10);
    update(
        &mut model,
        Msg::Time(
            id,
            DateTime::parse_from_rfc3339("2026-09-13T00:00:00Z").unwrap(),
        ),
    );
    assert_eq!(
        model.month.month(),
        10,
        "tick must not reset calendar navigation"
    );
    assert_eq!(
        update(&mut model, Msg::Dismiss(id)),
        vec![Effect::WithdrawPopout(id)]
    );
    assert!(update(&mut model, Msg::Dismiss(id)).is_empty());
    update(&mut model, Msg::TogglePopout(id));
    assert_eq!(model.month.month(), 9);
    update(&mut model, Msg::PopoutRejected(id));
    assert_eq!(model.popout, None);
}

#[test]
fn calendar_handles_leap_year_and_year_rollover() {
    let february = NaiveDate::from_ymd_opt(2024, 2, 1).unwrap();
    let days = calendar(february);
    assert_eq!(days.len(), 42);
    assert_eq!(days[0].unwrap().weekday().num_days_from_monday(), 0);
    assert_eq!(
        days.iter().flatten().filter(|day| day.month() == 2).count(),
        29
    );
    let mut model = support::model();
    let id = model.module_id(5);
    update(&mut model, Msg::TogglePopout(id));
    model.month = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    update(&mut model, Msg::CalendarStep(id, 1));
    assert_eq!(model.month, NaiveDate::from_ymd_opt(2027, 1, 1).unwrap());
    update(&mut model, Msg::CalendarStep(id, -1));
    assert_eq!(model.month.year(), 2026);
}

#[test]
fn stale_module_results_cannot_update_a_replacement() {
    let mut model = support::model();
    let id = model.module_id(5);
    let (config, theme) = (model.config.clone(), model.theme.clone());
    update(&mut model, Msg::TogglePopout(id));
    assert_eq!(
        update(&mut model, Msg::ReplaceConfiguration(config, theme)),
        vec![Effect::WithdrawPopout(id)]
    );
    let before = model.clone();
    for msg in [
        Msg::TogglePopout(id),
        Msg::Time(
            id,
            DateTime::parse_from_rfc3339("2000-01-01T00:00:00Z").unwrap(),
        ),
        Msg::Dismiss(id),
        Msg::CalendarStep(id, -1),
    ] {
        assert!(update(&mut model, msg).is_empty());
    }
    assert_eq!(model, before);
    let new_id = model.module_id(5);
    assert_ne!(new_id, id);
    assert_eq!(
        update(&mut model, Msg::TogglePopout(new_id)),
        vec![Effect::RequestPopout(new_id)]
    );
}

#[test]
fn retained_workspace_message_never_retargets_a_reordered_entry() {
    let mut model = support::model();
    let owner = model.module_id(0);
    let activation = Msg::ActivateWorkspace {
        owner,
        epoch: 1,
        generation: 1,
        indicator: 1,
        action: 11,
    };
    assert_eq!(
        update(&mut model, activation.clone()),
        vec![Effect::ActivateWorkspace {
            epoch: 1,
            generation: 1,
            indicator: 1,
            action: 11
        }]
    );
    model.workspaces.entries.reverse();
    assert_eq!(update(&mut model, activation.clone()).len(), 1);
    model
        .workspaces
        .entries
        .iter_mut()
        .find(|entry| entry.id == 1)
        .unwrap()
        .action = None;
    assert!(update(&mut model, activation.clone()).is_empty());
    update(&mut model, Msg::Disconnected(1));
    assert!(update(&mut model, activation.clone()).is_empty());
    update(&mut model, Msg::Connected(2));
    assert!(update(&mut model, activation).is_empty());
}

#[test]
fn snapshot_ordering_and_disconnect_reject_old_publications() {
    let mut model = support::model();
    let old = model.workspaces.clone();
    let mut newer = old.clone();
    newer.generation += 1;
    newer.active_output = Some(2);
    update(&mut model, Msg::Workspaces(newer.clone()));
    update(&mut model, Msg::Workspaces(old));
    assert_eq!(model.workspaces, newer);
    update(&mut model, Msg::Disconnected(1));
    update(&mut model, Msg::Workspaces(newer));
    assert!(model.workspaces.entries.is_empty());
    update(&mut model, Msg::Connected(1));
    assert_eq!(model.workspaces.epoch, 0);
}

#[test]
fn reducer_replay_is_deterministic_and_wrong_module_actions_are_inert() {
    let mut a = support::model();
    let mut b = a.clone();
    let id = a.module_id(5);
    for msg in [
        Msg::TogglePopout(id),
        Msg::CalendarStep(id, -1),
        Msg::CalendarStep(id, -1),
        Msg::Dismiss(id),
        Msg::TogglePopout(ModuleId {
            index: 0,
            generation: 1,
        }),
    ] {
        assert_eq!(update(&mut a, msg.clone()), update(&mut b, msg));
        assert_eq!(a, b);
    }
    assert_eq!(a.popout, None);
}

#[test]
fn workspace_name_sorting_mapping_and_output_filtering() {
    let mut model = support::model();
    model.workspaces.entries[0].name = "10".into();
    model.workspaces.entries[1].name = "2".into();
    model.workspaces.entries[2].output = 2;
    let mut config = model.config.modules[0].clone();
    config.hidden.push("4".into());
    config.names.insert("10".into(), "web".into());
    assert_eq!(
        workspaces(&model, &config)
            .iter()
            .map(|(_, label)| label.as_str())
            .collect::<Vec<_>>(),
        ["2", "web"]
    );
    config.all_monitors = true;
    assert_eq!(workspaces(&model, &config).len(), 3);
}

#[test]
fn system_figures_leave_out_what_the_host_did_not_measure() {
    use sophia_service_client::protocol::{SystemFacts, Usage};
    let usage = |used_bytes, total_bytes| {
        Some(Usage {
            total_bytes,
            used_bytes,
        })
    };
    let mut facts = SystemFacts {
        cpu_busy_permille: Some(57),
        logical_cpus: Some(12),
        memory: usage(u64::MAX / 2, u64::MAX),
        swap: usage(3, 3),
    };
    let text = |facts: &SystemFacts| lom::modules::system(facts, false);
    assert_eq!(text(&facts).unwrap(), " 5% CPU  49% RAM  100% SWAP");
    facts.cpu_busy_permille = None;
    facts.swap = usage(0, 0);
    assert_eq!(text(&facts).unwrap(), "49% RAM");
    facts.memory = None;
    assert_eq!(text(&facts), None);

    let mut model = support::model();
    facts.cpu_busy_permille = Some(0);
    assert!(update(&mut model, Msg::System(Some(facts))).is_empty());
    assert_eq!(model.system, Some(facts));
    update(&mut model, Msg::System(None));
    assert_eq!(model.system, None);
}

#[test]
fn battery_text_says_only_what_the_host_measured() {
    use sophia_service_client::protocol::{BatteryFacts, BatteryFlow::*};
    let text = |charge_permille, flow, time_left_seconds| {
        lom::modules::battery(
            &BatteryFacts {
                charge_permille,
                flow,
                external_power: None,
                time_left_seconds,
            },
            false,
        )
    };
    for (charge, flow, time, expected) in [
        (Some(991), Some(Holding), None, "99% BAT plugged in"),
        (Some(990), Some(Discharging), None, "99% BAT"),
        (
            Some(620),
            Some(Charging),
            Some(5400),
            "62% BAT charging 1:30",
        ),
        (Some(59), Some(Discharging), Some(599), " 5% BAT 0:09"),
        (Some(1000), Some(Full), None, "100% BAT full"),
        (None, Some(Charging), None, "BAT charging"),
    ] {
        assert_eq!(text(charge, flow, time).unwrap(), expected);
    }
    assert_eq!(text(None, Some(Discharging), None), None);
    let power = |external_power| {
        lom::modules::battery(
            &BatteryFacts {
                external_power,
                ..BatteryFacts::default()
            },
            false,
        )
    };
    assert_eq!(power(Some(true)).unwrap(), "BAT plugged in");
    assert_eq!(power(Some(false)), None);

    let mut model = support::model();
    let facts = BatteryFacts::default();
    assert!(update(&mut model, Msg::Battery(Some(facts))).is_empty());
    assert_eq!(model.battery, Some(facts));
}

#[test]
fn icons_replace_words_without_claiming_an_unknown_charge() {
    use sophia_service_client::protocol::{BatteryFacts, BatteryFlow::*, SystemFacts};
    let text = |charge_permille, flow, time_left_seconds| {
        let facts = BatteryFacts {
            charge_permille,
            flow,
            external_power: None,
            time_left_seconds,
        };
        lom::modules::battery(&facts, true)
    };
    for (charge, flow, time, expected) in [
        (Some(0), Some(Discharging), None, "\u{e003}  0%"),
        (Some(124), Some(Discharging), None, "\u{e003} 12%"),
        (Some(125), Some(Discharging), None, "\u{e004} 12%"),
        (
            Some(620),
            Some(Charging),
            Some(5400),
            "\u{e005}\u{e008} 62% 1:30",
        ),
        (Some(1000), Some(Full), None, "\u{e007}\u{e009} 100%"),
        (None, Some(Charging), None, "\u{e008}"),
        (None, None, Some(60), "BAT 0:01"),
    ] {
        assert_eq!(text(charge, flow, time).unwrap(), expected);
    }
    assert_eq!(text(None, Some(Discharging), None), None);
    let system = SystemFacts {
        cpu_busy_permille: Some(57),
        ..SystemFacts::default()
    };
    assert_eq!(lom::modules::system(&system, true).unwrap(), "\u{e000}  5%");
}

#[test]
fn long_text_keeps_the_chosen_part_within_its_limit() {
    use lom::{config::Truncate::*, modules::shorten};
    for (part, limit, expected) in [
        (End, 5, "Прив…"),
        (Start, 5, "…мир!"),
        (Middle, 5, "Пр…р!"),
        (Middle, 4, "Пр…!"),
        (End, 1, "…"),
        (Start, 1, "…"),
        (End, 12, "Привет, мир!"),
    ] {
        assert_eq!(shorten("Привет, мир!", Some((part, limit))), expected);
    }
    assert_eq!(shorten("Привет, мир!", None), "Привет, мир!");
}

#[test]
fn a_connection_keeps_its_width_and_claims_no_unknown_speed() {
    use sophia_service_client::protocol::{Connection::*, NetworkFacts};
    let text = |connection, received, icons| {
        let facts = NetworkFacts {
            connection,
            received_bytes_per_second: received,
            sent_bytes_per_second: None,
        };
        lom::modules::network(&facts, icons)
    };
    for (connection, received, icons, expected) in [
        (Wired, Some(0), false, "wired NET ↓  0kB/s"),
        (Wifi, Some(999_999), false, "wifi NET ↓999kB/s"),
        (Wifi, Some(1_000_000), false, "wifi NET ↓  1MB/s"),
        (Other, Some(12_000_000_000), false, "NET ↓ 12GB/s"),
        (Other, Some(u64::MAX), false, "NET ↓>1TB/s"),
        (Other, None, false, "NET"),
        (Disconnected, None, false, "offline NET"),
        (Wired, None, true, "\u{e00e}"),
        (Wifi, Some(5_000), true, "\u{e00f} ↓  5kB/s"),
        (Disconnected, None, true, "\u{e011}"),
    ] {
        assert_eq!(text(connection, received, icons), expected);
    }
}
