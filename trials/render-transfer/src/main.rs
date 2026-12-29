//! Private offline proof using real Lom views and Vello CPU pixels.
//! Only the supplied 9P and byte streams belong to this test peer.
#[path = "../../panel-transfer/src/peer.rs"]
mod peer;
use chrono::{DateTime, Duration, Utc};
use imaging_vello_cpu::VelloCpuRenderer;
use lom::protocol::ContentPixels;
use lom::{config::parse_shell_config, model::Model, ui::PreviewDriver};
use masonry::imaging::render::{ImageBufferFormat, ImageBufferTarget, ImageRenderer};
use peer::Readback;
use sophia_pixel_transfer::Area;
use std::io::Write;

fn check_released(pixels: ContentPixels, original: *const u8) {
    assert_eq!(pixels.bytes().as_ptr(), original);
}

fn scene(w: u32, h: u32, frame: u64) -> lom::ui::PreviewScene {
    let (config, theme) =
        parse_shell_config(include_str!("../../../examples/minimal/shell.kdl")).unwrap();
    let clock = DateTime::<Utc>::UNIX_EPOCH + Duration::minutes(frame as i64);
    let model = Model::new(config, theme, 1, clock.fixed_offset());
    PreviewDriver::new(model, w, h, 1.0, false).unwrap().scene()
}

fn draw(w: u32, h: u32, i: usize, frame: u64) -> (Readback, Area) {
    let mut panel = scene(w, h, frame);
    let mut rgba = vec![0; ContentPixels::byte_len(w, h).unwrap()];
    VelloCpuRenderer::new(1, 1)
        .render_source_into(
            &mut panel.scene,
            ImageBufferTarget {
                data: &mut rgba,
                width: w,
                height: h,
                bytes_per_row: w as usize * 4,
                format: ImageBufferFormat::Rgba8Unorm,
            },
        )
        .unwrap();
    let ptr = rgba.as_ptr();
    let image = ContentPixels::from_rgba8(w, h, rgba).unwrap();
    assert_eq!(image.bytes().as_ptr(), ptr);
    eprintln!(
        "lom_trial schema=1 stage=rendered renderer=vello_cpu output={i} frame={frame} width={w} height={h}"
    );
    (
        Readback(image),
        Area {
            x: 0,
            y: 0,
            width: w,
            height: h,
        },
    )
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("--reference") => {
            let mut out = std::io::stdout().lock();
            for frame in 1..=2 {
                for w in [1920, 2560] {
                    // Independent owning renderer output and the reference
                    // conversion directly, without the transfer driver.
                    let h = 24;
                    let mut panel = scene(w, h, frame);
                    let image = VelloCpuRenderer::new(1, 1)
                        .render_source(&mut panel.scene, w, h)
                        .unwrap();
                    for p in image.data.chunks_exact(4) {
                        let alpha = u32::from(p[3]);
                        let channel = |c: u8| ((u32::from(c) * alpha + 127) / 255) as u8;
                        out.write_all(&[channel(p[2]), channel(p[1]), channel(p[0]), p[3]])
                            .unwrap();
                    }
                }
            }
        }
        Some("--store") => peer::run(draw, true, false),
        _ => panic!("expected the offline reference or joined store case"),
    }
}
