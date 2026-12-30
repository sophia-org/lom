use super::*;
use sophia_service_client::protocol::Usage;
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
};

fn model() -> Model {
    let (config, theme) =
        crate::config::parse_shell_config(include_str!("../../examples/minimal/shell.kdl"))
            .unwrap();
    Model::new(config, theme, 1, observed_time())
}

fn busy(permille: u16, used: u64) -> Option<SystemFacts> {
    Some(SystemFacts {
        cpu_busy_permille: Some(permille),
        memory: Some(Usage {
            total_bytes: 1000,
            used_bytes: used,
        }),
        ..SystemFacts::default()
    })
}

fn figures(system: Option<SystemFacts>) -> Facts {
    Facts {
        system,
        ..Facts::default()
    }
}

#[test]
fn only_a_visible_difference_dirties_the_panel() {
    let mut model = model();
    assert!(!observe(&mut model, &Facts::default()));
    assert!(observe(&mut model, &figures(busy(120, 380))));
    assert!(!observe(&mut model, &figures(busy(120, 380))));
    // Both still read 12% and 38%, but the model keeps the newest facts.
    assert!(!observe(&mut model, &figures(busy(129, 389))));
    assert_eq!(model.system, busy(129, 389));
    assert!(observe(&mut model, &Facts::default()));
    assert_eq!(model.system, None);
}

#[test]
fn a_battery_is_drawn_without_system_figures() {
    let charge = |permille| {
        let facts = BatteryFacts {
            charge_permille: Some(permille),
            ..BatteryFacts::default()
        };
        Facts {
            battery: Some(facts),
            ..Facts::default()
        }
    };
    let mut model = model();
    assert!(observe(&mut model, &charge(991)));
    // Both read 99%.
    assert!(!observe(&mut model, &charge(990)));
    assert_eq!(model.battery, charge(990).battery);
    assert!(observe(&mut model, &charge(620)));
    assert!(observe(&mut model, &Facts::default()));
    assert_eq!(model.battery, None);
}

#[test]
fn a_connection_is_drawn_when_its_text_changes_and_withdrawn_with_the_service() {
    let (config, theme) = crate::config::parse_shell_config(
        "version 1\npanel \"p\" { height 24; end { network \"n\" { visible-when \"available\"; }; }; }\ntheme \"t\" { defaults { font-size 13; }; }",
    )
    .unwrap();
    let mut model = Model::new(config, theme, 1, observed_time());
    let speed = |received| Facts {
        network: Some(NetworkFacts {
            connection: sophia_service_client::protocol::Connection::Wifi,
            received_bytes_per_second: Some(received),
            sent_bytes_per_second: None,
        }),
        ..Facts::default()
    };
    assert!(observe(&mut model, &speed(5_000)));
    // Both read 5kB/s.
    assert!(!observe(&mut model, &speed(5_400)));
    assert!(observe(&mut model, &speed(6_000)));
    assert!(observe(&mut model, &Facts::default()));
    assert_eq!(model.network, None);
}

#[test]
fn a_lost_connection_is_an_error_rather_than_an_old_value() {
    let (client, mut peer) = UnixStream::pair().unwrap();
    // Rversion for the size the client asks for, then Rattach.
    let server = std::thread::spawn(move || {
        let mut frame = |kind: u8, reply: &dyn Fn(&[u8]) -> Vec<u8>| {
            let mut size = [0; 4];
            peer.read_exact(&mut size).unwrap();
            let mut body = vec![0; u32::from_le_bytes(size) as usize - 4];
            peer.read_exact(&mut body).unwrap();
            let answer = reply(&body[3..]);
            peer.write_all(&(7 + answer.len() as u32).to_le_bytes())
                .unwrap();
            peer.write_all(&[kind, body[1], body[2]]).unwrap();
            peer.write_all(&answer).unwrap();
        };
        frame(101, &<[u8]>::to_vec);
        frame(105, &|_| [&[0x80][..], &[0; 12]].concat());
        peer
    });
    let timeout = Duration::from_secs(5);
    let mut wire = Pipeline::over(client, Default::default(), timeout).unwrap();
    let (tag, root) = wire.attach(b"service", b"reader").unwrap();
    wire.wait(tag, Instant::now() + timeout).unwrap();
    let peer = server.join().unwrap();
    let mut reader = SystemReader::new(wire, root).unwrap();
    assert!(reader.deadline().is_some());
    drop(peer);
    let end = Instant::now() + timeout;
    while reader.poll().is_ok() {
        assert!(Instant::now() < end);
        std::thread::yield_now();
    }
    assert!(reader.poll().is_err());
    assert!(reader.interest().is_none());
}
