//! Small controls painted by the application: icons, icon buttons, primary and
//! round buttons, the language picker, pills, chips and the small layout
//! helpers.
//!
//! Everything here draws with the painter instead of relying on a font, so the
//! icons stay crisp at any scale and look the same on every system. The colours
//! and radii come from [`crate::theme`], so the dark and the light variant
//! restyle them at once.

use std::time::Duration;

use egui::{
    Color32, CornerRadius, CursorIcon, FontId, Margin, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Widget, vec2,
};

use crate::theme::{self, Palette};
use crate::{mark, paint};

/// The icons the window uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// A speaker with sound waves: pronounce.
    Speaker,
    /// Two sheets: copy.
    Copy,
    /// A tick: copied, or chosen.
    Check,
    /// Two arrows in opposite directions: swap.
    Swap,
    /// Three lines with knobs on them: settings.
    Sliders,
    /// A clock: history.
    Clock,
    /// A cross: clear or close.
    Close,
    /// An arrow pointing right: translate.
    Translate,
    /// A circular arrow: reload.
    Refresh,
    /// A bin: clear history.
    Trash,
    /// A small downward chevron: opens a list of choices.
    Chevron,
    /// An arrow leaving a box: open elsewhere.
    Open,
    /// An arrow pointing left: back to the page before.
    Back,
    /// A ring with an exclamation mark: something went wrong.
    Alert,
}

/// What the speaker button shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Voice {
    /// Nothing is being said; the icon is plain.
    Idle,
    /// The voice is being loaded or the sound is being made.
    Preparing,
    /// The sound is playing; the bars dance and a click stops it.
    Speaking,
    /// No voice is installed for this language.
    Muted,
}

/// A borderless square button with a painted icon.
///
/// At rest it is invisible, on hover it gets a soft accent tint; a checked
/// button keeps the tint and an accent icon, which is how the copy button
/// confirms that it has copied. A speaker button follows the voice: a spinner
/// while the sound is made, dancing bars while it plays.
pub struct IconButton {
    icon: Icon,
    size: f32,
    checked: bool,
    voice: Voice,
    /// A quiet ring around the button, so that it can be seen at rest: for a
    /// button that is the only one of its kind on a row.
    outlined: bool,
    angle: f32,
}

impl IconButton {
    /// An icon button of the default size.
    pub fn new(icon: Icon) -> Self {
        Self {
            icon,
            size: 30.0,
            checked: false,
            voice: Voice::Idle,
            outlined: false,
            angle: 0.0,
        }
    }

    /// Draws the quiet ring around the button.
    pub fn outlined(mut self) -> Self {
        self.outlined = true;
        self
    }

    /// A button of `size` points; the default is 30.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// Turns the icon by `angle` radians.
    pub fn angle(mut self, angle: f32) -> Self {
        self.angle = angle;
        self
    }

    /// The speaker button in the state of the voice.
    pub fn speaker(voice: Voice) -> Self {
        Self {
            voice,
            ..Self::new(Icon::Speaker)
        }
    }

    /// Draws the button as active: accent icon on a soft accent tint.
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
}

impl Widget for IconButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, response) = ui.allocate_exact_size(vec2(self.size, self.size), Sense::click());
        let palette = theme::palette(ui.visuals());
        let muted = self.voice == Voice::Muted;
        let hover = if muted {
            0.0
        } else {
            ui.ctx()
                .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12)
        };
        let pressed = response.is_pointer_button_down_on() && !muted;
        if response.hovered() && !muted {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let painter = ui.painter();
        match self.voice {
            Voice::Preparing => {
                painter.rect_filled(rect, 9, theme::tint(palette.accent, 34));
                let inner = rect.shrink(self.size * 0.22);
                egui::Spinner::new()
                    .size(inner.width())
                    .color(palette.accent)
                    .paint_at(ui, inner);
            }
            Voice::Speaking => {
                painter.rect_filled(
                    rect,
                    9,
                    theme::mix(
                        palette.accent,
                        palette.accent_strong,
                        hover.max(if pressed { 0.6 } else { 0.0 }),
                    ),
                );
                paint::equalizer(
                    painter,
                    rect.shrink(self.size * 0.24),
                    ui.input(|input| input.time) as f32,
                    palette.on_accent,
                );
                ui.ctx().request_repaint_after(Duration::from_millis(40));
            }
            Voice::Muted | Voice::Idle => {
                if self.outlined && !muted {
                    // A round well with a hairline around it, seen at rest.
                    let fill = if self.checked {
                        theme::tint(palette.accent, 60)
                    } else {
                        palette.surface_alt
                    };
                    painter.circle_filled(rect.center(), self.size * 0.5, fill);
                    painter.circle_stroke(
                        rect.center(),
                        self.size * 0.5 - 0.5,
                        Stroke::new(1.0, palette.border),
                    );
                }
                let tint = if self.checked {
                    42.0
                } else if pressed {
                    52.0
                } else {
                    26.0 * hover
                };
                if tint > 0.5 {
                    painter.circle_filled(
                        rect.center(),
                        self.size * 0.5,
                        theme::tint(palette.accent, tint as u8),
                    );
                }
                let color = if muted {
                    palette.text_faint.gamma_multiply(0.55)
                } else if self.checked {
                    palette.accent
                } else {
                    theme::mix(
                        palette.text_dim,
                        palette.text,
                        hover.max(if pressed { 0.5 } else { 0.0 }),
                    )
                };
                paint(
                    painter,
                    rect.shrink(self.size * 0.20),
                    self.icon,
                    color,
                    self.angle,
                );
            }
        }
        if muted {
            response
        } else {
            response.on_hover_cursor(CursorIcon::PointingHand)
        }
    }
}

/// Paints `icon` inside `rect` with `color`.
///
/// Every line has round ends and round corners. A stroke of egui ends flat,
/// and at the size of an icon that reads as a jagged edge.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32, angle: f32) {
    let scale = rect.width().min(rect.height()) * 0.5;
    let center = rect.center();
    let point = |x: f32, y: f32| {
        let (sin, cos) = angle.sin_cos();
        Pos2::new(
            center.x + (x * cos - y * sin) * scale,
            center.y + (x * sin + y * cos) * scale,
        )
    };
    let width = (scale * 0.13).clamp(1.6, 2.0);
    let stroke = Stroke::new(width, color);
    let line = |points: Vec<Pos2>, stroke: Stroke| {
        painter.add(egui::Shape::line(points.clone(), stroke));
        for at in points {
            painter.circle_filled(at, stroke.width * 0.5, stroke.color);
        }
    };
    let segment = |from: Pos2, to: Pos2| line(vec![from, to], stroke);
    // The two short lines at the tip of an arrow that points along `direction`.
    let head = |tip: Pos2, direction: egui::Vec2, reach: f32, spread: f32| {
        let across = egui::vec2(-direction.y, direction.x);
        let back = tip - direction * (reach * scale);
        line(
            vec![
                back + across * (spread * scale),
                tip,
                back - across * (spread * scale),
            ],
            stroke,
        )
    };
    let right = egui::vec2(1.0, 0.0);
    match icon {
        Icon::Speaker => {
            let body = vec![
                point(-0.62, -0.24),
                point(-0.30, -0.24),
                point(0.0, -0.56),
                point(0.0, 0.56),
                point(-0.30, 0.24),
                point(-0.62, 0.24),
            ];
            painter.add(egui::Shape::convex_polygon(body, color, Stroke::NONE));
            for radius in [0.34, 0.62] {
                let arc = (0..=14)
                    .map(|step| {
                        let t = step as f32 / 14.0;
                        let a = -0.85 + 1.7 * t;
                        point(0.04 + radius * a.cos(), radius * a.sin())
                    })
                    .collect::<Vec<_>>();
                line(arc, stroke);
            }
        }
        Icon::Copy => {
            let back = Rect::from_min_max(point(-0.25, -0.58), point(0.58, 0.25));
            let front = Rect::from_min_max(point(-0.58, -0.25), point(0.25, 0.58));
            let radius = (scale * 0.16).max(1.0) as u8;
            painter.rect_stroke(back, radius, stroke, StrokeKind::Inside);
            painter.rect_stroke(front, radius, stroke, StrokeKind::Inside);
        }
        Icon::Check => {
            line(
                vec![point(-0.58, 0.02), point(-0.16, 0.44), point(0.60, -0.44)],
                Stroke::new(width * 1.15, color),
            );
        }
        Icon::Swap => {
            segment(point(-0.58, -0.28), point(0.52, -0.28));
            head(point(0.60, -0.28), right, 0.34, 0.24);
            segment(point(0.58, 0.28), point(-0.52, 0.28));
            head(point(-0.60, 0.28), -right, 0.34, 0.24);
        }
        Icon::Sliders => {
            // Three lines, each with a knob somewhere along it.
            for (y, knob) in [(-0.38, -0.14), (0.0, 0.30), (0.38, -0.24)] {
                segment(point(-0.62, y), point(knob - 0.34, y));
                segment(point(knob + 0.34, y), point(0.62, y));
                painter.circle_filled(point(knob, y), 0.19 * scale, color);
            }
        }
        Icon::Clock => {
            painter.circle_stroke(center, 0.56 * scale, stroke);
            segment(center, point(0.0, -0.30));
            segment(center, point(0.24, 0.10));
        }
        Icon::Close => {
            segment(point(-0.46, -0.46), point(0.46, 0.46));
            segment(point(0.46, -0.46), point(-0.46, 0.46));
        }
        Icon::Translate => {
            segment(point(-0.60, 0.0), point(0.56, 0.0));
            head(point(0.62, 0.0), right, 0.38, 0.34);
        }
        Icon::Refresh => {
            const RADIUS: f32 = 0.42;
            let start = 0.30 * std::f32::consts::PI;
            let end = 1.80 * std::f32::consts::PI;
            let arc = (0..=30)
                .map(|step| {
                    let angle = start + (end - start) * step as f32 / 30.0;
                    point(RADIUS * angle.cos(), RADIUS * angle.sin())
                })
                .collect::<Vec<_>>();
            // The head sits at the end of the arc and points along its tangent.
            let (sin, cos) = end.sin_cos();
            head(arc[30], egui::vec2(-sin, cos), 0.36, 0.26);
            line(arc, stroke);
        }
        Icon::Trash => {
            segment(point(-0.48, -0.44), point(0.48, -0.44));
            line(
                vec![
                    point(-0.18, -0.44),
                    point(-0.18, -0.62),
                    point(0.18, -0.62),
                    point(0.18, -0.44),
                ],
                stroke,
            );
            line(
                vec![
                    point(-0.36, -0.28),
                    point(-0.28, 0.58),
                    point(0.28, 0.58),
                    point(0.36, -0.28),
                ],
                stroke,
            );
            for x in [-0.13, 0.13] {
                segment(point(x, -0.10), point(x * 0.85, 0.40));
            }
        }
        Icon::Chevron => {
            line(
                vec![point(-0.52, -0.26), point(0.0, 0.26), point(0.52, -0.26)],
                Stroke::new(width * 1.1, color),
            );
        }
        Icon::Open => {
            segment(point(-0.30, -0.32), point(0.50, -0.32));
            segment(point(0.50, -0.32), point(0.50, 0.50));
            segment(point(-0.50, 0.50), point(0.26, -0.26));
            head(
                point(0.32, -0.32),
                egui::vec2(1.0, -1.0).normalized(),
                0.38,
                0.28,
            );
        }
        Icon::Back => {
            segment(point(0.58, 0.0), point(-0.54, 0.0));
            line(
                vec![point(-0.16, -0.42), point(-0.60, 0.0), point(-0.16, 0.42)],
                stroke,
            );
        }
        Icon::Alert => {
            painter.circle_stroke(center, 0.58 * scale, stroke);
            segment(point(0.0, -0.30), point(0.0, 0.10));
            painter.circle_filled(point(0.0, 0.36), width * 0.62, color);
        }
    }
}

/// The soft glow that makes an accent-filled control float above its card.
fn accent_glow(palette: &Palette, rect: Rect, corner: impl Into<CornerRadius>) -> egui::Shape {
    paint::shadow_shape(
        rect,
        corner,
        theme::tint(palette.accent, 96),
        13.0,
        vec2(0.0, 5.0),
    )
}

/// A round accent-filled button: the primary action of the window, the button
/// on the line between the text and its translation. While `busy` it shows a
/// spinner in place of the icon.
pub struct RoundButton {
    icon: Icon,
    busy: bool,
    enabled: bool,
}

impl RoundButton {
    /// A round button with `icon`.
    pub fn new(icon: Icon) -> Self {
        Self {
            icon,
            busy: false,
            enabled: true,
        }
    }

    /// Draws a spinner instead of the icon while the action runs.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Draws the button muted and ignores clicks when `false`.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl Widget for RoundButton {
    fn ui(self, ui: &mut Ui) -> Response {
        const SIZE: f32 = 44.0;
        let (rect, response) = ui.allocate_exact_size(vec2(SIZE, SIZE), Sense::click());
        let palette = theme::palette(ui.visuals());
        let live = self.enabled || self.busy;
        let hover = if live {
            ui.ctx()
                .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12)
        } else {
            0.0
        };
        let pressed = response.is_pointer_button_down_on() && live;
        if response.hovered() && live {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let scale = if pressed { 0.94 } else { 1.0 };
        let circle = Rect::from_center_size(rect.center(), vec2(SIZE, SIZE) * scale);
        let painter = ui.painter();
        if live {
            painter.add(accent_glow(palette, circle, theme::PILL));
            paint::circle_gradient(
                painter,
                circle.center(),
                circle.width() * 0.5,
                theme::mix(palette.accent, palette.accent_strong, hover),
                theme::mix(palette.accent_end, palette.accent_strong, hover * 0.5),
            );
            painter.circle_stroke(
                circle.center(),
                circle.width() * 0.5,
                Stroke::new(1.0, theme::tint(Color32::WHITE, 40)),
            );
        } else {
            let fill = theme::mix(palette.surface_alt, palette.border, 0.35);
            painter.circle_filled(circle.center(), circle.width() * 0.5, fill);
        }
        let inner = circle.shrink(SIZE * 0.24);
        let ink = if live {
            palette.on_accent
        } else {
            palette.text_faint
        };
        if self.busy {
            egui::Spinner::new()
                .size(inner.width() * 0.9)
                .color(ink)
                .paint_at(ui, inner);
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        } else {
            paint(painter, inner, self.icon, ink, 0.0);
        }
        if live {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        }
    }
}

/// A filled accent button, the one primary action of a screen.
///
/// It carries a label and, when an [`Icon`] is set, that icon before the label:
/// the icon alone would be ambiguous for the most important action.
pub struct PrimaryButton {
    text: String,
    icon: Option<Icon>,
    busy: bool,
    enabled: bool,
}

impl PrimaryButton {
    /// A primary button with this label.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            icon: None,
            busy: false,
            enabled: true,
        }
    }

    /// Draws `icon` before the label.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Replaces the icon with a spinner while the action runs.
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }

    /// Draws the button muted and ignores clicks when `false`.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl Widget for PrimaryButton {
    fn ui(self, ui: &mut Ui) -> Response {
        const HEIGHT: f32 = 38.0;
        const ICON: f32 = 18.0;
        const GAP: f32 = 9.0;

        let palette = theme::palette(ui.visuals());
        let font = FontId::proportional(14.5);
        let galley = ui
            .painter()
            .layout_no_wrap(self.text, font, palette.on_accent);
        let leading = if self.busy || self.icon.is_some() {
            ICON + GAP
        } else {
            0.0
        };
        let size = vec2(galley.size().x + leading + 44.0, HEIGHT);
        let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
        if !self.enabled && !self.busy {
            response = response.on_disabled_hover_text("");
        }
        let hover = if self.enabled {
            ui.ctx()
                .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12)
        } else {
            0.0
        };
        let pressed = response.is_pointer_button_down_on() && self.enabled;
        if response.hovered() && self.enabled {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let rect = if pressed {
            Rect::from_center_size(rect.center(), size * 0.97)
        } else {
            rect
        };
        let painter = ui.painter().clone();
        let ink = if self.enabled || self.busy {
            palette.on_accent
        } else {
            palette.text_faint
        };
        if self.enabled || self.busy {
            painter.add(accent_glow(palette, rect, palette.radius_small));
            paint::rect_gradient(
                &painter,
                rect,
                palette.radius_small,
                theme::mix(palette.accent, palette.accent_strong, hover),
                theme::mix(palette.accent_end, palette.accent_strong, hover * 0.5),
            );
        } else {
            let fill = theme::mix(palette.surface_alt, palette.border, 0.35);
            painter.rect_filled(rect, palette.radius_small, fill);
        }
        // The label and the icon are laid out as one group, centred together.
        let group = galley.size().x + leading;
        let left = rect.center().x - group * 0.5;
        let marker = Rect::from_center_size(
            Pos2::new(left + ICON * 0.5, rect.center().y),
            vec2(ICON, ICON),
        );
        if self.busy {
            egui::Spinner::new()
                .size(ICON - 3.0)
                .color(ink)
                .paint_at(ui, marker);
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        } else if let Some(icon) = self.icon {
            paint(&painter, marker, icon, ink, 0.0);
        }
        painter.galley(
            Pos2::new(left + leading, rect.center().y - galley.size().y * 0.5),
            galley,
            ink,
        );
        if self.enabled {
            response.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            response
        }
    }
}

/// A dropdown that shows the chosen value as plain text with a chevron.
///
/// It is the language picker: quiet at rest, so that the names of the
/// languages read as a caption rather than as a form control.
pub struct Picker {
    text: String,
    width: Option<f32>,
    held_open: bool,
}

impl Picker {
    /// A picker that shows `text`.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            width: None,
            held_open: false,
        }
    }

    /// Holds the list open, whatever is clicked: for the development scripts.
    pub fn open(mut self, open: bool) -> Self {
        self.held_open = open;
        self
    }

    /// A fixed width, so that the picker does not jump when the value changes.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Shows the picker and, while it is open, `list` below it, and returns
    /// `true` on the frame the list closes.
    ///
    /// The list appears the way menus do on a desktop: it fades in while
    /// growing out of the corner it opens from, over a soft shadow.
    pub fn show(self, ui: &mut Ui, id: impl egui::AsIdSalt, list: impl FnOnce(&mut Ui)) -> bool {
        let ctx = ui.ctx().clone();
        let palette = theme::palette(ui.visuals());
        let galley = ui
            .painter()
            .layout_no_wrap(self.text, theme::semibold(13.5), palette.text);
        let height = 30.0;
        let size = vec2(
            self.width
                .unwrap_or_else(|| galley.size().x + 36.0)
                .max(galley.size().x + 36.0),
            height,
        );
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let popup_id = ui.make_persistent_id(id).with("picker");
        if self.held_open {
            egui::Popup::open_id(&ctx, popup_id);
        }
        let open = egui::Popup::is_id_open(&ctx, popup_id);
        // When the list opens is when its animation starts.
        let was_open: bool = ctx
            .data(|data| data.get_temp(popup_id.with("was-open")))
            .unwrap_or(false);
        ctx.data_mut(|data| data.insert_temp(popup_id.with("was-open"), open));
        if open && !was_open {
            // The clock is read before the lock is taken: the two share one.
            let now = ctx.input(|input| input.time);
            ctx.data_mut(|data| data.insert_temp(popup_id.with("opened-at"), now));
        }
        let hover = ctx.animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.12);
        if response.hovered() {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        let painter = ui.painter();
        let tint = if open { 44.0 } else { 30.0 * hover };
        if tint > 0.5 {
            painter.rect_filled(
                rect,
                palette.radius_small,
                theme::tint(palette.accent, tint as u8),
            );
        }
        painter.galley(
            Pos2::new(rect.left() + 12.0, rect.center().y - galley.size().y * 0.5),
            galley,
            palette.text,
        );
        let chevron = Rect::from_center_size(
            Pos2::new(rect.right() - 13.0, rect.center().y),
            vec2(16.0, 16.0),
        );
        paint(
            painter,
            chevron,
            Icon::Chevron,
            theme::mix(
                palette.text_faint,
                palette.text,
                hover.max(if open { 1.0 } else { 0.0 }),
            ),
            if open { std::f32::consts::PI } else { 0.0 },
        );
        let width = size.x.max(184.0);
        let shown = egui::Popup::menu(&response)
            .id(popup_id)
            .gap(6.0)
            .width(width)
            .frame(menu_frame())
            .show(|ui| {
                // The shadow and the surface of the list go under its rows,
                // so their place is taken before anything is drawn and filled
                // in once the size of the list is known.
                let under = ui.painter().add(egui::Shape::Noop);
                ui.set_min_width(width - 2.0 * MENU_MARGIN);
                list(ui);
                let around = ui.min_rect().expand2(vec2(MENU_MARGIN, MENU_MARGIN));
                ui.painter().set(
                    under,
                    egui::Shape::Vec(vec![
                        paint::shadow_shape(
                            around,
                            MENU_RADIUS,
                            palette.shadow_raised,
                            20.0,
                            vec2(0.0, 8.0),
                        ),
                        egui::Shape::rect_filled(around, MENU_RADIUS, palette.menu),
                    ]),
                );
                ui.painter().rect_stroke(
                    around,
                    MENU_RADIUS,
                    Stroke::new(1.0, palette.border),
                    StrokeKind::Inside,
                );
            });
        let Some(shown) = shown else {
            return was_open && !open;
        };
        let opened_at: Option<f64> = ctx.data(|data| data.get_temp(popup_id.with("opened-at")));
        let age = ctx.input(|input| input.time) - opened_at.unwrap_or(0.0);
        let grown = (age / 0.18).clamp(0.0, 1.0) as f32;
        if grown < 1.0 {
            let grown = 1.0 - (1.0 - grown).powi(3);
            let list = shown.response.rect;
            let below = list.top() >= response.rect.bottom();
            let scale = 0.94 + 0.06 * grown;
            let pivot = if below {
                list.left_top()
            } else {
                list.left_bottom()
            };
            let slide = (1.0 - grown) * 6.0 * if below { 1.0 } else { -1.0 };
            ctx.transform_layer_shapes(
                egui::LayerId::new(egui::Order::Foreground, popup_id),
                egui::emath::TSTransform::new(
                    pivot.to_vec2() * (1.0 - scale) + vec2(0.0, slide),
                    scale,
                ),
            );
            ctx.request_repaint();
        }
        was_open && !open
    }
}

/// The corner radius of a menu and the space between its edge and its rows.
const MENU_RADIUS: u8 = 12;
const MENU_MARGIN: f32 = 6.0;

/// The frame of a menu. Its surface and its shadow are painted by the code
/// that shows the menu, under its rows.
pub fn menu_frame() -> egui::Frame {
    egui::Frame::new()
        .corner_radius(MENU_RADIUS)
        .inner_margin(Margin::same(MENU_MARGIN as i8))
}

/// One row of a list of choices, with a tick on the chosen one. A click
/// closes the list the row is in.
pub fn menu_row(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let palette = theme::palette(ui.visuals());
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.1);
    let tint = if selected { 34.0 } else { 30.0 * hover };
    if tint > 0.5 {
        ui.painter().rect_filled(
            rect,
            palette.radius_small,
            theme::tint(palette.accent, tint as u8),
        );
    }
    if selected {
        paint(
            ui.painter(),
            Rect::from_center_size(
                Pos2::new(rect.left() + 17.0, rect.center().y),
                vec2(16.0, 16.0),
            ),
            Icon::Check,
            palette.accent,
            0.0,
        );
    }
    let font = if selected {
        theme::semibold(13.5)
    } else {
        FontId::proportional(13.5)
    };
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        font,
        if selected {
            palette.text
        } else {
            palette.text_dim
        },
    );
    ui.painter().galley(
        Pos2::new(rect.left() + 34.0, rect.center().y - galley.size().y * 0.5),
        galley,
        if selected {
            palette.text
        } else {
            palette.text_dim
        },
    );
    if response.clicked() {
        ui.close();
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A quiet note on the left of a footer row, such as the count of characters:
/// left-aligned in the `width` it may have, cut with an ellipsis when the
/// text is longer, so that the buttons on the right always stay free.
pub fn note(ui: &mut Ui, text: String, width: f32) {
    let palette = theme::palette(ui.visuals());
    ui.allocate_ui_with_layout(
        vec2(width.max(0.0), 30.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(text)
                        .size(12.0)
                        .color(palette.text_faint),
                )
                .truncate(),
            );
        },
    );
}

/// A small rounded label: part of speech, gender, a detected language.
pub fn chip(ui: &mut Ui, text: impl Into<String>, accent: bool) -> Response {
    let palette = theme::palette(ui.visuals());
    let (fill, color) = if accent {
        (theme::tint(palette.accent, 34), palette.accent)
    } else {
        (palette.surface_alt, palette.text_dim)
    };
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::from(theme::PILL))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text.into()).size(11.5).color(color));
        })
        .response
}

/// A small round badge with a number or a short word, for the senses of a
/// dictionary entry.
pub fn badge(ui: &mut Ui, text: &str, size: f32) -> Response {
    let palette = theme::palette(ui.visuals());
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    ui.painter()
        .circle_filled(rect.center(), size * 0.5, theme::tint(palette.accent, 38));
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        theme::semibold(size * 0.62),
        palette.accent,
    );
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, palette.accent);
    response
}

/// The space between the edge of a card and its content.
pub const CARD_MARGIN: f32 = 16.0;

/// A card: a rounded surface with a hairline border and a soft shadow, filled
/// down to `min_height` even when its content is shorter.
pub fn card(ui: &mut Ui, min_height: f32, add: impl FnOnce(&mut Ui)) -> Response {
    let palette = theme::palette(ui.visuals());
    // The shadow goes under the card, so its place is taken before the card
    // is drawn and filled in once its extent is known.
    let under = ui.painter().add(egui::Shape::Noop);
    let response = egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border_soft))
        .corner_radius(palette.radius)
        .inner_margin(Margin::same(CARD_MARGIN as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(min_height.max(0.0));
            add(ui);
        })
        .response;
    ui.painter().set(
        under,
        paint::shadow_shape(
            response.rect,
            palette.radius,
            palette.shadow,
            12.0,
            vec2(0.0, 4.0),
        ),
    );
    response
}

/// The least space between a column and the edge of the window.
const COLUMN_SIDE: f32 = 8.0;

/// Lays `add` out in a column at most `width` points wide, centred in the
/// space the ui has: a page of settings or a list reads best in a column that
/// does not stretch with the window.
pub fn centered_column(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    let height = ui.available_height();
    // Inside a scroll area there is no end to the height, and the column is
    // as tall as what is put in it.
    let height = if height.is_finite() { height } else { 0.0 };
    let width = width.min(ui.available_width() - 2.0 * COLUMN_SIDE);
    let side = (ui.available_width() - width) * 0.5;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        ui.add_space(side);
        ui.allocate_ui_with_layout(
            vec2(width, height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing = ui.style().spacing.item_spacing;
                add(ui);
            },
        );
    });
}

/// A quiet button with a label and, perhaps, an icon, for the actions that
/// should not compete with the primary one. On hover it takes a soft tint; a
/// `danger` button is red, for an action that throws something away.
pub struct TextButton {
    text: String,
    icon: Option<Icon>,
    danger: bool,
    /// Draws the button as held down: the state it switches is on.
    active: bool,
    angle: f32,
}

impl TextButton {
    /// A button with this label.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            icon: None,
            danger: false,
            active: false,
            angle: 0.0,
        }
    }

    /// Draws `icon` before the label.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Turns the icon by `angle` radians.
    pub fn angle(mut self, angle: f32) -> Self {
        self.angle = angle;
        self
    }

    /// Paints the label red: the action throws something away.
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    /// Draws the button as held down.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
}

impl Widget for TextButton {
    fn ui(self, ui: &mut Ui) -> Response {
        const HEIGHT: f32 = 30.0;
        const ICON: f32 = 15.0;
        let palette = theme::palette(ui.visuals());
        let ink = if self.danger {
            palette.danger
        } else {
            palette.text_dim
        };
        let galley = ui
            .painter()
            .layout_no_wrap(self.text, FontId::proportional(13.0), ink);
        let leading = if self.icon.is_some() { ICON + 6.0 } else { 0.0 };
        let size = vec2(galley.size().x + leading + 22.0, HEIGHT);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let hover =
            ui.ctx()
                .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.1);
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let pressed = response.is_pointer_button_down_on();
        let tint = if self.active {
            46.0
        } else {
            30.0 * hover + 16.0 * f32::from(pressed) * hover
        };
        if tint > 0.5 {
            let tone = if self.danger {
                palette.danger
            } else {
                palette.accent
            };
            ui.painter()
                .rect_filled(rect, palette.radius_small, theme::tint(tone, tint as u8));
        }
        let color = if self.danger {
            ink
        } else {
            theme::mix(
                palette.text_dim,
                palette.text,
                hover.max(f32::from(self.active)),
            )
        };
        let group = galley.size().x + leading;
        let left = rect.center().x - group * 0.5;
        if let Some(icon) = self.icon {
            paint(
                ui.painter(),
                Rect::from_center_size(
                    Pos2::new(left + ICON * 0.5, rect.center().y),
                    vec2(ICON, ICON),
                ),
                icon,
                color,
                self.angle,
            );
        }
        ui.painter().galley(
            Pos2::new(left + leading, rect.center().y - galley.size().y * 0.5),
            galley,
            color,
        );
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

/// A key combination shown as a keycap, such as `Ctrl+Enter`: a quiet hint
/// at a shortcut, with `tip` on hover.
pub fn keycap(ui: &mut Ui, keys: &str, tip: &str) -> Response {
    let palette = theme::palette(ui.visuals());
    let galley =
        ui.painter()
            .layout_no_wrap(keys.to_owned(), FontId::monospace(11.5), palette.text_dim);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(14.0, 10.0), Sense::hover());
    ui.painter().rect_filled(rect, 7, palette.surface_alt);
    ui.painter().rect_stroke(
        rect,
        7,
        Stroke::new(1.0, palette.border_soft),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        rect.center() - galley.size() * 0.5,
        galley,
        palette.text_dim,
    );
    response.on_hover_text(tip)
}

/// A monospace command in a rounded well, as wide as the text itself.
///
/// Used by the empty state, where it sits centred and must not stretch to the
/// width of the window.
pub fn command_pill(ui: &mut Ui, text: &str) {
    let palette = theme::palette(ui.visuals());
    let font = FontId::monospace(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, palette.text_dim);
    let size = galley.size() + vec2(26.0, 14.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, palette.radius_small, palette.well);
    painter.rect_stroke(
        rect,
        palette.radius_small,
        Stroke::new(1.0, palette.border_soft),
        StrokeKind::Inside,
    );
    painter.galley(
        rect.center() - galley.size() * 0.5,
        galley,
        palette.text_dim,
    );
}

/// A one-pixel separator in `color`, spanning the available width.
pub fn hairline(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .hline(rect.x_range(), rect.center().y, Stroke::new(1.0, color));
}

/// A quiet status pill with a coloured dot, used in the title bar.
pub fn status_pill(ui: &mut Ui, text: &str, dot: Color32) -> Response {
    let palette = theme::palette(ui.visuals());
    egui::Frame::new()
        .fill(theme::tint(dot, 26))
        .corner_radius(CornerRadius::from(theme::PILL))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.0, dot);
                ui.label(egui::RichText::new(text).size(11.5).color(theme::mix(
                    palette.text_dim,
                    palette.text,
                    0.3,
                )));
            });
        })
        .response
}

/// The application mark, as [`crate::mark`] draws it. A large one floats over
/// the backdrop on a soft glow.
pub struct AppMark {
    size: f32,
}

impl AppMark {
    /// A mark of the default size.
    pub fn new() -> Self {
        Self { size: 20.0 }
    }

    /// A mark of `size` points.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
}

impl Default for AppMark {
    fn default() -> Self {
        Self::new()
    }
}

impl Widget for AppMark {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, response) = ui.allocate_exact_size(vec2(self.size, self.size), Sense::hover());
        let palette = theme::palette(ui.visuals());
        let painter = ui.painter();
        if self.size >= 44.0 {
            // The glow goes under the mark, so its place is taken first.
            let under = painter.add(egui::Shape::Noop);
            mark::paint(painter, rect, palette);
            painter.set(
                under,
                paint::shadow_shape(
                    rect,
                    rect.width() * 0.28,
                    theme::tint(palette.accent, 96),
                    rect.width() * 0.22,
                    vec2(0.0, rect.width() * 0.1),
                ),
            );
        } else {
            mark::paint(painter, rect, palette);
        }
        response
    }
}
