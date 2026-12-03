//! Writes sample pictures to a folder: tray icons and the own map. `cargo run --example render_samples -- <folder>`

#![allow(clippy::expect_used)]

use rustweather_core::map::{View, vector};
use rustweather_core::model::Trend;
use rustweather_core::tray_icon::{self, Look};

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let look = |t: f32| Look {
        temperature: Some(t),
        ..Look::default()
    };
    let looks = [
        Look {
            rain_soon: true,
            ..look(-12.0)
        },
        Look {
            trend: Trend::Up,
            ..look(3.0)
        },
        look(18.0),
        Look {
            alert: true,
            trend: Trend::Down,
            ..look(24.0)
        },
        Look {
            rain_soon: true,
            trend: Trend::Up,
            ..look(33.0)
        },
        Look {
            stale: true,
            ..look(17.0)
        },
        Look::default(),
    ];
    // At 22, 44 and 64 px on a light and on a dark Breeze panel.
    let panels = [[0xe3, 0xe5, 0xe7, 255], [0x2a, 0x2e, 0x32, 255]];
    let width = looks.len() as u32 * 160;
    let mut sheet = image::RgbaImage::from_pixel(width, 2 * 84, image::Rgba(panels[0]));
    for y in 84..168 {
        for x in 0..width {
            sheet.put_pixel(x, y, image::Rgba(panels[1]));
        }
    }
    for (i, look) in looks.iter().enumerate() {
        for row in 0..2_i64 {
            let mut x = i64::from(i as u32 * 160) + 10;
            for size in [22_u32, 44, 64] {
                let picture = image::RgbaImage::from_raw(size, size, tray_icon::render(look, size)).expect("size");
                image::imageops::overlay(&mut sheet, &picture, x, row * 84 + 42 - i64::from(size / 2));
                x += i64::from(size) + 8;
            }
        }
    }
    sheet.save(format!("{dir}/tray.png")).expect("save");
    let view = View {
        lon: 10.45,
        lat: 51.2,
        zoom: 5.6,
        width: 900,
        height: 620,
    };
    let rgba = vector::draw(&view, vector::DARK);
    image::RgbaImage::from_raw(900, 620, rgba)
        .expect("size")
        .save(format!("{dir}/own-map.png"))
        .expect("save");
}
