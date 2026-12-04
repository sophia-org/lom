use super::pixel_checksum;

fn serial(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

#[test]
fn equal_and_changing_blocks_keep_the_exact_fnv1a_checksum() {
    let solid = [0x13, 0x72, 0x90, 0xff].repeat(32);
    let varying: Vec<u8> = (0..128).collect();
    let mut changes_low_byte = vec![0; 128];
    changes_low_byte[127] = 1;
    for prefix in 0..=255 {
        let mut bytes = vec![0; 127];
        bytes.push(prefix);
        for block in [
            &solid,
            &solid,
            &solid,
            &changes_low_byte,
            &changes_low_byte,
            &varying,
            &varying,
            &solid,
        ] {
            bytes.extend(block);
            assert_eq!(pixel_checksum(&bytes), serial(&bytes));
        }
        for offset in [0, 63, 127] {
            let mut different = solid.clone();
            different[offset] ^= 1;
            bytes.extend(different);
            assert_eq!(pixel_checksum(&bytes), serial(&bytes));
        }
    }
    let bytes = solid.repeat(4);
    for len in 0..bytes.len() {
        assert_eq!(pixel_checksum(&bytes[..len]), serial(&bytes[..len]));
    }
}
