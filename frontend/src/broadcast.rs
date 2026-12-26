//! Messages from the admins to everyone: the popup, and where they are written.

use crate::api::{Api, Load, Submit};
use crate::forum::{ago, writing, written};
use crate::theme;
use crate::widgets::{self, Ask, Cx};
use chrono::{DateTime, Utc};
use egui::{RichText, Ui};
use serde::Deserialize;
use serde_json::json;

const PATH: &str = "/admin/broadcast";
const LONGEST_TITLE: usize = 100;
const LONGEST: usize = 2000;

#[derive(Clone, Debug, Deserialize)]
pub struct Broadcast {
    pub id: i32,
    pub title: String,
    pub text: String,
}

/// Shows the one that waits for the user, on whatever page they are.
#[derive(Default)]
pub struct Popup {
    /// Closed here, though the server may not know yet.
    closed: Option<i32>,
    submit: Submit,
}

impl Popup {
    /// True when there may be another one to fetch.
    pub fn show(&mut self, ctx: &egui::Context, api: &Api, message: Option<&Broadcast>) -> bool {
        let next = self.submit.poll(api);
        let Some(m) = message.filter(|m| self.closed != Some(m.id)) else {
            return next;
        };
        // Only the button closes it, so that nobody misses it by a stray click
        let (ok, _) = widgets::dialog(ctx, &m.title, |ui| {
            written(ui, &m.text);
            ui.add_space(6.0);
            ui.add(widgets::primary_button("OK")).clicked()
        });
        if ok {
            self.closed = Some(m.id);
            let path = format!("/me/broadcast/{}/close", m.id);
            self.submit.start(api.post(&path, None::<&()>));
        }
        next
    }
}

#[derive(Clone, Debug, Deserialize)]
struct Sent {
    id: i32,
    title: String,
    text: String,
    created_at: DateTime<Utc>,
    seen: i64,
    users: i64,
}

/// The admins' tab.
pub struct BroadcastAdmin {
    list: Load<Vec<Sent>>,
    title: String,
    text: String,
    send: Submit,
    remove: Option<(i32, Submit)>,
}

impl BroadcastAdmin {
    pub fn new(cx: &Cx) -> Self {
        Self {
            list: Load::new(cx.api.get(PATH)),
            title: String::new(),
            text: String::new(),
            send: Submit::default(),
            remove: None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.list.poll(cx.api);
        if self.send.poll(cx.api) {
            self.title.clear();
            self.text.clear();
            cx.toasts.add(ui.ctx(), "Sent to everyone");
            self.list.update(cx.api.get(PATH));
            // The admin gets it too, and so sees what it looks like
            *cx.ask = Some(Ask::ReloadInbox);
        }
        widgets::card(ui, |ui| {
            ui.label(RichText::new("Message to everyone on the site").strong());
            widgets::muted(
                ui,
                "It pops up for every user until they press OK, also for those who log in later.",
            );
            ui.add(
                widgets::field(&mut self.title)
                    .hint_text("Title")
                    .char_limit(LONGEST_TITLE)
                    .desired_width(f32::INFINITY),
            );
            writing(ui, &mut self.text, "Message", 4, LONGEST);
            if let Some(e) = &self.send.error {
                widgets::error(ui, e);
            }
            let ready = !self.title.trim().is_empty() && !self.text.trim().is_empty() && !self.send.busy();
            if ui
                .add_enabled(ready, widgets::primary_button("Send to everyone"))
                .clicked()
            {
                let body = json!({"title": self.title, "text": self.text});
                self.send.start(cx.api.post(PATH, Some(&body)));
            }
        });
        let mut remove = None;
        widgets::loaded(ui, &self.list, |ui, list| {
            if list.is_empty() {
                widgets::muted(ui, "No messages yet.");
            }
            for m in list {
                widgets::card(ui, |ui| {
                    ui.label(RichText::new(&m.title).strong());
                    written(ui, &m.text);
                    ui.horizontal_wrapped(|ui| {
                        let when = ago(Utc::now(), m.created_at);
                        let text = format!("{when} · read by {} of {}", m.seen, m.users);
                        ui.label(RichText::new(text).size(14.0).color(theme::muted()));
                        if ui.button("Remove").clicked() {
                            remove = Some(m.id);
                        }
                    });
                });
            }
        });
        if let Some(id) = remove {
            self.remove = Some((id, Submit::default()));
        }
        self.removal(ui.ctx(), cx);
    }

    fn removal(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some((id, submit)) = &mut self.remove else {
            return;
        };
        if submit.poll(cx.api) {
            self.remove = None;
            self.list.update(cx.api.get(PATH));
            *cx.ask = Some(Ask::ReloadInbox);
            return;
        }
        let ((ok, cancel), close) = widgets::dialog(ctx, "Remove the message?", |ui| {
            ui.label("Those who have not read it yet will not see it.");
            if let Some(e) = &submit.error {
                widgets::error(ui, e);
            }
            widgets::dialog_buttons(ui, "Remove", true, submit.busy())
        });
        if ok {
            submit.start(cx.api.delete(&format!("{PATH}/{id}")));
        } else if (cancel || close) && !submit.busy() {
            self.remove = None;
        }
    }
}
