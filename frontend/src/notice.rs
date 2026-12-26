//! What the owner of a tournament wants everyone to see at the top of its page.

use crate::api::Submit;
use crate::league::Board;
use crate::theme;
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};
use serde_json::json;

const LONGEST: usize = 1000;

pub fn show(ui: &mut Ui, board: &Board) {
    let Some(text) = &board.notice else { return };
    egui::Frame::new()
        .fill(theme::card())
        .stroke(egui::Stroke::new(1.0, theme::accent()))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("From the owner").strong().color(theme::accent()));
            ui.add(egui::Label::new(text).wrap());
            if let Some(at) = board.notice_at {
                let at = at.with_timezone(&chrono::Local).format("%-d %B %Y, %H:%M");
                ui.label(RichText::new(at.to_string()).small().color(theme::muted()));
            }
        });
}

pub struct NoticeDialog {
    text: String,
    submit: Submit,
}

impl NoticeDialog {
    pub fn new(text: String) -> Self {
        Self {
            text,
            submit: Submit::default(),
        }
    }

    /// True when it is to close.
    pub fn show(&mut self, ctx: &egui::Context, cx: &mut Cx, tournament: i32) -> bool {
        if self.submit.poll(cx.api) {
            cx.toasts.add(ctx, "The notice is saved");
            return true;
        }
        let ((send, cancel), close) = widgets::dialog(ctx, "Notice", |ui| {
            ui.label("Everyone sees it at the top of the tournament's page, and gets a notification.");
            ui.add(
                egui::TextEdit::multiline(&mut self.text)
                    .margin(egui::Margin::symmetric(9, 8))
                    .char_limit(LONGEST)
                    .desired_rows(5)
                    .desired_width(f32::INFINITY),
            );
            widgets::muted(ui, "Save it empty to remove it.");
            if let Some(e) = &self.submit.error {
                widgets::error(ui, e);
            }
            widgets::dialog_buttons(ui, "Save", true, self.submit.busy())
        });
        if send {
            let path = format!("/fantasy-tournament/{tournament}/notice");
            self.submit
                .start(cx.api.post(&path, Some(&json!({"text": self.text.trim()}))));
        }
        (cancel || close) && !self.submit.busy()
    }
}
