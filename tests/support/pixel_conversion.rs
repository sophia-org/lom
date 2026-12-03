use super::rgba8_to_premultiplied_bgra;

#[test]
fn opaque_blocks_preserve_the_first_translucent_pixel_and_partial_tail() {
    for translucent in [None, Some(0), Some(63), Some(64), Some(127), Some(128)] {
        for trailing in 0..4 {
            let mut bytes = [201, 77, 19, 255].repeat(129);
            let mut expected = [19, 77, 201, 255].repeat(129);
            if let Some(i) = translucent {
                bytes[4 * i + 3] = 128;
                expected[4 * i..4 * i + 4].copy_from_slice(&[10, 39, 101, 128]);
            }
            let tail = &[23, 17, 81][..trailing];
            bytes.extend_from_slice(tail);
            expected.extend_from_slice(tail);
            assert_eq!(
                super::rgba8_to_premultiplied_bgra_opaque(&mut bytes),
                translucent.is_none() && trailing == 0
            );
            assert_eq!(bytes, expected);
        }
    }
}

#[test]
fn opacity_is_measured_from_every_actual_pixel_without_changing_conversion() {
    for alpha in 0..=255 {
        for at in 0..3 {
            let mut pixels = [201, 77, 19, 255].repeat(3);
            pixels[at * 4 + 3] = alpha;
            let mut expected = pixels.clone();
            rgba8_to_premultiplied_bgra(&mut expected);
            assert_eq!(
                super::rgba8_to_premultiplied_bgra_opaque(&mut pixels),
                alpha == 255
            );
            assert_eq!(pixels, expected);
        }
    }
    assert!(!super::rgba8_to_premultiplied_bgra_opaque(&mut [255; 5]));
}

#[test]
fn every_channel_and_alpha_matches_the_wire_rounding_rule() {
    let mut rgba = Vec::new();
    let mut expected = Vec::new();
    for alpha in 0..=255u32 {
        for channel in 0..=255u32 {
            let [red, green, blue] = [channel, 255 - channel, channel ^ 0x55];
            rgba.extend([red as u8, green as u8, blue as u8, alpha as u8]);
            expected.extend([
                ((blue * alpha + 127) / 255) as u8,
                ((green * alpha + 127) / 255) as u8,
                ((red * alpha + 127) / 255) as u8,
                alpha as u8,
            ]);
        }
    }
    rgba8_to_premultiplied_bgra(&mut rgba);
    assert_eq!(rgba, expected);
}

#[test]
fn opaque_translucent_and_transparent_pixels_can_alternate() {
    let mut pixels = [201, 77, 19, 255, 201, 77, 19, 128, 201, 77, 19, 0];
    rgba8_to_premultiplied_bgra(&mut pixels);
    assert_eq!(pixels, [19, 77, 201, 255, 10, 39, 101, 128, 0, 0, 0, 0]);
    rgba8_to_premultiplied_bgra(&mut []);
}
