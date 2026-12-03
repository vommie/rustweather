//! The tray picture, drawn from the app's own SVG pieces: Tabler's digits on a flat tile in the temperature's color that
//! fills the canvas. Signs sit in the outer corners, each in a gap cut out of the tile, so the panel shows around them.

use resvg::{tiny_skia, usvg};

use crate::color::{self, Rgb};
use crate::model::Trend;

const DIGITS: [&str; 10] = [
    include_str!("../../../assets/tray/number-0.svgfrag"),
    include_str!("../../../assets/tray/number-1.svgfrag"),
    include_str!("../../../assets/tray/number-2.svgfrag"),
    include_str!("../../../assets/tray/number-3.svgfrag"),
    include_str!("../../../assets/tray/number-4.svgfrag"),
    include_str!("../../../assets/tray/number-5.svgfrag"),
    include_str!("../../../assets/tray/number-6.svgfrag"),
    include_str!("../../../assets/tray/number-7.svgfrag"),
    include_str!("../../../assets/tray/number-8.svgfrag"),
    include_str!("../../../assets/tray/number-9.svgfrag"),
];
const MINUS: &str = include_str!("../../../assets/tray/minus.svgfrag");

const STALE_TILE: Rgb = Rgb(0x5c, 0x60, 0x70);
const STALE_INK: Rgb = Rgb(0xe6, 0xe9, 0xef);
const WHITE: Rgb = Rgb(0xff, 0xff, 0xff);
const RAIN_DOT: &str = "#3daee9";
const ALERT: &str = "#fdbc4b";
/// The exclamation mark inside the warning triangle.
const ALERT_MARK: &str = "#1b1e24";
/// The trend disc sits on the bare panel, so it is a neutral gray that reads on light and dark panels alike.
const TREND_DISC: &str = "#5c6370";

/// The canvas is 44 units, 2 units per pixel of a 22 px panel icon.
const CANVAS: f64 = 44.0;
/// Corner radius of the tile, which fills the whole canvas.
const TILE_RADIUS: f64 = 9.0;
/// The signs are drawn on a 128 grid (the icon family's), scaled to the canvas.
const SIGN_GRID: f64 = 128.0;
/// Radius of a sign and the width of the transparent gap around it, on the 128 grid.
const SIGN_RADIUS: f64 = 14.0;
const SIGN_GAP: f64 = 5.0;
/// Centers of the two signs on the 128 grid: top right (warning or rain) and bottom right (trend).
const TOP_SIGN: (f64, f64) = (114.0, 14.0);
const BOTTOM_SIGN: (f64, f64) = (114.0, 114.0);
/// Line width of the digits, in canvas units, whatever their scale: 2 px at 22 px.
const STROKE: f64 = 4.0;
/// Space between two glyphs, in the units of Tabler's 24 box.
const GAP: f64 = 3.5;
/// Tabler's digits are 16 units tall in their 24 box.
const GLYPH_HEIGHT: f64 = 16.0;
/// Tallest the digits get (a single digit), stroke included: a bit more than half the canvas.
const MAX_HEIGHT: f64 = 24.0;
/// Least room between the digits and the tile's left and right edge.
const SIDE_PADDING: f64 = 4.0;
/// Least room between the digits and a sign's gap, so they never run under a corner.
const CLEARANCE: f64 = 1.0;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Look {
    /// None = no data yet.
    pub temperature: Option<f32>,
    pub stale: bool,
    pub rain_soon: bool,
    pub alert: bool,
    pub trend: Trend,
    pub background: Option<Rgb>,
    pub foreground: Option<Rgb>,
}

/// One glyph: its path and where it sits horizontally in Tabler's 24 box, for optical centering.
#[derive(Clone, Copy)]
struct Glyph {
    path: &'static str,
    left: f64,
    right: f64,
}

fn digit(n: usize) -> Glyph {
    // The 1 is narrower than the others; every other digit fills 8..16.
    let (left, right) = if n == 1 { (8.0, 13.0) } else { (8.0, 16.0) };
    Glyph {
        path: DIGITS.get(n).copied().unwrap_or(DIGITS[0]),
        left,
        right,
    }
}

const MINUS_GLYPH: Glyph = Glyph {
    path: MINUS,
    left: 9.0,
    right: 15.0,
};

/// The glyphs of the rounded temperature.
fn glyphs(temperature: f32) -> Vec<Glyph> {
    let rounded = temperature.round() as i32;
    let mut out = Vec::new();
    if rounded < 0 {
        out.push(MINUS_GLYPH);
    }
    for byte in rounded.unsigned_abs().to_string().bytes() {
        out.push(digit(usize::from(byte - b'0')));
    }
    out
}

/// A sign's center and the radius of its gap, in canvas units.
fn gap_circle(center: (f64, f64)) -> (f64, f64, f64) {
    let k = CANVAS / SIGN_GRID;
    (center.0 * k, center.1 * k, (SIGN_RADIUS + SIGN_GAP) * k)
}

/// The box of the digits (left, top, right, bottom), stroke included, centered on the canvas.
#[derive(Debug, Clone, Copy)]
struct DigitBox {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

fn digit_box(width: f64, scale: f64) -> DigitBox {
    let half_width = (width * scale + STROKE) / 2.0;
    let half_height = (GLYPH_HEIGHT * scale + STROKE) / 2.0;
    let mid = CANVAS / 2.0;
    DigitBox {
        left: mid - half_width,
        top: mid - half_height,
        right: mid + half_width,
        bottom: mid + half_height,
    }
}

/// Distance from a point to a box (0 inside).
fn distance(b: DigitBox, x: f64, y: f64) -> f64 {
    let dx = (b.left - x).max(x - b.right).max(0.0);
    let dy = (b.top - y).max(y - b.bottom).max(0.0);
    dx.hypot(dy)
}

/// Whether digits of this box keep their room: to the tile's sides and to both signs' gaps, shown or not, so the
/// number keeps its size when a sign comes or goes.
fn fits(b: DigitBox) -> bool {
    let tall = b.bottom - b.top <= MAX_HEIGHT + 1e-9;
    let sides = b.left >= SIDE_PADDING - 1e-9 && b.right <= CANVAS - SIDE_PADDING + 1e-9;
    let clear = [TOP_SIGN, BOTTOM_SIGN].into_iter().all(|center| {
        let (x, y, r) = gap_circle(center);
        distance(b, x, y) >= r + CLEARANCE - 1e-9
    });
    tall && sides && clear
}

/// The largest scale of Tabler's box at which the glyphs fit, by bisection (`fits` only gets worse as they grow).
fn fit_scale(width: f64) -> f64 {
    let (mut low, mut high) = (0.0_f64, 4.0_f64);
    for _ in 0..50 {
        let mid = (low + high) / 2.0;
        if fits(digit_box(width, mid)) {
            low = mid;
        } else {
            high = mid;
        }
    }
    low
}

/// Width of the glyphs as a group, in the units of Tabler's 24 box.
fn group_width(glyphs: &[Glyph]) -> f64 {
    let width: f64 = glyphs.iter().map(|g| g.right - g.left).sum();
    width + GAP * glyphs.len().saturating_sub(1) as f64
}

/// The digits, as large as their room allows, centered as a group.
fn digits_svg(glyphs: &[Glyph], ink: Rgb) -> String {
    let width = group_width(glyphs);
    let scale = fit_scale(width);
    let mut x = (CANVAS - width * scale) / 2.0;
    let mut out = String::new();
    for glyph in glyphs {
        let tx = x - glyph.left * scale;
        let ty = CANVAS / 2.0 - 12.0 * scale;
        let (path, stroke, color) = (glyph.path, STROKE / scale, ink.hex());
        out.push_str(&format!(
            r#"<g transform="translate({tx} {ty}) scale({scale})" fill="none" stroke="{color}" stroke-width="{stroke}" stroke-linecap="round" stroke-linejoin="round">{path}</g>"#
        ));
        x += (glyph.right - glyph.left + GAP) * scale;
    }
    out
}

/// The sign in the top right corner: the warning hides the rain dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TopSign {
    Alert,
    Rain,
}

fn top_sign(look: &Look) -> Option<TopSign> {
    if look.alert {
        Some(TopSign::Alert)
    } else if look.rain_soon {
        Some(TopSign::Rain)
    } else {
        None
    }
}

/// The signs, drawn on the 128 grid.
fn signs_svg(top: Option<TopSign>, trend: Trend) -> String {
    let mut out = String::new();
    let (x, y) = TOP_SIGN;
    match top {
        Some(TopSign::Alert) => out.push_str(&format!(
            r#"<path d="M{x} {} L{} {} L{} {} Z" fill="{ALERT}" stroke="{ALERT}" stroke-width="3" stroke-linejoin="round"/><rect x="{}" y="{}" width="4.4" height="10" rx="1.5" fill="{ALERT_MARK}"/><circle cx="{x}" cy="{}" r="2.4" fill="{ALERT_MARK}"/>"#,
            y - 13.0,
            x + 14.0,
            y + 12.0,
            x - 14.0,
            y + 12.0,
            x - 2.2,
            y - 6.0,
            y + 8.0
        )),
        Some(TopSign::Rain) => {
            out.push_str(&format!(r#"<circle cx="{x}" cy="{y}" r="{SIGN_RADIUS}" fill="{RAIN_DOT}"/>"#));
        }
        None => {}
    }
    // A filled arrow: a stroked one turns to mush in a disc of 5 px.
    let tip = match trend {
        Trend::Up => Some(-1.0),
        Trend::Down => Some(1.0),
        Trend::Steady => None,
    };
    if let Some(dir) = tip {
        let (x, y) = BOTTOM_SIGN;
        let points = [
            (0.0, 10.0),
            (9.0, -1.0),
            (3.5, -1.0),
            (3.5, -10.0),
            (-3.5, -10.0),
            (-3.5, -1.0),
            (-9.0, -1.0),
        ];
        let path: Vec<String> = points
            .iter()
            .map(|(px, py)| format!("{} {}", x + px, y + dir * py))
            .collect();
        out.push_str(&format!(
            r#"<circle cx="{x}" cy="{y}" r="{SIGN_RADIUS}" fill="{TREND_DISC}"/><path d="M{}Z" fill="{}"/>"#,
            path.join(" L"),
            WHITE.hex()
        ));
    }
    out
}

/// The picture as SVG. White digits on a deep tile read well on dark and on light panels; signs sit in the corners.
pub fn svg(look: &Look) -> String {
    let (tile, ink) = match (look.temperature, look.stale) {
        (Some(t), false) => (
            look.background.unwrap_or_else(|| color::tile(t)),
            look.foreground.unwrap_or(WHITE),
        ),
        _ => (STALE_TILE, STALE_INK),
    };
    let top = top_sign(look);
    let trend = look.trend;
    let mut gaps = Vec::new();
    if top.is_some() {
        gaps.push(gap_circle(TOP_SIGN));
    }
    if trend != Trend::Steady {
        gaps.push(gap_circle(BOTTOM_SIGN));
    }
    let mut body = String::new();
    let tile_group = if gaps.is_empty() {
        "<g>".to_owned()
    } else {
        body.push_str(r##"<defs><mask id="gaps" maskUnits="userSpaceOnUse" x="0" y="0" width="44" height="44"><rect width="44" height="44" fill="#fff"/>"##);
        for (x, y, r) in &gaps {
            body.push_str(&format!(r##"<circle cx="{x}" cy="{y}" r="{r}" fill="#000"/>"##));
        }
        body.push_str("</mask></defs>");
        r#"<g mask="url(#gaps)">"#.to_owned()
    };
    body.push_str(&tile_group);
    body.push_str(&format!(
        r#"<rect width="{CANVAS}" height="{CANVAS}" rx="{TILE_RADIUS}" fill="{}"/>"#,
        tile.hex()
    ));
    match look.temperature {
        Some(t) => body.push_str(&digits_svg(&glyphs(t), ink)),
        None => body.push_str(&digits_svg(&[MINUS_GLYPH], ink)),
    }
    body.push_str("</g>");
    let signs = signs_svg(top, trend);
    if !signs.is_empty() {
        body.push_str(&format!(r#"<g transform="scale({})">{signs}</g>"#, CANVAS / SIGN_GRID));
    }
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 44 44">{body}</svg>"#)
}

/// Renders to straight RGBA, `size` × `size`.
pub fn render(look: &Look, size: u32) -> Vec<u8> {
    let Ok(tree) = usvg::Tree::from_str(&svg(look), &usvg::Options::default()) else {
        return vec![0; (size * size * 4) as usize];
    };
    let Some(mut pixmap) = tiny_skia::Pixmap::new(size, size) else {
        return Vec::new();
    };
    let k = size as f32 / 44.0;
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut pixmap.as_mut());
    pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pixels of a picture rendered at 128 px, so one pixel is one unit of the sign grid.
    fn pixel(rgba: &[u8], x: usize, y: usize) -> [u8; 4] {
        let at = (y * 128 + x) * 4;
        [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
    }

    /// Distance of a pixel's center from a point of the sign grid.
    fn from(center: (f64, f64), x: usize, y: usize) -> f64 {
        (x as f64 + 0.5 - center.0).hypot(y as f64 + 0.5 - center.1)
    }

    fn look(temperature: f32) -> Look {
        Look {
            temperature: Some(temperature),
            ..Look::default()
        }
    }

    #[test]
    fn every_case_renders() {
        for t in [-12.0, -3.4, 0.0, 9.0, 31.0, 104.0] {
            for trend in [Trend::Up, Trend::Down, Trend::Steady] {
                let look = Look {
                    rain_soon: true,
                    trend,
                    ..look(t)
                };
                let rgba = render(&look, 44);
                assert_eq!(rgba.len(), 44 * 44 * 4);
                assert!(rgba.chunks(4).any(|p| p[3] == 255));
            }
        }
    }

    #[test]
    fn digits_keep_their_room() {
        for t in -99..=199 {
            let width = group_width(&glyphs(t as f32));
            let b = digit_box(width, fit_scale(width));
            assert!(fits(b), "{t}");
            assert!(b.bottom - b.top <= MAX_HEIGHT + 1e-9, "{t}");
            assert!(
                b.left >= SIDE_PADDING - 1e-9 && b.right <= CANVAS - SIDE_PADDING + 1e-9,
                "{t}"
            );
            for center in [TOP_SIGN, BOTTOM_SIGN] {
                let (x, y, r) = gap_circle(center);
                assert!(distance(b, x, y) >= r + CLEARANCE - 1e-9, "{t}");
            }
        }
    }

    #[test]
    fn digits_stay_large() {
        let height = |t: f32| {
            let width = group_width(&glyphs(t));
            let b = digit_box(width, fit_scale(width));
            b.bottom - b.top
        };
        // One digit gets the most room, two nearly half the canvas, three ("-12") a bit less.
        assert!((height(7.0) - MAX_HEIGHT).abs() < 1e-6);
        assert!(height(18.0) >= 0.48 * CANVAS, "{}", height(18.0));
        assert!(height(-12.0) >= 0.42 * CANVAS, "{}", height(-12.0));
        assert!(height(-12.0) < height(18.0) && height(18.0) < height(7.0));
    }

    #[test]
    fn digits_never_run_under_a_sign() {
        for t in [-88.0, -12.0, 3.0, 18.0, 88.0, 104.0, 111.0] {
            let look = Look {
                background: Some(Rgb(0, 0, 0)),
                foreground: Some(WHITE),
                ..look(t)
            };
            let rgba = render(&look, 128);
            for y in 0..128 {
                for x in 0..128 {
                    let near = [TOP_SIGN, BOTTOM_SIGN]
                        .into_iter()
                        .any(|c| from(c, x, y) <= SIGN_RADIUS + SIGN_GAP);
                    if near {
                        assert_eq!(pixel(&rgba, x, y)[0], 0, "ink at {x},{y} for {t}");
                    }
                }
            }
        }
    }

    #[test]
    fn signs_sit_in_transparent_gaps() {
        let look = Look {
            rain_soon: true,
            trend: Trend::Up,
            ..look(18.0)
        };
        let rgba = render(&look, 128);
        for y in 0..128 {
            for x in 0..128 {
                for center in [TOP_SIGN, BOTTOM_SIGN] {
                    let d = from(center, x, y);
                    if (SIGN_RADIUS + 1.0..=SIGN_RADIUS + SIGN_GAP - 1.0).contains(&d) {
                        assert_eq!(pixel(&rgba, x, y)[3], 0, "gap not clear at {x},{y}");
                    }
                }
            }
        }
        // The signs themselves: the rain dot's color, the neutral disc.
        assert_eq!(pixel(&rgba, 106, 14), [0x3d, 0xae, 0xe9, 255]);
        assert_eq!(pixel(&rgba, 103, 114), [0x5c, 0x63, 0x70, 255]);
    }

    #[test]
    fn no_gap_without_a_sign() {
        let rgba = render(&look(18.0), 128);
        let tile = color::tile(18.0);
        for (x, y) in [(97, 14), (97, 114), (114, 31), (114, 97)] {
            assert_eq!(pixel(&rgba, x, y), [tile.0, tile.1, tile.2, 255], "{x},{y}");
        }
        // Only the trend: the top right stays whole, the bottom right gets its gap.
        let trend = Look {
            trend: Trend::Down,
            ..look(18.0)
        };
        let rgba = render(&trend, 128);
        assert_eq!(pixel(&rgba, 97, 14)[3], 255);
        assert_eq!(pixel(&rgba, 97, 114)[3], 0);
    }

    #[test]
    fn alert_hides_the_rain_dot() {
        let both = Look {
            alert: true,
            rain_soon: true,
            ..look(24.0)
        };
        let svg = svg(&both);
        assert!(svg.contains(ALERT));
        assert!(!svg.contains(RAIN_DOT));
        assert!(svg.contains(r#"mask="url(#gaps)""#));
    }

    #[test]
    fn trend_arrow_points_its_way() {
        for (trend, tip) in [(Trend::Up, 104.0), (Trend::Down, 124.0)] {
            let look = Look { trend, ..look(3.0) };
            let svg = svg(&look);
            assert!(svg.contains(TREND_DISC));
            assert!(svg.contains(&format!("M{} {tip} ", BOTTOM_SIGN.0)), "{svg}");
        }
        assert!(!svg(&look(3.0)).contains(TREND_DISC));
    }

    #[test]
    fn own_colors_win() {
        let look = Look {
            background: Some(Rgb(0x12, 0x34, 0x56)),
            foreground: Some(Rgb(0xab, 0xcd, 0xef)),
            ..look(18.0)
        };
        let svg = svg(&look);
        assert!(svg.contains("#123456") && svg.contains("#abcdef"));
    }

    #[test]
    fn no_data_is_a_gray_tile() {
        assert!(svg(&Look::default()).contains(&STALE_TILE.hex()));
        let stale = Look {
            stale: true,
            ..look(17.0)
        };
        assert!(svg(&stale).contains(&STALE_TILE.hex()));
    }

    #[test]
    fn minus_gets_a_glyph() {
        assert_eq!(glyphs(-12.0).len(), 3);
        assert_eq!(glyphs(9.4).len(), 1);
        assert_eq!(glyphs(-0.2).len(), 1);
    }
}
