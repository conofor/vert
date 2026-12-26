//! The painted surfaces of the window: the backdrop with its lights, the
//! gradients of the accent buttons and the small animations.
//!
//! Everything here paints with meshes whose vertices carry colours, so a
//! gradient needs no texture: the graphics card interpolates between the
//! vertices, and a fan of triangles from the centre of a convex shape fills
//! it exactly.

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Arc;

use egui::epaint::Vertex;
use egui::epaint::{Mesh, WHITE_UV};
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, TextureId, Vec2, pos2, vec2};

use crate::theme::{self, Palette};

/// Segments of a quarter of the outline of a rounded shape.
const CURVE_STEPS: usize = 10;
/// About how far apart the vertices of the backdrop grid are, in points. The
/// lights of the backdrop are curved, and a triangle can only shade flat:
/// close vertices keep their curves smooth.
const GRID_STEP: f32 = 12.0;

/// Paints the backdrop of the window inside `rect`: a gradient from top to
/// bottom with its soft lights on top, inside rounded corners.
pub fn backdrop(painter: &Painter, rect: Rect, palette: &Palette) {
    let corner = f32::from(palette.radius)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5);
    let shade = |pos: Pos2| shade(pos, rect, palette);
    if palette.glows.is_empty() && palette.backdrop[0] == palette.backdrop[1] {
        painter.rect_filled(rect, palette.radius, palette.backdrop[0]);
        return;
    }

    let mut mesh = Mesh::with_texture(TextureId::default());
    let push = |mesh: &mut Mesh, pos: Pos2| -> u32 {
        let index = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex {
            pos,
            uv: WHITE_UV,
            color: shade(pos),
        });
        index
    };

    // The inside is a grid; its rim anchors the band that goes out to the
    // edges, and the four corners are fans that round them off. Together they
    // cover exactly the rounded rectangle, so nothing leaks past a corner.
    let inner = rect.shrink(corner);
    let columns = (inner.width() / GRID_STEP).ceil().max(2.0) as usize;
    let rows = (inner.height() / GRID_STEP).ceil().max(2.0) as usize;
    let x = |column: usize| inner.left() + inner.width() * column as f32 / columns as f32;
    let y = |row: usize| inner.top() + inner.height() * row as f32 / rows as f32;
    for row in 0..=rows {
        for column in 0..=columns {
            push(&mut mesh, pos2(x(column), y(row)));
        }
    }
    let vertex = |column: usize, row: usize| (row * (columns + 1) + column) as u32;
    for row in 0..rows {
        for column in 0..columns {
            mesh.add_triangle(
                vertex(column, row),
                vertex(column + 1, row),
                vertex(column, row + 1),
            );
            mesh.add_triangle(
                vertex(column + 1, row),
                vertex(column + 1, row + 1),
                vertex(column, row + 1),
            );
        }
    }
    let mut band = |inside: Pos2, next_inside: Pos2, outside: Pos2, next_outside: Pos2| {
        let a = push(&mut mesh, inside);
        let b = push(&mut mesh, next_inside);
        let c = push(&mut mesh, outside);
        let d = push(&mut mesh, next_outside);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(b, d, c);
    };
    for column in 0..columns {
        let (left, right) = (x(column), x(column + 1));
        band(
            pos2(left, inner.top()),
            pos2(right, inner.top()),
            pos2(left, rect.top()),
            pos2(right, rect.top()),
        );
        band(
            pos2(left, inner.bottom()),
            pos2(right, inner.bottom()),
            pos2(left, rect.bottom()),
            pos2(right, rect.bottom()),
        );
    }
    for row in 0..rows {
        let (top, bottom) = (y(row), y(row + 1));
        band(
            pos2(inner.left(), top),
            pos2(inner.left(), bottom),
            pos2(rect.left(), top),
            pos2(rect.left(), bottom),
        );
        band(
            pos2(inner.right(), top),
            pos2(inner.right(), bottom),
            pos2(rect.right(), top),
            pos2(rect.right(), bottom),
        );
    }
    let corners = [
        (inner.left_top(), PI),
        (inner.right_top(), PI + FRAC_PI_2),
        (inner.right_bottom(), 0.0),
        (inner.left_bottom(), FRAC_PI_2),
    ];
    for (center, start) in corners {
        let pivot = push(&mut mesh, center);
        let mut previous = None;
        for step in 0..=CURVE_STEPS {
            let angle = start + FRAC_PI_2 * step as f32 / CURVE_STEPS as f32;
            let point = center + corner * vec2(angle.cos(), angle.sin());
            let current = push(&mut mesh, point);
            if let Some(previous) = previous {
                mesh.add_triangle(pivot, previous, current);
            }
            previous = Some(current);
        }
    }
    painter.add(egui::Shape::Mesh(Arc::new(mesh)));
}

/// The colour of the backdrop at `pos`.
fn shade(pos: Pos2, rect: Rect, palette: &Palette) -> Color32 {
    let height = rect.height().max(1.0);
    let mut color = theme::mix(
        palette.backdrop[0],
        palette.backdrop[1],
        ((pos.y - rect.top()) / height).clamp(0.0, 1.0),
    );
    for glow in palette.glows {
        let center = rect.min + vec2(glow.at[0] * rect.width(), glow.at[1] * rect.height());
        let reach = glow.radius * rect.width();
        let distance = (pos - center).length() / reach;
        // A light is brightest at its centre and fades out smoothly.
        let strength = (1.0 - distance).clamp(0.0, 1.0).powi(2);
        let alpha = (f32::from(glow.brightness) * strength).round() as u8;
        if alpha > 0 {
            color = color
                + Color32::from_rgba_unmultiplied(
                    glow.color.r(),
                    glow.color.g(),
                    glow.color.b(),
                    alpha,
                );
        }
    }
    color
}

/// A circle filled with a gradient from the top-left to the bottom-right.
pub fn circle_gradient(painter: &Painter, center: Pos2, radius: f32, from: Color32, to: Color32) {
    // The plain circle underneath gives the edge its anti-aliasing.
    painter.circle_filled(center, radius, theme::mix(from, to, 0.5));
    let reach = radius * std::f32::consts::SQRT_2;
    let color = |pos: Pos2| {
        let offset = pos - center;
        theme::mix(
            from,
            to,
            (0.5 + (offset.x + offset.y) / (2.0 * reach)).clamp(0.0, 1.0),
        )
    };
    let mut mesh = Mesh::with_texture(TextureId::default());
    let push = |mesh: &mut Mesh, pos: Pos2| -> u32 {
        let index = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex {
            pos,
            uv: WHITE_UV,
            color: color(pos),
        });
        index
    };
    let pivot = push(&mut mesh, center);
    let mut previous = None;
    for step in 0..=24 {
        let angle = 2.0 * PI * step as f32 / 24.0;
        let current = push(&mut mesh, center + radius * vec2(angle.cos(), angle.sin()));
        if let Some(previous) = previous {
            mesh.add_triangle(pivot, previous, current);
        }
        previous = Some(current);
    }
    painter.add(egui::Shape::Mesh(Arc::new(mesh)));
}

/// A rounded rectangle filled with a vertical gradient, `from` at the top.
pub fn rect_gradient(
    painter: &Painter,
    rect: Rect,
    corner: impl Into<CornerRadius>,
    from: Color32,
    to: Color32,
) {
    let corner = corner.into();
    if from == to {
        painter.rect_filled(rect, corner, from);
        return;
    }
    painter.rect_filled(rect, corner, theme::mix(from, to, 0.5));
    let height = rect.height().max(1.0);
    let color = |pos: Pos2| theme::mix(from, to, ((pos.y - rect.top()) / height).clamp(0.0, 1.0));
    fill_fan(painter, outline(rect, corner, 0.0), &color);
}

/// Fills the convex `outline` polygon with a fan of triangles from its
/// centre, each vertex coloured by `color`.
pub fn fill_fan(painter: &Painter, outline: Vec<Pos2>, color: &impl Fn(Pos2) -> Color32) {
    let center = outline
        .iter()
        .fold(Pos2::ZERO, |sum, point| sum + point.to_vec2())
        / outline.len() as f32;
    let mut mesh = Mesh::with_texture(TextureId::default());
    let push = |mesh: &mut Mesh, pos: Pos2| -> u32 {
        let index = mesh.vertices.len() as u32;
        mesh.vertices.push(Vertex {
            pos,
            uv: WHITE_UV,
            color: color(pos),
        });
        index
    };
    let pivot = push(&mut mesh, center);
    let mut previous = None;
    let mut first = None;
    for point in outline {
        let current = push(&mut mesh, point);
        if let Some(previous) = previous {
            mesh.add_triangle(pivot, previous, current);
        } else {
            first = Some(current);
        }
        previous = Some(current);
    }
    // The last triangle closes the ring, back to the first point.
    if let (Some(previous), Some(first)) = (previous, first) {
        mesh.add_triangle(pivot, previous, first);
    }
    painter.add(egui::Shape::Mesh(Arc::new(mesh)));
}

/// A soft shadow under a rounded rectangle: strongest at the edge of the
/// rectangle, gone `blur` points beyond it, and moved by `offset`.
///
/// The shadow of egui itself is one straight ramp, which reads as a dark box
/// around whatever casts it. This one is built of rings whose colours follow
/// a curve, and the graphics card blends them into a falloff that eases out.
pub fn shadow_shape(
    rect: Rect,
    corner: impl Into<CornerRadius>,
    color: Color32,
    blur: f32,
    offset: Vec2,
) -> egui::Shape {
    /// Where the rings are, as a fraction of the blur: well inside the
    /// rectangle, at its edge, and then three steps out into the fade.
    const RINGS: [f32; 6] = [-1.0, 0.0, 0.25, 0.5, 0.75, 1.0];
    /// How much of the colour a ring carries: all of it up to the edge of
    /// the rectangle, then a fade that loses it quickly at first and slowly
    /// at the end, as a blurred shadow does.
    fn strength(ring: f32) -> f32 {
        if ring <= 0.0 {
            1.0
        } else {
            (1.0 - ring).powi(2)
        }
    }

    let corner = corner.into();
    if blur <= 0.0 || color.a() == 0 {
        return egui::Shape::Noop;
    }
    let rect = rect.translate(offset);
    let inside = outline(rect, corner, -blur);
    let count = inside.len();
    let mut mesh = Mesh::with_texture(TextureId::default());
    let ring = |mesh: &mut Mesh, points: &[Pos2], at: f32| {
        let start = mesh.vertices.len();
        let color = color.gamma_multiply(strength(at));
        mesh.vertices.extend(points.iter().map(|pos| Vertex {
            pos: *pos,
            uv: WHITE_UV,
            color,
        }));
        start
    };
    let mut previous = ring(&mut mesh, &inside, RINGS[0]);
    for at in RINGS[1..].iter().map(|at| at * blur) {
        let points = outline(rect, corner, at);
        let current = ring(&mut mesh, &points, at / blur);
        for i in 0..count {
            let j = (i + 1) % count;
            mesh.add_triangle(
                (previous + i) as u32,
                (previous + j) as u32,
                (current + i) as u32,
            );
            mesh.add_triangle(
                (previous + j) as u32,
                (current + j) as u32,
                (current + i) as u32,
            );
        }
        previous = current;
    }
    // The middle of the innermost ring is left to whatever casts the shadow
    // to cover; it is filled all the same, for a shadow thrown far to one side.
    egui::Shape::Vec(vec![
        egui::Shape::convex_polygon(inside, color, egui::Stroke::NONE),
        egui::Shape::Mesh(Arc::new(mesh)),
    ])
}

/// The outline of a rounded rectangle grown by `grow` points on every side,
/// the corners rounding more as it grows, going round clockwise from the
/// top-left corner.
fn outline(rect: Rect, corner: CornerRadius, grow: f32) -> Vec<Pos2> {
    let size = (rect.size() + Vec2::splat(2.0 * grow)).max(Vec2::ZERO);
    let rect = Rect::from_center_size(rect.center(), size);
    let clamp = |radius: u8| {
        (f32::from(radius) + grow)
            .max(0.0)
            .min(rect.width() * 0.5)
            .min(rect.height() * 0.5)
    };
    let radii = [
        clamp(corner.nw),
        clamp(corner.ne),
        clamp(corner.se),
        clamp(corner.sw),
    ];
    let centers = [
        pos2(rect.left() + radii[0], rect.top() + radii[0]),
        pos2(rect.right() - radii[1], rect.top() + radii[1]),
        pos2(rect.right() - radii[2], rect.bottom() - radii[2]),
        pos2(rect.left() + radii[3], rect.bottom() - radii[3]),
    ];
    let starts = [PI, PI * 1.5, 0.0, FRAC_PI_2];
    let mut points = Vec::with_capacity(4 * (CURVE_STEPS + 1));
    for ((center, start), radius) in centers.iter().zip(starts).zip(radii) {
        for step in 0..=CURVE_STEPS {
            let angle = start + FRAC_PI_2 * step as f32 / CURVE_STEPS as f32;
            points.push(*center + radius * vec2(angle.cos(), angle.sin()));
        }
    }
    points
}

/// Four bars that dance while the voice speaks.
pub fn equalizer(painter: &Painter, rect: Rect, time: f32, color: Color32) {
    const BARS: usize = 4;
    let gap = rect.width() * 0.14;
    let width = (rect.width() - gap * (BARS - 1) as f32) / BARS as f32;
    for bar in 0..BARS {
        let phase = time * (6.5 + bar as f32 * 1.4) + bar as f32 * 1.9;
        let level = 0.28 + 0.72 * (0.5 + 0.5 * phase.sin());
        let height = rect.height() * level;
        let left = rect.left() + bar as f32 * (width + gap);
        let bar_rect = Rect {
            min: pos2(left, rect.center().y - height * 0.5),
            max: pos2(left + width, rect.center().y + height * 0.5),
        };
        painter.rect_filled(bar_rect, width * 0.5, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outline_goes_round_the_rectangle() {
        let rect = Rect {
            min: pos2(0.0, 0.0),
            max: pos2(100.0, 50.0),
        };
        let points = outline(rect, CornerRadius::same(8), 0.0);
        assert_eq!(points.len(), 4 * (CURVE_STEPS + 1));
        // Every point is inside the rectangle, none is cut off by a corner.
        for point in points {
            assert!(rect.contains(point), "{point:?}");
        }
        // A ring grown outward reaches `blur` beyond the rectangle on every side.
        let grown = outline(rect, CornerRadius::same(8), 10.0);
        let reach = Rect::from_min_max(
            grown.iter().fold(Pos2::ZERO, |min, p| min.min(*p)),
            grown.iter().fold(Pos2::ZERO, |max, p| max.max(*p)),
        );
        assert_eq!(reach.left(), rect.left() - 10.0);
        assert_eq!(reach.bottom(), rect.bottom() + 10.0);
    }

    #[test]
    fn a_shadow_is_opaque_inside_and_clear_beyond_its_blur() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 50.0));
        let shape = shadow_shape(rect, 10, theme::rgb(0x000000), 12.0, Vec2::ZERO);
        let egui::Shape::Vec(shapes) = &shape else {
            panic!("a shadow is a group of shapes");
        };
        // The alpha of the vertex of the mesh that lies at `pos`, when there is one.
        let alpha_at = |pos: Pos2| {
            shapes.iter().find_map(|shape| match shape {
                egui::Shape::Mesh(mesh) => mesh
                    .vertices
                    .iter()
                    .find(|vertex| (vertex.pos - pos).length() < 0.6)
                    .map(|vertex| vertex.color.a()),
                _ => None,
            })
        };
        // The innermost ring lies well inside the rectangle and is opaque.
        let inside = outline(rect, CornerRadius::from(10), -12.0);
        assert_eq!(alpha_at(inside[0]), Some(255));
        // The outermost ring lies `blur` beyond the rectangle and is clear.
        let outside = outline(rect, CornerRadius::from(10), 12.0);
        assert_eq!(alpha_at(outside[0]), Some(0));
        // Halfway out, it has lost more than half: the fade is quick at first.
        let halfway = outline(rect, CornerRadius::from(10), 6.0);
        assert!(alpha_at(halfway[0]).is_some_and(|alpha| alpha < 100));
        assert!(matches!(
            shadow_shape(rect, 10, Color32::WHITE, 0.0, Vec2::ZERO),
            egui::Shape::Noop
        ));
    }

    #[test]
    fn a_light_adds_to_the_backdrop() {
        let rect = Rect {
            min: pos2(0.0, 0.0),
            max: pos2(200.0, 100.0),
        };
        static LIGHT: [theme::Glow; 1] = [theme::Glow {
            at: [0.5, 0.5],
            radius: 0.5,
            color: theme::rgb(0xff0000),
            brightness: 200,
        }];
        let mut palette = Palette::DARK;
        palette.glows = &LIGHT;
        let centre = shade(pos2(100.0, 50.0), rect, &palette);
        let far = shade(pos2(0.0, 0.0), rect, &palette);
        assert!(
            centre.r() > far.r(),
            "{centre:?} should be redder than {far:?}"
        );
    }
}
