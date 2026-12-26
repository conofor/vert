//! The window frame drawn by the application.
//!
//! The OS decorations are switched off (see [`crate::app`]) and the whole window
//! is painted here: a rounded panel with a one-pixel border, a title bar that
//! moves the window, caption buttons, and invisible strips along the edges that
//! resize the window.

use egui::{
    Align, CornerRadius, CursorIcon, Id, Layout, PointerButton, Pos2, Rect, ResizeDirection, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, ViewportCommand, vec2,
};

use crate::{paint, theme};

/// Height of the title bar, in points.
pub const TITLE_BAR_HEIGHT: f32 = 46.0;
/// Width of the invisible strips along the window edges that resize the window.
pub const RESIZE_BORDER: f32 = 6.0;
/// Width of a caption button, in points.
pub const CAPTION_BUTTON_WIDTH: f32 = 46.0;
/// Space between the window border and the content on the sides and at the bottom.
pub const CONTENT_MARGIN: f32 = 8.0;
/// Paints the window frame and lays out the title bar and the content.
///
/// `title_bar` receives a horizontal UI aligned to the vertical centre of the
/// title bar, to the left of the caption buttons. `add_contents` receives the
/// area below the title bar.
pub fn window_frame(
    ui: &mut Ui,
    title_bar: impl FnOnce(&mut Ui),
    add_contents: impl FnOnce(&mut Ui),
) {
    let visuals = ui.style().visuals.clone();
    let palette = theme::palette(&visuals);
    let app_rect = ui.max_rect();
    ui.expand_to_include_rect(app_rect);

    let painter = ui.painter().clone();
    paint::backdrop(&painter, app_rect, palette);
    painter.rect_stroke(
        app_rect,
        palette.radius,
        Stroke::new(1.0, palette.border),
        StrokeKind::Inside,
    );

    // Bottom layer first, so that the title bar and the content stay on top of it.
    resize_edges(ui, app_rect);

    let title_rect = Rect {
        min: app_rect.min,
        max: Pos2 {
            x: app_rect.right(),
            y: app_rect.top() + TITLE_BAR_HEIGHT,
        },
    };
    title_bar_ui(ui, title_rect, title_bar);

    let content_rect = Rect {
        min: Pos2 {
            x: app_rect.left() + CONTENT_MARGIN,
            y: title_rect.bottom() + CONTENT_MARGIN,
        },
        max: Pos2 {
            x: app_rect.right() - CONTENT_MARGIN,
            y: app_rect.bottom() - CONTENT_MARGIN,
        },
    };
    let mut content = ui.new_child(UiBuilder::new().max_rect(content_rect));
    add_contents(&mut content);
}

fn title_bar_ui(ui: &mut Ui, rect: Rect, title_bar: impl FnOnce(&mut Ui)) {
    let painter = ui.painter().clone();
    let visuals = ui.visuals().clone();
    let palette = theme::palette(&visuals);
    painter.rect_filled(
        rect,
        CornerRadius {
            nw: palette.radius,
            ne: palette.radius,
            sw: 0,
            se: 0,
        },
        palette.chrome,
    );
    painter.hline(
        rect.left() + f32::from(palette.radius)..=rect.right() - f32::from(palette.radius),
        rect.bottom(),
        Stroke::new(1.0, palette.border_soft),
    );

    let response = ui.interact(rect, Id::unique("vert:title-bar"), Sense::click_and_drag());
    let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
    if response.double_clicked() {
        ui.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
    // Sent once, when the drag starts: the command is modal in the window system.
    if response.drag_started_by(PointerButton::Primary) {
        ui.send_viewport_cmd(ViewportCommand::StartDrag);
    }

    caption_buttons(ui, rect, maximized);

    let mut bar = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect {
                min: Pos2 {
                    x: rect.left() + 16.0,
                    y: rect.top(),
                },
                max: Pos2 {
                    x: rect.right() - 3.0 * CAPTION_BUTTON_WIDTH - 8.0,
                    y: rect.bottom(),
                },
            })
            .layout(Layout::left_to_right(Align::Center)),
    );
    title_bar(&mut bar);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Caption {
    Minimize,
    Maximize,
    Close,
}

fn caption_buttons(ui: &mut Ui, title: Rect, maximized: bool) {
    let mut right = title.right();
    // Right to left, so the close button ends up in the corner.
    for caption in [Caption::Close, Caption::Maximize, Caption::Minimize] {
        let rect = Rect {
            min: Pos2 {
                x: right - CAPTION_BUTTON_WIDTH,
                y: title.top(),
            },
            max: Pos2 {
                x: right,
                y: title.bottom(),
            },
        };
        right = rect.left();
        if !caption_button(ui, rect, caption) {
            continue;
        }
        let command = match caption {
            Caption::Minimize => ViewportCommand::Minimized(true),
            Caption::Maximize => ViewportCommand::Maximized(!maximized),
            Caption::Close => ViewportCommand::Close,
        };
        ui.send_viewport_cmd(command);
    }
}

/// A caption button drawn with lines rather than a font glyph, so it is crisp at
/// any size; the lines end round, as a glyph's would. Returns `true` on the frame
/// it is clicked.
fn caption_button(ui: &mut Ui, rect: Rect, caption: Caption) -> bool {
    const SIZE: f32 = 5.0;

    let id = Id::unique(("vert:caption", caption as u8));
    let response = ui.interact(rect, id, Sense::click());
    let hovered = response.hovered();
    let active = response.is_pointer_button_down_on();
    let hover = ui.ctx().animate_bool(id, hovered);
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let painter = ui.painter().clone();
    let fill = if caption == Caption::Close {
        // Red only when hovered, fading in; slightly darker while pressed.
        let mut color = if active {
            egui::Color32::from_rgb(196, 12, 27)
        } else {
            egui::Color32::from_rgb(232, 17, 35)
        };
        // Invisible at rest, like the caption buttons of other applications.
        color = color.gamma_multiply(hover);
        color
    } else {
        let color = if active {
            ui.visuals().widgets.active.weak_bg_fill
        } else {
            ui.visuals().widgets.hovered.weak_bg_fill
        };
        color.gamma_multiply(hover)
    };
    let (fill_rect, radius) = match caption {
        Caption::Close => (
            rect,
            CornerRadius {
                nw: 0,
                ne: ui.visuals().window_corner_radius.ne,
                sw: 0,
                se: 0,
            },
        ),
        _ => (rect.shrink2(vec2(4.0, 10.0)), CornerRadius::from(8)),
    };
    painter.rect_filled(fill_rect, radius, fill);

    let center = rect.center();
    let color = ui.visuals().text_color();
    let stroke = egui::Stroke::new(1.5, color);
    match caption {
        Caption::Minimize => {
            let (from, to) = (
                Pos2 {
                    x: center.x - SIZE,
                    y: center.y,
                },
                Pos2 {
                    x: center.x + SIZE,
                    y: center.y,
                },
            );
            painter.line_segment([from, to], stroke);
            for end in [from, to] {
                painter.circle_filled(end, stroke.width * 0.5, color);
            }
        }
        Caption::Maximize => {
            if ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
                // Two overlapping squares: "restore".
                let back = Rect::from_center_size(
                    Pos2 {
                        x: center.x + 2.0,
                        y: center.y - 2.0,
                    },
                    vec2(2.0 * SIZE, 2.0 * SIZE),
                );
                let front = Rect::from_center_size(
                    Pos2 {
                        x: center.x - 2.0,
                        y: center.y + 2.0,
                    },
                    vec2(2.0 * SIZE, 2.0 * SIZE),
                );
                painter.hline(back.left() + 2.0..=back.right(), back.top(), stroke);
                painter.vline(back.right(), back.top()..=back.bottom(), stroke);
                painter.circle_filled(
                    Pos2 {
                        x: back.right(),
                        y: back.top(),
                    },
                    stroke.width * 0.5,
                    color,
                );
                painter.rect_stroke(front, 2, stroke, StrokeKind::Middle);
            } else {
                painter.rect_stroke(
                    Rect::from_center_size(center, vec2(2.0 * SIZE, 2.0 * SIZE)),
                    2,
                    stroke,
                    StrokeKind::Middle,
                );
            }
        }
        Caption::Close => {
            let d = egui::vec2(SIZE, SIZE);
            let (from, to) = (center - d, center + d);
            let (other, end) = (
                Pos2 {
                    x: center.x + SIZE,
                    y: center.y - SIZE,
                },
                Pos2 {
                    x: center.x - SIZE,
                    y: center.y + SIZE,
                },
            );
            painter.line_segment([from, to], stroke);
            painter.line_segment([other, end], stroke);
            for at in [from, to, other, end] {
                painter.circle_filled(at, stroke.width * 0.5, color);
            }
        }
    }
    response.clicked()
}

/// Invisible drag strips along the edges and in the corners of the window. They
/// are added below everything else; corners come last so they win over edges.
fn resize_edges(ui: &mut Ui, outer: Rect) {
    if ui.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return;
    }
    let b = RESIZE_BORDER;
    let (left, right) = (outer.left(), outer.right());
    let (top, bottom) = (outer.top(), outer.bottom());
    let corner = b + 2.0;
    let strip = |min: Pos2, max: Pos2| Rect { min, max };
    let strips = [
        (
            strip(
                Pos2 {
                    x: left + corner,
                    y: top,
                },
                Pos2 {
                    x: right - corner,
                    y: top + b,
                },
            ),
            ResizeDirection::North,
            CursorIcon::ResizeVertical,
        ),
        (
            strip(
                Pos2 {
                    x: left + corner,
                    y: bottom - b,
                },
                Pos2 {
                    x: right - corner,
                    y: bottom,
                },
            ),
            ResizeDirection::South,
            CursorIcon::ResizeVertical,
        ),
        (
            strip(
                Pos2 {
                    x: left,
                    y: top + corner,
                },
                Pos2 {
                    x: left + b,
                    y: bottom - corner,
                },
            ),
            ResizeDirection::West,
            CursorIcon::ResizeHorizontal,
        ),
        (
            strip(
                Pos2 {
                    x: right - b,
                    y: top + corner,
                },
                Pos2 {
                    x: right,
                    y: bottom - corner,
                },
            ),
            ResizeDirection::East,
            CursorIcon::ResizeHorizontal,
        ),
        (
            strip(
                Pos2 { x: left, y: top },
                Pos2 {
                    x: left + corner,
                    y: top + corner,
                },
            ),
            ResizeDirection::NorthWest,
            CursorIcon::ResizeNwSe,
        ),
        (
            strip(
                Pos2 {
                    x: right - corner,
                    y: top,
                },
                Pos2 {
                    x: right,
                    y: top + corner,
                },
            ),
            ResizeDirection::NorthEast,
            CursorIcon::ResizeNeSw,
        ),
        (
            strip(
                Pos2 {
                    x: left,
                    y: bottom - corner,
                },
                Pos2 {
                    x: left + corner,
                    y: bottom,
                },
            ),
            ResizeDirection::SouthWest,
            CursorIcon::ResizeNeSw,
        ),
        (
            strip(
                Pos2 {
                    x: right - corner,
                    y: bottom - corner,
                },
                Pos2 {
                    x: right,
                    y: bottom,
                },
            ),
            ResizeDirection::SouthEast,
            CursorIcon::ResizeNwSe,
        ),
    ];
    for (rect, direction, cursor) in strips {
        let response = ui.interact(
            rect,
            Id::unique(("vert:resize", direction as u8)),
            Sense::drag(),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(cursor);
        }
        if response.drag_started_by(PointerButton::Primary) {
            ui.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}
