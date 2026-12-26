//! The mark of the application.
//!
//! A rounded square in the two colours of the accent, with a "V" whose long
//! arm sweeps upwards like a tick: the letter of the name and the sign that
//! the translation is done. The window draws it as curves; the icon that the
//! taskbar shows is made of pixels from the same numbers, so the two are
//! always the same mark.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};

use crate::{paint, theme};

/// The outline of the square is drawn in this many straight pieces.
const EDGE_STEPS: usize = 72;
/// Where the short arm of the letter begins, in the unit square of the mark.
const START: [f32; 2] = [0.265, 0.455];
/// Where the two arms meet.
const TURN: [f32; 2] = [0.425, 0.700];
/// The long arm is a curve from there to `END` that bends between these two
/// points, so that it leaves the turn almost sideways and rises ever steeper.
const BEND: [[f32; 2]; 2] = [[0.505, 0.640], [0.615, 0.470]];
const END: [f32; 2] = [0.745, 0.285];
/// Half the thickness of the letter, as a fraction of the mark.
const HALF_STROKE: f32 = 0.092;
/// The pieces the curve of the long arm is cut into.
const CURVE_STEPS: usize = 24;
/// The icon of the window, in pixels on a side. It is the only one the window
/// system is given, and whatever size the taskbar asks for is made from it:
/// this is four times what a panel shows even on a screen that doubles
/// everything, and still a few milliseconds to make at start-up.
pub(crate) const ICON_SIZE: u32 = 128;

/// Paints the mark in `rect`, in the colours of the accent of `palette`.
pub fn paint(painter: &Painter, rect: Rect, palette: &theme::Palette) {
    let edge = squircle(rect);
    let flat = theme::mix(palette.accent, palette.accent_end, 0.5);
    // The flat square underneath carries the anti-aliased edge of the mark;
    // the gradient is a fan of triangles that stops just short of it.
    painter.add(Shape::convex_polygon(edge.clone(), flat, Stroke::NONE));
    painter.add(Shape::closed_line(edge, Stroke::new(1.0, flat)));
    let inside = squircle(rect.shrink(1.0));
    paint::fill_fan(painter, inside, &|pos| {
        let [r, g, b] = colour(
            [
                (pos.x - rect.left()) / rect.width(),
                (pos.y - rect.top()) / rect.height(),
            ],
            palette.accent,
            palette.accent_end,
        );
        Color32::from_rgb(r.min(255.0) as u8, g.min(255.0) as u8, b.min(255.0) as u8)
    });
    let stroke = Stroke::new(HALF_STROKE * 2.0 * rect.width(), palette.on_accent);
    let letter: Vec<Pos2> = letter().iter().map(|point| place(rect, *point)).collect();
    painter.add(Shape::line(letter.clone(), stroke));
    // The ends of the arms and the turn between them are round; a line that
    // egui draws ends flat.
    for point in [
        &letter[0],
        &letter[1],
        letter.last().expect("the letter has points"),
    ] {
        painter.circle_filled(*point, stroke.width * 0.5, stroke.color);
    }
}

/// The icon of the window for the taskbar: the mark as pixels.
///
/// It is large, so that no desktop has to blow it up into blocks, and it
/// keeps one pair of colours whatever the theme of the window: it is seen on
/// the panel of the desktop, against whatever the desktop puts there.
pub fn icon() -> egui::IconData {
    icon_sized(ICON_SIZE)
}

/// The mark as pixels, `size` on a side: the same drawing at any size, for
/// the icon files a desktop shows beside the name of the application.
pub fn icon_sized(size: u32) -> egui::IconData {
    const TOP: Color32 = theme::rgb(0x36b5ff);
    const BOTTOM: Color32 = theme::rgb(0x2b6cf0);
    const WHITE: [f32; 3] = [255.0; 3];

    assert!(size > 0, "an icon has to have pixels");
    let side = size as f32;
    let letter = letter();
    // The letter is only looked for near itself: `reach` is how far from it a
    // point can be and still be touched by it, and `row` is where on each row
    // of the image that can be.
    let reach = HALF_STROKE + 2.0 / side;
    let row = |y: usize| {
        let at = (y as f32 + 0.5) / side;
        let mut from = f32::MAX;
        let mut to = f32::MIN;
        for segment in letter.windows(2) {
            let (a, b) = (segment[0], segment[1]);
            let along = b[1] - a[1];
            // The part of the segment that lies within `reach` of the row,
            // from `low` to `high` along it; a level segment is all of it.
            let (low, high) = if along.abs() < 1e-6 {
                (0.0, 1.0)
            } else {
                let to = |level: f32| ((level - a[1]) / along).clamp(0.0, 1.0);
                let (first, second) = (to(at - reach), to(at + reach));
                (first.min(second), first.max(second))
            };
            let (x, run) = (a[0], b[0] - a[0]);
            from = from.min((x + run * low).min(x + run * high) - reach);
            to = to.max((x + run * low).max(x + run * high) + reach);
        }
        (from * side).floor().clamp(0.0, side) as u32..(to * side).ceil().clamp(0.0, side) as u32
    };
    // Squared distances, and the one square root at the end: the letter is
    // looked for at thousands of points, and this is the quickest way.
    let nearest = |at: [f32; 2]| {
        letter
            .windows(2)
            .map(|segment| distance_squared(at, segment[0], segment[1]))
            .fold(f32::MAX, f32::min)
    };

    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        let down = (y as f32 + 0.5) / side;
        let near = row(y as usize);
        for x in 0..size {
            let at = [(x as f32 + 0.5) / side, down];
            // How far the point is outside the rounded square, in pixels.
            let (across, depth) = ((at[0] - 0.5) * 2.0, (at[1] - 0.5) * 2.0);
            let cover = if across.abs() < 0.7 && depth.abs() < 0.7 {
                1.0
            } else {
                let outside = (across.powi(4) + depth.powi(4)).sqrt().sqrt() - 1.0;
                (0.5 - outside * 0.5 * side).clamp(0.0, 1.0)
            };
            if cover == 0.0 {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let mut color = colour(at, TOP, BOTTOM);
            if near.contains(&x) {
                let ink = (0.5 - (nearest(at).sqrt() - HALF_STROKE) * side).clamp(0.0, 1.0);
                for channel in 0..3 {
                    color[channel] += (WHITE[channel] - color[channel]) * ink;
                }
            }
            rgba.extend_from_slice(&[
                color[0].min(255.0) as u8,
                color[1].min(255.0) as u8,
                color[2].min(255.0) as u8,
                (cover * 255.0).round() as u8,
            ]);
        }
    }
    egui::IconData {
        width: size,
        height: size,
        rgba,
    }
}

/// The outline of the rounded square `rect`, clockwise from its right edge.
///
/// It is a superellipse: a square whose corners turn without a break, like
/// the icons on a phone. A circle is the case where `x² + y² = 1` at the
/// edge; here it is `x⁴ + y⁴`.
fn squircle(rect: Rect) -> Vec<Pos2> {
    let center = rect.center();
    let half = rect.size() * 0.5;
    (0..EDGE_STEPS)
        .map(|step| {
            let angle = std::f32::consts::TAU * step as f32 / EDGE_STEPS as f32;
            let (sin, cos) = angle.sin_cos();
            // Farther from the centre than a circle would be, most of all towards the corners.
            let reach = 1.0 / (cos.powi(4) + sin.powi(4)).sqrt().sqrt();
            pos2(
                center.x + cos * reach * half.x,
                center.y + sin * reach * half.y,
            )
        })
        .collect()
}

/// The colour of the square at `at`, a point of its unit square: the accent
/// from the top-left corner to the bottom-right one, and a light from above.
/// The channels are floats so that the light can be added past the values a
/// pixel can hold and cut off only at the end.
fn colour(at: [f32; 2], top: impl Into<Color32>, bottom: impl Into<Color32>) -> [f32; 3] {
    let (top, bottom) = (top.into(), bottom.into());
    let across =
        (0.5 + (at[0] - 0.5 + (at[1] - 0.5)) * std::f32::consts::SQRT_2 * 0.5).clamp(0.0, 1.0);
    // White at the top edge, gone before the middle of the mark.
    let light = (1.0 - at[1] / 0.55).clamp(0.0, 1.0) * 40.0;
    [
        f32::from(top.r()) + (f32::from(bottom.r()) - f32::from(top.r())) * across + light,
        f32::from(top.g()) + (f32::from(bottom.g()) - f32::from(top.g())) * across + light,
        f32::from(top.b()) + (f32::from(bottom.b()) - f32::from(top.b())) * across + light,
    ]
}

/// A point of the unit square, placed in `rect`.
fn place(rect: Rect, point: [f32; 2]) -> Pos2 {
    pos2(
        rect.left() + point[0] * rect.width(),
        rect.top() + point[1] * rect.height(),
    )
}

/// The letter as one line, in the unit square: the short arm, then the curve
/// of the long one.
fn letter() -> Vec<[f32; 2]> {
    let mut points = vec![START, TURN];
    points.extend(
        (0..=CURVE_STEPS).map(|step| curve(TURN, BEND, END, step as f32 / CURVE_STEPS as f32)),
    );
    points
}

/// The point `at` of the cubic Bézier curve from `from` to `to` that bends
/// through the two points of `via`; `at` runs from 0 to 1.
fn curve(from: [f32; 2], via: [[f32; 2]; 2], to: [f32; 2], at: f32) -> [f32; 2] {
    let between = |a: [f32; 2], b: [f32; 2]| [a[0] + (b[0] - a[0]) * at, a[1] + (b[1] - a[1]) * at];
    let left = between(between(from, via[0]), between(via[0], via[1]));
    let right = between(between(via[0], via[1]), between(via[1], to));
    between(left, right)
}

/// The square of the distance from `at` to the segment from `a` to `b`.
fn distance_squared(at: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let along = [b[0] - a[0], b[1] - a[1]];
    let to = [at[0] - a[0], at[1] - a[1]];
    let part = ((to[0] * along[0] + to[1] * along[1])
        / (along[0] * along[0] + along[1] * along[1]))
        .clamp(0.0, 1.0);
    let off = [to[0] - part * along[0], to[1] - part * along[1]];
    off[0] * off[0] + off[1] * off[1]
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::vec2;

    #[test]
    fn the_letter_turns_upwards_and_stays_inside_the_mark() {
        let letter = letter();
        assert_eq!(letter.len(), 2 + CURVE_STEPS + 1);
        for [x, y] in letter.iter().copied() {
            assert!(HALF_STROKE < x && x < 1.0 - HALF_STROKE, "{x}");
            assert!(HALF_STROKE < y && y < 1.0 - HALF_STROKE, "{y}");
        }
        // The long arm rises all the way.
        for pair in letter[1..].windows(2) {
            assert!(pair[1][1] <= pair[0][1] + 1e-6, "{pair:?}");
        }
    }

    #[test]
    fn the_square_reaches_its_edges_and_no_further() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(30.0, 30.0));
        let edge = squircle(rect);
        assert_eq!(edge.len(), EDGE_STEPS);
        assert!(edge.iter().all(|point| rect.contains(*point)));
        // The middle of each side is on the side, as the outline of a circle would be.
        let right = edge[0];
        assert!((right.y - rect.center().y).abs() < 1e-3 && (right.x - rect.right()).abs() < 1e-3);
        // At 45° the outline is 2 to the power of 1/4 times as far from the
        // centre as a circle would be: that is what rounds the corners.
        let corner = edge[EDGE_STEPS / 8];
        let out = (corner - rect.center()).length() / 15.0;
        assert!((out - 2.0_f32.powf(0.25)).abs() < 0.01, "{out}");
    }

    #[test]
    fn the_icon_is_the_mark_in_the_round() {
        let started = std::time::Instant::now();
        let icon = icon();
        eprintln!(
            "the icon of {ICON_SIZE} pixels is made in {:?}",
            started.elapsed()
        );
        assert_eq!((icon.width, icon.height), (ICON_SIZE, ICON_SIZE));
        assert_eq!(icon.rgba.len(), (ICON_SIZE * ICON_SIZE * 4) as usize);
        check_the_mark(&icon, ICON_SIZE);
    }

    #[test]
    fn the_icon_files_are_the_same_drawing_at_other_sizes() {
        for size in [32, 512] {
            let icon = icon_sized(size);
            assert_eq!((icon.width, icon.height), (size, size));
            assert_eq!(icon.rgba.len(), (size * size * 4) as usize);
            check_the_mark(&icon, size);
        }
    }

    /// The corners of `icon` are clear, the middle of its top edge is blue
    /// and the short arm of the letter is white where it begins.
    fn check_the_mark(icon: &egui::IconData, size: u32) {
        let at = |x: f32, y: f32| -> [u8; 4] {
            let index =
                ((y * size as f32) as usize * size as usize + (x * size as f32) as usize) * 4;
            icon.rgba[index..index + 4].try_into().unwrap()
        };
        assert_eq!(at(0.02, 0.02)[3], 0);
        let top = at(0.5, 0.03);
        assert_eq!(top[3], 255);
        assert!(top[2] > 200 && top[0] < 100, "{top:?}");
        // The short arm of the letter is white where it begins.
        let arm = at(START[0], START[1]);
        assert!(arm[..3].iter().all(|channel| *channel > 240), "{arm:?}");
    }
}
