//! What the participants of a tournament write to each other.

use crate::api::{Load, Submit};
use crate::league::Chat;
use crate::theme;
use crate::types::Tournament;
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};
use serde_json::json;

const EVERY: f64 = 5.0;
const LONGEST: usize = 1000;

pub struct ChatPage {
    id: i32,
    tournament: Load<Tournament>,
    chat: Load<Chat>,
    asked: f64,
    text: String,
    submit: Submit,
    remove: Submit,
}

impl ChatPage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        Self {
            id,
            tournament: Load::new(cx.api.get(&format!("/fantasy-tournament/{id}"))),
            chat: Load::new(cx.api.get(&path(id))),
            asked: 0.0,
            text: String::new(),
            submit: Submit::default(),
            remove: Submit::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.tournament.poll(cx.api);
        self.chat.poll(cx.api);
        let now = ui.input(|i| i.time);
        if self.asked == 0.0 {
            self.asked = now;
        }
        let sent = self.submit.poll(cx.api);
        if sent {
            self.text.clear();
        }
        if self.remove.poll(cx.api) || sent || now - self.asked > EVERY {
            self.asked = now;
            self.chat.update(cx.api.get(&path(self.id)));
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(EVERY));

        ui.heading("Chat");
        widgets::muted(ui, "For everyone in the tournament and its sub-tournaments.");
        let control = self.tournament.ok().is_some_and(|t| cx.controls(t.owner_id));
        // The field below must always be seen
        let bottom = ui.ctx().content_rect().bottom();
        let height = (bottom - ui.next_widget_position().y - 190.0).max(200.0);
        let mut remove = None;
        widgets::loaded(ui, &self.chat, |ui, chat| {
            egui::ScrollArea::vertical()
                .id_salt("messages")
                .max_height(height)
                .auto_shrink([false, true])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    if chat.messages.is_empty() {
                        widgets::muted(ui, "Nobody has written anything yet.");
                    }
                    for m in &chat.messages {
                        ui.horizontal_wrapped(|ui| {
                            let mine = m.user.id == cx.me;
                            let color = if mine { theme::accent() } else { theme::up() };
                            ui.label(RichText::new(&m.user.name).strong().color(color));
                            let at = m.at.with_timezone(&chrono::Local).format("%-d %b %H:%M");
                            ui.label(RichText::new(at.to_string()).small().color(theme::muted()));
                            if (mine || control) && ui.small_button("✖").on_hover_text("Remove").clicked() {
                                remove = Some(m.id);
                            }
                        });
                        ui.add(egui::Label::new(&m.text).wrap());
                        ui.add_space(4.0);
                    }
                });
        });
        if let Some(id) = remove.filter(|_| !self.remove.busy()) {
            self.remove
                .start(cx.api.delete(&format!("{}/{id}", path(self.id))));
        }
        for e in [&self.submit.error, &self.remove.error].into_iter().flatten() {
            widgets::error(ui, e);
        }
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 80.0).max(120.0);
            let field = ui.add(
                widgets::field(&mut self.text)
                    .hint_text("Write something")
                    .char_limit(LONGEST)
                    .desired_width(width),
            );
            let entered = widgets::entered(ui, &field);
            let ready = !self.text.trim().is_empty() && !self.submit.busy();
            let send = ui.add_enabled(ready, widgets::primary_button("Send")).clicked();
            if ready && (send || entered) {
                let body = json!({"text": self.text.trim()});
                self.submit.start(cx.api.post(&path(self.id), Some(&body)));
            }
        });
    }
}

fn path(id: i32) -> String {
    format!("/fantasy-tournament/{id}/chat")
}
