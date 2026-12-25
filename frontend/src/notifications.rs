//! The user's notifications.

use crate::api::{Load, Submit};
use crate::route::Route;
use crate::theme;
use crate::types::Inbox;
use crate::widgets::{self, Ask, Cx};
use chrono::Local;
use egui::{RichText, Ui};

pub const INBOX: &str = "/me/notifications";

pub struct NotificationsPage {
    inbox: Load<Inbox>,
    read: Submit,
}

impl NotificationsPage {
    pub fn new(cx: &Cx) -> Self {
        Self {
            inbox: Load::new(cx.api.get(INBOX)),
            read: Submit::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.inbox.poll(cx.api) {
            // Seen now. The page still shows which ones were new.
            if let Some(inbox) = self.inbox.ok().filter(|i| i.unread > 0) {
                let latest = inbox.items.first().map_or(0, |n| n.id);
                self.read
                    .start(cx.api.post(&format!("{INBOX}/read/{latest}"), None::<&()>));
            }
        }
        if self.read.poll(cx.api) {
            *cx.ask = Some(Ask::ReloadInbox);
        }
        ui.heading("Notifications");
        ui.horizontal_wrapped(|ui| {
            widgets::muted(ui, "Choose which ones you also get by e-mail under");
            if ui.link("Account").clicked() {
                *cx.go = Some(Route::Account);
            }
        });
        widgets::loaded(ui, &self.inbox, |ui, inbox| {
            if inbox.items.is_empty() {
                widgets::muted(
                    ui,
                    "Nothing yet. You are told here when your trading windows open and close, and \
                     when your roster is not full before a competition.",
                );
            }
            for n in &inbox.items {
                let stroke = if n.read { theme::CARD } else { theme::ACCENT };
                egui::Frame::new()
                    .fill(theme::CARD)
                    .stroke(egui::Stroke::new(1.0, stroke))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(&n.title).strong());
                        ui.label(&n.body);
                        ui.horizontal(|ui| {
                            let time = n
                                .created_at
                                .with_timezone(&Local)
                                .format("%-d %B %Y, %H:%M")
                                .to_string();
                            ui.label(RichText::new(time).small().color(theme::MUTED));
                            if ui.link("Open").clicked() {
                                let address = format!("#/tournament/{}/{}", n.tournament_id, n.page);
                                *cx.go = Some(Route::parse(&address));
                            }
                        });
                    });
            }
        });
    }
}
