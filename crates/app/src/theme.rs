//! The look: colours, fonts and sizes. Every screen takes them from here.

use std::cell::Cell;
use std::sync::Arc;

use egui::epaint::text::VariationCoords;
use egui::text::{FontData, FontDefinitions};
use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Vec2};
use launcher_core::settings::Look;

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// The window's ground.
    pub ground: Color32,
    /// Cards, buttons, fields.
    pub raised: Color32,
    pub raised_hover: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    /// The one strong colour, for the button that matters most.
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub good: Color32,
    pub bad: Color32,
}

const DARK: Palette = Palette {
    dark: true,
    ground: Color32::from_rgb(15, 15, 17),
    raised: Color32::from_rgb(26, 26, 29),
    raised_hover: Color32::from_rgb(38, 38, 42),
    line: Color32::from_rgb(47, 47, 52),
    text: Color32::from_rgb(240, 240, 242),
    dim: Color32::from_rgb(162, 162, 168),
    accent: Color32::from_rgb(238, 238, 240),
    accent_hover: Color32::WHITE,
    on_accent: Color32::from_rgb(18, 18, 20),
    good: Color32::from_rgb(112, 207, 151),
    bad: Color32::from_rgb(242, 112, 100),
};

const LIGHT: Palette = Palette {
    dark: false,
    ground: Color32::from_rgb(245, 245, 246),
    raised: Color32::WHITE,
    raised_hover: Color32::from_rgb(233, 233, 235),
    line: Color32::from_rgb(220, 220, 224),
    text: Color32::from_rgb(24, 24, 27),
    dim: Color32::from_rgb(92, 92, 99),
    accent: Color32::from_rgb(28, 28, 32),
    accent_hover: Color32::from_rgb(60, 60, 66),
    on_accent: Color32::WHITE,
    good: Color32::from_rgb(24, 122, 72),
    bad: Color32::from_rgb(190, 47, 36),
};

/// The colours for what is on a picture, which is dark in both looks.
pub const ON_PICTURE: Palette = DARK;

thread_local! {
    static NOW: Cell<Palette> = const { Cell::new(DARK) };
}

/// The colours in use.
pub fn p() -> Palette {
    NOW.get()
}

pub const CARD_RADIUS: u8 = 14;
pub const BUTTON_RADIUS: u8 = 10;
/// The space between the window's edge and what is in it.
pub const EDGE: f32 = 36.0;

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

pub fn icon_full(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons-full".into()))
}

pub fn install_fonts(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
}

/// The launcher's own fonts, each weight of it by its name.
pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::empty();
    let inter: &'static [u8] = include_bytes!("../../../assets/fonts/InterVariable.ttf");
    let mut add = |family: FontFamily, name: &str, data: FontData| {
        f.font_data.insert(name.to_owned(), Arc::new(data));
        f.families.insert(family, vec![name.to_owned()]);
    };
    let weight = |w: f32, opsz: f32| {
        let mut d = FontData::from_static(inter);
        d.tweak.coords = VariationCoords::new([(b"wght", w), (b"opsz", opsz)]);
        d
    };
    add(FontFamily::Proportional, "regular", weight(420.0, 16.0));
    add(FontFamily::Name("medium".into()), "medium", weight(560.0, 18.0));
    add(FontFamily::Name("bold".into()), "bold", weight(680.0, 28.0));
    let icons = |bytes: &'static [u8]| {
        let mut d = FontData::from_static(bytes);
        d.tweak.y_offset_factor = 0.0;
        d
    };
    add(FontFamily::Name("icons".into()), "icons", icons(include_bytes!("../../../assets/fonts/Phosphor.ttf")));
    add(FontFamily::Name("icons-full".into()), "icons-full", icons(include_bytes!("../../../assets/fonts/Phosphor-Fill.ttf")));
    f.families.insert(FontFamily::Monospace, vec!["regular".to_owned()]);
    f
}

/// Puts the chosen look into use, for the launcher's own widgets and for egui's.
pub fn apply(ctx: &egui::Context, look: Look) {
    let p = if look == Look::Light { LIGHT } else { DARK };
    NOW.set(p);
    let theme = if p.dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(theme);
    ctx.style_mut_of(theme, |s| {
        s.text_styles = [
            (TextStyle::Small, regular(13.0)),
            (TextStyle::Body, regular(15.0)),
            (TextStyle::Button, medium(15.0)),
            (TextStyle::Heading, bold(26.0)),
            (TextStyle::Monospace, regular(14.0)),
        ]
        .into();
        // Nothing of egui's own fades in, such as its menus and dialogs. The controls' soft changes have a time of
        // their own (`widgets::SOON`).
        s.animation_time = 0.0;
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.45;
        s.spacing.item_spacing = Vec2::new(12.0, 8.0);
        s.spacing.button_padding = Vec2::new(16.0, 9.0);
        s.spacing.scroll.floating = true;
        s.spacing.scroll.bar_width = 9.0;
        s.spacing.scroll.floating_width = 5.0;
        s.spacing.scroll.foreground_color = false;
        // It would lie over the line that stays at the top of a page.
        s.spacing.scroll.fade.strength = 0.0;
        let v = &mut s.visuals;
        v.override_text_color = Some(p.text);
        v.weak_text_color = Some(p.dim);
        v.panel_fill = p.ground;
        v.window_fill = p.raised;
        v.window_stroke = Stroke::new(1.0, p.line);
        v.window_corner_radius = CornerRadius::same(CARD_RADIUS);
        v.menu_corner_radius = CornerRadius::same(BUTTON_RADIUS);
        v.extreme_bg_color = p.ground;
        v.faint_bg_color = p.raised;
        v.hyperlink_color = p.accent;
        v.selection.bg_fill = p.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.5, p.accent);
        for (w, fill) in [
            (&mut v.widgets.noninteractive, p.raised),
            (&mut v.widgets.inactive, p.raised),
            (&mut v.widgets.hovered, p.raised_hover),
            (&mut v.widgets.active, p.raised_hover),
            (&mut v.widgets.open, p.raised_hover),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, p.line);
            w.fg_stroke = Stroke::new(1.5, p.text);
            w.corner_radius = CornerRadius::same(BUTTON_RADIUS);
            w.expansion = 0.0;
        }
    });
}

/// A colour between two others.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

pub fn rgb(c: Color32) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far two colours are apart for the eye, as the accessibility rules measure it.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let l = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
        };
        let (x, y) = (light(a).max(light(b)), light(a).min(light(b)));
        (x + 0.05) / (y + 0.05)
    }

    #[test]
    fn every_text_can_be_read_on_its_ground() {
        for p in [DARK, LIGHT] {
            for ground in [p.ground, p.raised, p.raised_hover] {
                assert!(contrast(p.text, ground) > 10.0);
                assert!(contrast(p.dim, ground) > 4.5, "{:?} {}", ground, contrast(p.dim, ground));
            }
            assert!(contrast(p.on_accent, p.accent) > 4.5 && contrast(p.on_accent, p.accent_hover) > 4.5);
            for c in [p.good, p.bad, p.accent] {
                assert!(contrast(c, p.raised) > 4.5, "{c:?} {}", contrast(c, p.raised));
            }
        }
    }
}
