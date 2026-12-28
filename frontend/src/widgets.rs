//! Pieces shared by the pages.

use crate::api::{Api, Load};
use crate::background::Background;
use crate::details::{self, Details, Who};
use crate::links;
use crate::portrait::portrait;
use crate::route::Route;
use crate::theme;
use crate::types::Me;
use egui::{Color32, RichText, Ui};

pub enum Ask {
    LogOut,
    /// The user's own details have changed.
    ReloadMe,
    /// Notifications have been read.
    ReloadInbox,
    /// Shows the tournament as other participants see it.
    ViewAsParticipant,
    /// The last day whose results are shown has been saved.
    ResultsUntil(Option<chrono::NaiveDate>),
    ResultsFromStart(bool),
}

/// What a page needs from the app while it is drawn.
pub struct Cx<'a> {
    pub api: &'a Api,
    /// The id of the logged in user.
    pub me: i32,
    pub user: &'a Me,
    /// An owner or admin is looking at the pages as other participants see them.
    pub plain: bool,
    /// Something the page asks of the app.
    pub ask: &'a mut Option<Ask>,
    pub go: &'a mut Option<Route>,
    pub toasts: &'a mut Toasts,
    pub background: &'a mut Background,
    pub details: &'a Details,
    /// How much is new on the bulletin board.
    pub forum: i64,
}

impl<'a> Cx<'a> {
    /// A disc golfer in a row that can be opened. `key` tells the rows apart.
    pub fn who(&self, tournament: i32, player: i32, key: impl std::hash::Hash + std::fmt::Debug) -> Who<'a> {
        Who {
            api: self.api,
            details: self.details,
            tournament,
            player,
            key: egui::Id::new(("who", player, key)),
            link: true,
            large: details::LARGE,
        }
    }

    /// Whether to show what only the owner of a tournament can do.
    pub fn owns(&self, owner_id: i32) -> bool {
        !self.plain && owner_id == self.me
    }

    /// Whether to show what the owner and admins can do.
    pub fn controls(&self, owner_id: i32) -> bool {
        self.owns(owner_id) || (!self.plain && self.user.admin)
    }
}

/// Short messages at the bottom that go away by themselves.
#[derive(Default)]
pub struct Toasts(Vec<(String, f64)>);

impl Toasts {
    pub fn add(&mut self, ctx: &egui::Context, text: impl Into<String>) {
        self.0.push((text.into(), ctx.input(|i| i.time) + 4.0));
    }

    /// `above` is how much there is at the bottom to keep clear of.
    pub fn show(&mut self, ctx: &egui::Context, above: f32) {
        let now = ctx.input(|i| i.time);
        self.0.retain(|(_, until)| *until > now);
        if self.0.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::new("toasts"))
            .order(egui::Order::Foreground)
            .interactable(false)
            .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -20.0 - above])
            .show(ctx, |ui| {
                for (text, _) in &self.0 {
                    egui::Frame::new()
                        .fill(theme::good())
                        .corner_radius(8)
                        .inner_margin(12)
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(text).color(Color32::WHITE)).extend())
                        });
                }
            });
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

pub fn error(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(theme::error()));
}

pub fn muted(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(theme::muted()));
}

/// Draws loaded data, or the spinner or error in its place.
pub fn loaded<T: Send + 'static>(ui: &mut Ui, load: &Load<T>, add: impl FnOnce(&mut Ui, &T)) {
    match load.get() {
        None => {
            ui.spinner();
        }
        Some(Err(e)) => error(ui, e),
        Some(Ok(value)) => add(ui, value),
    }
}

pub fn primary_button(text: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).color(theme::on_accent()).strong()).fill(theme::accent())
}

/// A full-width card that can be clicked: a title, a line under it, and
/// something to the right.
pub fn row(ui: &mut Ui, title: &str, subtitle: &str, right: Option<RichText>) -> egui::Response {
    row_with(ui, title, subtitle, right, None)
}

/// As `row`, with something more to the left of what is to the right.
pub fn row_with(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    right: Option<RichText>,
    more: Option<RichText>,
) -> egui::Response {
    any_row(ui, None, title, subtitle, right, more)
}

/// As `row`, for a disc golfer: with the picture first.
pub fn player_row(
    ui: &mut Ui,
    api: &Api,
    pdga_number: i32,
    title: &str,
    subtitle: &str,
    right: Option<RichText>,
) -> egui::Response {
    any_row(ui, Some((api, pdga_number)), title, subtitle, right, None)
}

fn any_row(
    ui: &mut Ui,
    picture: Option<(&Api, i32)>,
    title: &str,
    subtitle: &str,
    right: Option<RichText>,
    more: Option<RichText>,
) -> egui::Response {
    let frame = egui::Frame::new()
        .fill(theme::card())
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10));
    let id = ui.next_auto_id();
    let shown = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.style_mut().interaction.selectable_labels = false;
        let height = if subtitle.is_empty() { 22.0 } else { 40.0 };
        ui.spacing_mut().interact_size.y = height;
        ui.horizontal(|ui| {
            if let Some((api, number)) = picture {
                portrait(ui, api, number, 40.0);
            }
            // The right part first, so that a long title is cut and not it.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(right) = right {
                    ui.label(right);
                }
                if let Some(more) = more {
                    ui.label(more);
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(egui::Label::new(RichText::new(title).strong()).truncate());
                    if !subtitle.is_empty() {
                        ui.add(
                            egui::Label::new(RichText::new(subtitle).small().color(theme::muted()))
                                .truncate(),
                        );
                    }
                });
            });
        });
    });
    let response = ui.interact(shown.response.rect, id.with("row"), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
    if response.hovered() || response.has_focus() {
        ui.painter().rect_stroke(
            response.rect,
            8.0,
            egui::Stroke::new(1.0, theme::accent()),
            egui::StrokeKind::Inside,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A dialog's bottom row. Returns (confirmed, cancelled).
pub fn dialog_buttons(ui: &mut Ui, confirm: &str, enabled: bool, busy: bool) -> (bool, bool) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let ok = ui
            .add_enabled(enabled && !busy, primary_button(confirm))
            .clicked();
        let cancel = ui.add_enabled(!busy, egui::Button::new("Cancel")).clicked();
        if busy {
            ui.spinner();
        }
        (ok, cancel)
    })
    .inner
}

/// A dialog in the middle of the page. True when it should close, by a click
/// outside or Escape.
pub fn dialog<R>(ctx: &egui::Context, title: &str, add: impl FnOnce(&mut Ui) -> R) -> (R, bool) {
    let frame = egui::Frame::popup(&ctx.global_style())
        .inner_margin(18)
        .corner_radius(12);
    let modal = egui::Modal::new(egui::Id::new(title))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width((ui.ctx().content_rect().width() - 60.0).min(340.0));
            ui.heading(title);
            ui.add_space(4.0);
            // What is taller than the window scrolls, below the title. Without
            // the least height it would keep the height that it had at first.
            let room = (ui.ctx().content_rect().height() - 110.0).max(80.0);
            egui::ScrollArea::vertical()
                .max_height(room)
                .min_scrolled_height(room)
                .show(ui, add)
                .inner
        });
    let close = modal.should_close();
    (modal.inner, close)
}

pub fn field(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).margin(egui::Margin::symmetric(9, 8))
}

/// True when Enter was pressed in this one-line field. The field keeps the
/// focus, so that a wrong value can be corrected at once.
pub fn entered(ui: &Ui, field: &egui::Response) -> bool {
    let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if entered {
        field.request_focus();
    }
    entered
}

/// A card that holds more than a row.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(theme::card())
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A disc golfer in a line of text. True when clicked.
pub fn player(ui: &mut Ui, api: &Api, tournament: i32, player: i32, name: &str) -> bool {
    portrait(ui, api, player, 28.0);
    links::page(ui, name, Route::Player { tournament, player })
}

/// A field for a password.
pub fn secret(text: &mut String) -> egui::TextEdit<'_> {
    field(text).password(true).desired_width(340.0)
}

/// A heading for the next part of a page.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(title).size(17.0).strong().color(theme::accent()));
}

/// Buttons to choose between a few values.
pub fn choice<T: Copy + PartialEq>(ui: &mut Ui, value: &mut T, all: &[T], label: fn(T) -> &'static str) {
    ui.horizontal_wrapped(|ui| {
        for &one in all {
            ui.selectable_value(value, one, label(one));
        }
    });
}
