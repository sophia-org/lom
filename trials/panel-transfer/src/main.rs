//! Fixed pattern and short-write controls.
mod peer;
#[path = "../../../src/protocol/pixels.rs"]
pub mod pixels;
use peer::Readback;
use pixels::ContentPixels;
use sophia_pixel_transfer::Area;

fn check_released(pixels: ContentPixels, original: *const u8) {
    assert_eq!(pixels.bytes().as_ptr(), original);
    // The CPU sender can reclaim the same allocation after the exact release.
    #[cfg(feature = "experimental-panel-transfer")]
    {
        let bytes = pixels.into_bytes();
        assert_eq!(bytes.as_ptr(), original);
    }
}

// Simulate only Vello's RGBA output. The conversion and the buffer
// moved into the SDK are Lom's real ContentPixels. Generate a complete
// readback independently for each offer, including unchanged pixels.
fn draw(width: u32, height: u32, output: usize, frame: u64) -> (Readback, Area) {
    let mut rgba = Vec::with_capacity(ContentPixels::byte_len(width, height).unwrap());
    for y in 0..height {
        for x in 0..width {
            let mark = if frame == 6 && (x, y) == (0, height - 1) {
                6
            } else if frame >= 3 && x >= width - 16 && y >= 2 {
                3
            } else if frame >= 2 && (width - 28..width - 9).contains(&x) && (1..21).contains(&y) {
                2
            } else {
                1
            };
            rgba.extend([mark + output as u8 * 20, y as u8, x as u8, 255]);
        }
    }
    let ptr = rgba.as_ptr();
    let pixels = ContentPixels::from_rgba8(width, height, rgba).unwrap();
    assert_eq!(ptr, pixels.bytes().as_ptr());
    let (x, y, w, h) = match frame {
        1 => (0, 0, width, height),
        2 => (width - 28, 1, 19, 20),
        3 => (width - 16, 2, 16, 22),
        6 => (0, height - 1, 1, 1),
        _ => (width, height, 0, 0),
    };
    (
        Readback(pixels),
        Area {
            x,
            y,
            width: w,
            height: h,
        },
    )
}
fn main() {
    let break_before_read = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--write-first") => true,
        _ => panic!("unexpected trial option"),
    };
    peer::run(draw, false, break_before_read);
}
