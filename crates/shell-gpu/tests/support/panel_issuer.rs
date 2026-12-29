// Synthetic transcript only. Never issue a SessionSheet from a marker.
use super::*;
use ed25519_dalek::{Signer, SigningKey};
use rustix::{
    fs::{MemfdFlags, ftruncate, memfd_create},
    process::{PidfdFlags, getpid, pidfd_open},
};
use std::{
    io::Read,
    os::{fd::AsFd, unix::net::UnixStream},
    time::Duration,
};

#[test]
fn pins_are_exact_lowercase_nonweak_keys() {
    for s in [
        String::new(),
        "0".repeat(64),
        "AA".repeat(32),
        "g".repeat(64),
        "0".repeat(63),
        "0".repeat(65),
    ] {
        assert!(OwnerKey::parse(&s).is_err());
    }
}

#[test]
fn signed_hello_and_claim_require_the_same_session_object_and_decision() {
    let signing = SigningKey::from_bytes(&[42; 32]);
    let key = signing
        .verifying_key()
        .to_bytes()
        .map(|b| format!("{b:02x}"))
        .concat();
    let launch = || {
        let (verifier, mut peer) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let session = pidfd_open(getpid(), PidfdFlags::empty()).unwrap();
        let id = fstat(&session).unwrap();
        let grant = GpuGrant {
            epoch: 41,
            render_node: "/fixture/renderD128".into(),
            device_major: 226,
            device_minor: 128,
            pci_bus_id: None,
            pci_vendor_id: None,
            pci_device_id: None,
        };
        let issuer = OwnerKey::parse(&key)
            .unwrap()
            .begin(verifier.as_fd(), session, grant)
            .unwrap();
        let mut hello = [0; 76];
        peer.read_exact(&mut hello).unwrap();
        assert_eq!(&hello[..4], b"LOM1");
        assert_eq!(
            &hello[36..],
            [id.st_dev, id.st_ino, 41, 226, 128]
                .map(u64::to_le_bytes)
                .concat()
        );
        (issuer, hello)
    };
    let (issuer, hello) = launch();
    let (other, fresh) = launch();
    assert_ne!(hello[4..36], fresh[4..36]);
    let marker = || {
        let fd = memfd_create(c"panel-test", MemfdFlags::CLOEXEC).unwrap();
        ftruncate(&fd, 40960).unwrap();
        fd
    };
    let object = marker();
    let stat = fstat(&object).unwrap();
    let mut discovery = [0; 128];
    discovery[..4].copy_from_slice(b"SS1D");
    discovery[4..8].copy_from_slice(&128u32.to_le_bytes());
    let layout = SheetLayout {
        render: (226, 128),
        pixels: (320, 24),
        fourcc: u32::from_le_bytes(*b"XR24"),
        modifier: 0,
        planes: 1,
        offset: 0,
        pitch: 1280,
        bytes: 40960,
    };
    discovery[8..].copy_from_slice(
        &[
            41,
            9,
            41,
            21,
            5,
            11,
            1,
            71,
            320,
            24,
            226,
            128,
            1280,
            40960,
            u64::from(layout.fourcc),
        ]
        .map(u64::to_le_bytes)
        .concat(),
    );
    let mut message = hello.to_vec();
    message.extend(stat.st_dev.to_le_bytes());
    message.extend(stat.st_ino.to_le_bytes());
    message.extend(discovery);
    message.push(b'Y');
    assert_eq!(message.len(), 221);
    let signature = signing.sign(&message).to_bytes();
    issuer
        .verify(&object, &discovery, &layout, &signature)
        .unwrap();
    assert!(
        other
            .verify(&object, &discovery, &layout, &signature)
            .is_err()
    );
    assert!(
        issuer
            .verify(&marker(), &discovery, &layout, &signature)
            .is_err()
    );
    assert!(
        issuer
            .verify(
                &object,
                &discovery,
                &SheetLayout {
                    pitch: 2048,
                    ..layout
                },
                &signature
            )
            .is_err()
    );
    for i in [0, 4, 36, 44, 52, 60, 68, 76, 84, 92, 219, 220] {
        let mut changed = message.clone();
        changed[i] ^= 1;
        assert!(
            issuer
                .verify(
                    &object,
                    &discovery,
                    &layout,
                    &signing.sign(&changed).to_bytes()
                )
                .is_err()
        );
    }
    ftruncate(&object, 40959).unwrap();
    assert!(
        issuer
            .verify(&object, &discovery, &layout, &signature)
            .is_err()
    );
}
