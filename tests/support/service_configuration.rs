use super::*;

const LOGIN: &str = include_str!("../../examples/minimal/shell.kdl");

fn login() -> Document {
    parse_shell_config(LOGIN).unwrap()
}

fn configuration() -> Configuration {
    let (config, theme) = login();
    Configuration::new(&config, &theme)
}

fn theme(font_size: u32) -> String {
    format!("version 1\ntheme \"shared\" {{\n defaults {{ font-size {font_size} }}\n}}\n")
}

#[test]
fn a_shared_theme_replaces_the_panels_own_and_a_bad_one_changes_nothing() {
    let mut configuration = configuration();
    let good = theme(17);
    let (config, shown) = configuration
        .offer(None, Some((1, good.as_bytes())))
        .unwrap();
    assert_eq!(config, login().0);
    assert_eq!(
        (shown.name.as_str(), shown.defaults.font_size),
        ("shared", 17)
    );
    for (version, bad) in [(2, &b"theme {"[..]), (3, b"\xff"), (4, b"")] {
        assert_eq!(configuration.offer(None, Some((version, bad))), None);
    }
    assert_eq!(configuration.resolve().1.defaults.font_size, 17);
    let next = theme(19);
    let (_, shown) = configuration
        .offer(None, Some((5, next.as_bytes())))
        .unwrap();
    assert_eq!(shown.defaults.font_size, 19);
}

#[test]
fn the_same_version_or_the_same_look_draws_nothing() {
    let mut configuration = configuration();
    assert_eq!(configuration.offer(None, None), None);
    assert_eq!(configuration.offer(Some((1, LOGIN.as_bytes())), None), None);
    let shared = theme(17);
    assert!(
        configuration
            .offer(None, Some((1, shared.as_bytes())))
            .is_some()
    );
    assert_eq!(
        configuration.offer(None, Some((1, shared.as_bytes()))),
        None
    );
    assert_eq!(
        configuration.offer(None, Some((2, shared.as_bytes()))),
        None
    );
    // A lost connection keeps the last look.
    assert_eq!(configuration.offer(None, None), None);
    assert_eq!(configuration.resolve().1.defaults.font_size, 17);
}

#[test]
fn settings_replace_modules_and_never_what_the_login_fixed() {
    let mut configuration = configuration();
    let start = login().0;
    let height = format!("height {}", start.height);
    assert_eq!(LOGIN.matches(&height).count(), 1);
    let taller = LOGIN.replace(&height, &format!("height {}", start.height + 1));
    assert_eq!(
        configuration.offer(Some((1, taller.as_bytes())), None),
        None
    );

    let name = &start.modules[0].name;
    let renamed = LOGIN.replace(&format!("\"{name}\""), "\"renamed\"");
    let (config, _) = configuration
        .offer(Some((2, renamed.as_bytes())), None)
        .unwrap();
    assert_eq!(config.modules[0].name, "renamed");
}

#[test]
fn a_shared_theme_may_name_a_module_of_another_panel() {
    let mut configuration = configuration();
    let own = &login().0.modules[0].name;
    let shared = format!(
        "version 1\ntheme \"shared\" {{\n instance \"{own}\" {{ bold #true }}\n instance \"elsewhere\" {{ bold #true }}\n}}\n"
    );
    let (_, shown) = configuration
        .offer(None, Some((1, shared.as_bytes())))
        .unwrap();
    assert_eq!(shown.instances.keys().collect::<Vec<_>>(), [own]);
}

#[test]
fn a_new_configuration_closes_the_popout_and_drops_its_owner() {
    let (config, theme) = login();
    let mut model = Model::new(config.clone(), theme.clone(), 1, observed_time());
    let clock = (0..config.modules.len())
        .find(|index| config.modules[*index].kind == crate::config::ModuleKind::Clock)
        .unwrap();
    let owner = model.module_id(clock);
    update(&mut model, Msg::TogglePopout(owner));
    assert_eq!(model.popout, Some(owner));
    let mut next = theme;
    next.defaults.font_size += 1;
    update(&mut model, Msg::ReplaceConfiguration(config, next.clone()));
    assert_eq!((model.popout, &model.theme), (None, &next));
    assert!(!model.owns(owner));
}
