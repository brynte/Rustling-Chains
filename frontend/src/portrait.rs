//! Disc golfers' pictures from PDGA.

use crate::api::Api;
use crate::theme;
use egui::Ui;

/// Takes a round space of this size, and draws the picture in it.
pub fn portrait(ui: &mut Ui, api: &Api, pdga_number: i32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
    // Those further down in a long list are fetched when they are scrolled to
    if ui.is_rect_visible(rect) {
        paint(ui, api, pdga_number, rect);
    }
}

/// Draws the picture, or a head and shoulders, in a square.
pub fn paint(ui: &Ui, api: &Api, pdga_number: i32, rect: egui::Rect) {
    let radius = rect.width() / 2.0;
    let image = egui::Image::new(api.url(&format!("/player/{pdga_number}/image")))
        .corner_radius(radius as u8)
        .show_loading_spinner(false);
    let ready = matches!(
        image.load_for_size(ui.ctx(), rect.size()),
        Ok(egui::load::TexturePoll::Ready { .. })
    );
    if ready {
        image.paint_at(ui, rect);
        return;
    }
    // Someone without a picture: a head and shoulders
    let c = rect.center();
    let p = ui.painter();
    p.circle_filled(c, radius, theme::line());
    p.circle_filled(c - egui::vec2(0.0, radius * 0.25), radius * 0.32, theme::muted());
    let body = egui::Rect::from_center_size(
        c + egui::vec2(0.0, radius * 0.48),
        egui::vec2(radius * 1.1, radius * 0.5),
    );
    let round = (radius * 0.25) as u8;
    p.rect_filled(body, round, theme::muted());
}
