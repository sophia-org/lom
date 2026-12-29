use super::*;

#[test]
fn worker_requires_fixed_grant_before_device_access() {
    // Exercise only the preflight. This marker must never enter import.
    let mut input = SessionSheet {
        object: rustix::fs::memfd_create(c"test", rustix::fs::MemfdFlags::CLOEXEC).unwrap(),
        grant: GpuGrant {
            epoch: 41,
            render_node: "/fixture/renderD128".into(),
            device_major: 226,
            device_minor: 128,
            pci_bus_id: None,
            pci_vendor_id: None,
            pci_device_id: None,
        },
        layout: SheetLayout {
            render: (226, 128),
            pixels: (320, 32),
            fourcc: u32::from_le_bytes(*b"XR24"),
            modifier: 0,
            planes: 1,
            offset: 0,
            pitch: 1280,
            bytes: 40960,
        },
    };
    let pixels = input.layout.pixels;
    input.check(41, pixels).unwrap();
    assert!(input.check(42, pixels).is_err());
    assert!(input.check(41, (319, 32)).is_err());
    for other in [(225, 128), (226, 129)] {
        input.layout.render = other;
        assert!(input.check(41, pixels).is_err());
    }
    input.layout.render = (226, 128);
    input.grant.epoch = 0;
    assert!(input.check(0, pixels).is_err());
}
