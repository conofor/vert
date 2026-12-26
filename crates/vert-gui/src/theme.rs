//! Colours and typography of the application.
//!
//! The interface uses its own palettes instead of the egui defaults: a dark
//! one and a light one, with the same layers. The backdrop of the window, the
//! cards that sit on the backdrop, and the wells inside the cards. Borders come
//! in a strong and a hairline variety, and the accent has a second colour for
//! gradients. Text has three weights of contrast, which keeps the hierarchy of
//! a translation readable without boxes around every element.

use egui::epaint::Shadow;
use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals};

/// Which variant of the palette to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    /// Follow the setting of the desktop where possible.
    #[default]
    System,
    /// The dark variant.
    Dark,
    /// The light variant.
    Light,
}

impl Theme {
    /// Parses a theme name; `None` when the name is not recognised.
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "system" | "auto" | "" => Some(Theme::System),
            "dark" => Some(Theme::Dark),
            "light" => Some(Theme::Light),
            _ => None,
        }
    }
}

/// A soft spot of light on the backdrop of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glow {
    /// Where the light is brightest, as a fraction of the window's size from
    /// its top-left corner; values outside 0..1 put it beyond an edge.
    pub at: [f32; 2],
    /// Where it has faded out, as a fraction of the window's width.
    pub radius: f32,
    /// Its colour.
    pub color: Color32,
    /// Its brightness at the centre, as an alpha: 255 paints the colour pure.
    pub brightness: u8,
}

/// The palette of one variant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// The top and the bottom of the backdrop of the window.
    pub backdrop: [Color32; 2],
    /// Soft lights on the backdrop.
    pub glows: &'static [Glow],
    /// The title bar; a touch above the backdrop.
    pub chrome: Color32,
    /// Cards: the translation panel.
    pub surface: Color32,
    /// The opaque surface of menus and dialog windows, which must stay
    /// readable over anything.
    pub menu: Color32,
    /// Wells and secondary buttons inside a card.
    pub surface_alt: Color32,
    /// The deepest recess: input fields and code boxes.
    pub well: Color32,
    /// Borders of cards and controls.
    pub border: Color32,
    /// Separators and other hairlines.
    pub border_soft: Color32,
    /// Primary text.
    pub text: Color32,
    /// Secondary text: labels, translations in the dictionary.
    pub text_dim: Color32,
    /// Tertiary text: hints and placeholders.
    pub text_faint: Color32,
    /// Accent colour for the primary action, focus and selection.
    pub accent: Color32,
    /// The far end of the accent gradient; the accent itself when flat.
    pub accent_end: Color32,
    /// A lighter accent for the hover state of accent-filled controls.
    pub accent_strong: Color32,
    /// Text and icons on the accent colour.
    pub on_accent: Color32,
    /// A calm green for the "offline, ready" indicator.
    pub positive: Color32,
    /// Errors and destructive actions.
    pub danger: Color32,
    /// The colour of the soft shadows under cards and accent controls.
    pub shadow: Color32,
    /// The colour of the shadows under menus and notices, which float above
    /// everything and need to stand out from it.
    pub shadow_raised: Color32,
    /// Corner radius of cards and the window.
    pub radius: u8,
    /// Corner radius of buttons, fields and small panels.
    pub radius_small: u8,
    /// The size of the text being translated.
    pub size_source: f32,
    /// The size of the translation.
    pub size_target: f32,
}

/// A colour from `0xrrggbb`, fully opaque.
pub const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// A colour from `0xrrggbb` with an alpha channel.
pub const fn rgba(hex: u32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied_const((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, alpha)
}

impl Palette {
    /// Dark: deep water with a sky-blue accent.
    pub const DARK: Palette = Palette {
        backdrop: [rgb(0x0b1526), rgb(0x0a1a2e)],
        glows: &[
            Glow {
                at: [0.92, -0.1],
                radius: 0.7,
                color: rgb(0x22d3ee),
                brightness: 80,
            },
            Glow {
                at: [0.0, 1.05],
                radius: 0.65,
                color: rgb(0x3b82f6),
                brightness: 90,
            },
        ],
        chrome: rgb(0x0b1526),
        surface: rgb(0x101f36),
        menu: rgb(0x121f34),
        surface_alt: rgb(0x172a47),
        well: rgb(0x08111f),
        border: rgb(0x24395a),
        border_soft: rgb(0x1b2d48),
        text: rgb(0xf1f6fc),
        text_dim: rgb(0x9fb3cc),
        text_faint: rgb(0x6b81a0),
        accent: rgb(0x4cc3ff),
        accent_end: rgb(0x3b82f6),
        accent_strong: rgb(0x8ad8ff),
        on_accent: rgb(0x051426),
        positive: rgb(0x34d399),
        danger: rgb(0xfb7185),
        shadow: rgba(0x000000, 150),
        shadow_raised: rgba(0x000000, 200),
        radius: 14,
        radius_small: 10,
        size_source: 16.0,
        size_target: 26.0,
    };

    /// Light: pale water with a sea-blue accent.
    pub const LIGHT: Palette = Palette {
        backdrop: [rgb(0xeef5fc), rgb(0xe2edf9)],
        glows: &[
            Glow {
                at: [0.1, -0.05],
                radius: 0.7,
                color: rgb(0x7dd3fc),
                brightness: 140,
            },
            Glow {
                at: [1.0, 1.05],
                radius: 0.7,
                color: rgb(0xa5b4fc),
                brightness: 120,
            },
        ],
        chrome: rgb(0xf1f7fd),
        surface: rgb(0xffffff),
        menu: rgb(0xffffff),
        surface_alt: rgb(0xeaf2fb),
        well: rgb(0xf4f8fc),
        border: rgb(0xcfdcea),
        border_soft: rgb(0xe3ecf5),
        text: rgb(0x0e1b2c),
        text_dim: rgb(0x51647c),
        text_faint: rgb(0x8093a9),
        accent: rgb(0x0a74c9),
        accent_end: rgb(0x2563eb),
        accent_strong: rgb(0x0a66b3),
        on_accent: rgb(0xffffff),
        positive: rgb(0x15803d),
        danger: rgb(0xdc2626),
        shadow: rgba(0x0a2a4a, 34),
        shadow_raised: rgba(0x0a2a4a, 60),
        radius: 14,
        radius_small: 10,
        size_source: 16.0,
        size_target: 26.0,
    };

    /// The palette of a variant.
    pub const fn for_theme(theme: egui::Theme) -> &'static Palette {
        match theme {
            egui::Theme::Dark => &Palette::DARK,
            egui::Theme::Light => &Palette::LIGHT,
        }
    }
}

/// The palette for the variant that `visuals` belongs to.
pub fn palette(visuals: &Visuals) -> &'static Palette {
    Palette::for_theme(if visuals.dark_mode {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    })
}

/// The accent colour for the variant that `visuals` belongs to.
pub fn accent(visuals: &Visuals) -> Color32 {
    palette(visuals).accent
}

/// The accent at `alpha` opacity, for hover fills and small badges.
pub fn tint(accent: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha)
}

/// A blend between two colours, `t` from 0 to 1.
///
/// The channels of a [`Color32`] are stored multiplied by its alpha, and
/// blending them as they are keeps a translucent colour translucent.
pub fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(
        channel(from.r(), to.r()),
        channel(from.g(), to.g()),
        channel(from.b(), to.b()),
        channel(from.a(), to.a()),
    )
}

/// The family of the semibold cut of the interface font.
pub const SEMIBOLD: &str = "semibold";

/// The semibold font of the interface, for headings and names.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// A fully rounded corner: pills and badges.
pub const PILL: u8 = u8::MAX;

/// Builds the egui visuals for a palette.
pub fn visuals(palette: &Palette) -> Visuals {
    let mut visuals = if is_dark(palette) {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.override_text_color = Some(palette.text);
    visuals.weak_text_color = Some(palette.text_dim);
    visuals.window_fill = palette.menu;
    visuals.panel_fill = palette.surface;
    visuals.extreme_bg_color = palette.well;
    visuals.faint_bg_color = palette.surface_alt;
    visuals.hyperlink_color = palette.accent;
    visuals.window_stroke = Stroke::new(1.0, palette.border);
    visuals.window_corner_radius = CornerRadius::from(palette.radius);
    // Only the tooltips of egui itself still take their shape from here.
    visuals.menu_corner_radius = CornerRadius::from(8);
    // Only the tooltips of egui itself still cast its own shadow; it is kept
    // light, because it falls off in one straight ramp.
    let tooltip_shadow = Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: palette.shadow_raised.gamma_multiply(0.5),
    };
    visuals.window_shadow = tooltip_shadow;
    visuals.popup_shadow = tooltip_shadow;
    visuals.selection.bg_fill = tint(palette.accent, 90);
    visuals.selection.stroke = Stroke::new(1.0, palette.accent);
    visuals.text_cursor.stroke = Stroke::new(1.5, palette.accent);
    visuals.grid.striped = false;
    visuals.table.striped = false;
    visuals.window_highlight_topmost = false;

    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.fg_stroke.color = palette.text;
        widget.corner_radius = CornerRadius::from(palette.radius_small);
    }
    visuals.widgets.noninteractive.bg_fill = palette.surface;
    visuals.widgets.noninteractive.weak_bg_fill = palette.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.border_soft);
    visuals.widgets.inactive.bg_fill = palette.surface_alt;
    visuals.widgets.inactive.weak_bg_fill = palette.surface_alt;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, palette.border);
    visuals.widgets.hovered.bg_fill = tint(palette.accent, 38);
    visuals.widgets.hovered.weak_bg_fill = tint(palette.accent, 38);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, tint(palette.accent, 150));
    visuals.widgets.active.bg_fill = tint(palette.accent, 60);
    visuals.widgets.active.weak_bg_fill = tint(palette.accent, 60);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, palette.accent);
    visuals.widgets.open.bg_fill = tint(palette.accent, 38);
    visuals.widgets.open.weak_bg_fill = tint(palette.accent, 38);
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, tint(palette.accent, 150));
    visuals
}

/// Whether the palette is the dark variant: its text is lighter than its
/// backdrop.
fn is_dark(palette: &Palette) -> bool {
    let lightness =
        |color: Color32| u32::from(color.r()) + u32::from(color.g()) + u32::from(color.b());
    lightness(palette.text) > lightness(palette.backdrop[0])
}

/// Applies the palettes and the application's spacing to the context.
///
/// Both variants are installed, so switching the theme later (or following the
/// desktop) needs no restyling.
pub fn apply(ctx: &egui::Context) {
    ctx.set_visuals_of(egui::Theme::Dark, visuals(&Palette::DARK));
    ctx.set_visuals_of(egui::Theme::Light, visuals(&Palette::LIGHT));
    ctx.all_styles_mut(|style| {
        style.animation_time = 0.15;
        style.spacing.item_spacing = egui::vec2(10.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 7.0);
        style.spacing.interact_size = egui::vec2(40.0, 32.0);
        style.spacing.menu_margin = egui::Margin::same(8);
        style.spacing.window_margin = egui::Margin::same(18);
        style.spacing.scroll.floating = true;
        style.spacing.scroll.bar_width = 9.0;
        style.spacing.scroll.floating_width = 6.0;
        style.spacing.scroll.bar_inner_margin = 4.0;
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(15.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(12.0));
        style.text_styles.insert(TextStyle::Heading, semibold(22.0));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(13.0));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palettes_have_contrasting_layers() {
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let palette = Palette::for_theme(theme);
            assert_ne!(palette.surface, palette.well, "{theme:?}");
            assert_ne!(palette.text, palette.text_dim, "{theme:?}");
            assert_ne!(palette.accent, palette.on_accent, "{theme:?}");
            assert_eq!(is_dark(palette), theme == egui::Theme::Dark);
            assert!(
                palette.size_target > palette.size_source,
                "the answer is set larger than the text"
            );
        }
    }

    #[test]
    fn a_theme_is_chosen_by_its_name() {
        assert_eq!(Theme::parse(" DARK "), Some(Theme::Dark));
        assert_eq!(Theme::parse(""), Some(Theme::System));
        assert_eq!(Theme::parse("baroque"), None);
    }

    #[test]
    fn mixing_hits_both_ends() {
        let dark = Palette::DARK;
        assert_eq!(mix(dark.text, dark.accent, 0.0), dark.text);
        assert_eq!(mix(dark.text, dark.accent, 1.0), dark.accent);
    }
}
