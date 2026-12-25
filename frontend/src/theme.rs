//! Dark, warm and orange like the old app. index.html repeats the colours for
//! the login form.

use egui::Color32;

pub const ACCENT: Color32 = Color32::from_rgb(255, 148, 0);
pub const MUTED: Color32 = Color32::from_rgb(169, 156, 137);
pub const GOOD: Color32 = Color32::from_rgb(60, 130, 76);
/// Something to do soon.
/// Text that tells of more points
pub const UP: Color32 = Color32::from_rgb(126, 211, 138);
pub const WARN: Color32 = Color32::from_rgb(166, 92, 0);
pub const INFO: Color32 = Color32::from_rgb(48, 98, 150);
pub const BAD: Color32 = Color32::from_rgb(160, 52, 46);
pub const ERROR_TEXT: Color32 = Color32::from_rgb(255, 138, 128);
const PAGE: Color32 = Color32::from_rgb(26, 22, 17);
pub const CARD: Color32 = Color32::from_rgb(38, 32, 26);
const LINE: Color32 = Color32::from_rgb(64, 54, 42);
const FIELD: Color32 = Color32::from_rgb(20, 17, 13);
const TEXT: Color32 = Color32::from_rgb(236, 228, 216);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PAGE;
    v.window_fill = CARD;
    v.window_stroke.color = LINE;
    v.faint_bg_color = CARD;
    v.extreme_bg_color = FIELD;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = Color32::from_rgb(150, 88, 4);
    v.selection.stroke.color = Color32::WHITE;
    v.widgets.noninteractive.bg_stroke.color = LINE;
    v.widgets.noninteractive.fg_stroke.color = TEXT;
    v.widgets.inactive.fg_stroke.color = TEXT;
    v.widgets.inactive.weak_bg_fill = LINE;
    v.widgets.inactive.bg_fill = LINE;
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(84, 70, 52);
    v.widgets.hovered.bg_stroke.color = ACCENT;
    // Also what has the keyboard focus, so it must not look like a chosen one.
    v.widgets.active.weak_bg_fill = Color32::from_rgb(84, 70, 52);
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.all_styles_mut(|s| {
        use egui::{FontFamily::Proportional, FontId, TextStyle};
        s.text_styles
            .insert(TextStyle::Body, FontId::new(15.0, Proportional));
        s.text_styles
            .insert(TextStyle::Button, FontId::new(15.0, Proportional));
        s.text_styles
            .insert(TextStyle::Small, FontId::new(12.5, Proportional));
        s.text_styles
            .insert(TextStyle::Heading, FontId::new(21.0, Proportional));
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 7.0);
        // Big enough for a finger.
        s.spacing.interact_size.y = 34.0;
    });
}
