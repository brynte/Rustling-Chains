//! Inviting someone to a tournament, by username, by e-mail or with a link.

use crate::api::{segment, Api, Load, Submit};
use crate::types::{Invitation, InviteLink};
use crate::widgets::{self, Cx};
use chrono::Local;
use serde_json::json;

pub struct InviteDialog {
    tournament: i32,
    to: String,
    submit: Submit,
    /// Mailed ones that have not been used.
    sent: Load<Vec<Invitation>>,
    withdraw: Submit,
    link: Load<InviteLink>,
    /// Making the link or turning it off.
    change_link: Submit,
}

#[derive(Clone, Copy)]
enum LinkAction {
    Make,
    Copy,
    TurnOff,
}

fn list(tournament: i32) -> String {
    format!("/fantasy-tournament/{tournament}/invitations")
}

fn link_path(tournament: i32) -> String {
    format!("/fantasy-tournament/{tournament}/invite-link")
}

impl InviteDialog {
    pub fn new(api: &Api, tournament: i32) -> Self {
        Self {
            tournament,
            to: String::new(),
            submit: Submit::default(),
            sent: Load::new(api.get(&list(tournament))),
            withdraw: Submit::default(),
            link: Load::new(api.get(&link_path(tournament))),
            change_link: Submit::default(),
        }
    }

    fn link_section(&self, ui: &mut egui::Ui) -> Option<LinkAction> {
        let mut action = None;
        ui.add_space(6.0);
        ui.label("Invitation link");
        let busy = self.change_link.busy();
        match self.link.ok().map(|l| l.url.as_deref()) {
            Some(Some(url)) => {
                ui.add(egui::Label::new(egui::RichText::new(url).size(14.0)).truncate());
                ui.horizontal(|ui| {
                    if ui.add(widgets::primary_button("Copy link")).clicked() {
                        action = Some(LinkAction::Copy);
                    }
                    if ui.add_enabled(!busy, egui::Button::new("Turn off")).clicked() {
                        action = Some(LinkAction::TurnOff);
                    }
                });
                widgets::muted(ui, "Anyone with the link can join, until you turn it off.");
            }
            Some(None) => {
                if ui.add_enabled(!busy, egui::Button::new("Make a link")).clicked() {
                    action = Some(LinkAction::Make);
                }
                widgets::muted(ui, "To share in a chat, for example. Anyone who has it can join.");
            }
            None => {
                widgets::loaded(ui, &self.link, |_, _| {});
            }
        }
        if let Some(e) = &self.change_link.error {
            widgets::error(ui, e);
        }
        action
    }

    /// True when it is to be closed.
    pub fn show(&mut self, ctx: &egui::Context, cx: &mut Cx) -> bool {
        self.sent.poll(cx.api);
        if self.withdraw.poll(cx.api) {
            self.sent.reload(cx.api.get(&list(self.tournament)));
        }
        self.link.poll(cx.api);
        if self.change_link.poll(cx.api) {
            self.link.reload(cx.api.get(&link_path(self.tournament)));
        }
        if self.submit.poll(cx.api) {
            let to = self.to.trim();
            cx.toasts.add(
                ctx,
                if to.contains('@') {
                    format!("An invitation is sent to {to}")
                } else {
                    format!("{to} is invited")
                },
            );
            return true;
        }
        let mut withdraw = None;
        let mut link = None;
        let ((send, cancel), close) = widgets::dialog(ctx, "Invite player", |ui| {
            ui.label("Username or e-mail address");
            let field = ui.add(widgets::field(&mut self.to).desired_width(f32::INFINITY));
            if self.to.is_empty() && ui.memory(|m| m.focused().is_none()) {
                field.request_focus();
            }
            widgets::muted(
                ui,
                "By e-mail you can also invite someone who has no account. They get a link.",
            );
            if let Some(e) = &self.submit.error {
                widgets::error(ui, e);
            }
            let busy = self.submit.busy();
            let ready = !self.to.trim().is_empty();
            let (ok, cancel) = widgets::dialog_buttons(ui, "Invite", ready, busy);
            link = self.link_section(ui);
            if let Some(sent) = self.sent.ok().filter(|s| !s.is_empty()) {
                ui.add_space(6.0);
                ui.label("Waiting for an answer");
                egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                    for i in sent {
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let button = egui::Button::new("Withdraw");
                                if ui.add_enabled(!self.withdraw.busy(), button).clicked() {
                                    withdraw = Some(i.id);
                                }
                                let date = i.sent.with_timezone(&Local).format("%-d %b");
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.add(egui::Label::new(format!("{} · {date}", i.email)).truncate());
                                });
                            });
                        });
                    }
                });
                if let Some(e) = &self.withdraw.error {
                    widgets::error(ui, e);
                }
            }
            (ok || (ready && !busy && widgets::entered(ui, &field)), cancel)
        });
        if let Some(id) = withdraw {
            self.withdraw
                .start(cx.api.delete(&format!("{}/{id}", list(self.tournament))));
        }
        let path = link_path(self.tournament);
        match link {
            Some(LinkAction::Make) => self.change_link.start(cx.api.post(&path, None::<&()>)),
            Some(LinkAction::TurnOff) => self.change_link.start(cx.api.delete(&path)),
            Some(LinkAction::Copy) => {
                if let Some(url) = self.link.ok().and_then(|l| l.url.clone()) {
                    ctx.copy_text(url);
                    cx.toasts.add(ctx, "The link is copied");
                }
            }
            None => {}
        }
        if send {
            let to = self.to.trim();
            self.submit.start(if to.contains('@') {
                cx.api.post(&list(self.tournament), Some(&json!({ "email": to })))
            } else {
                let path = format!("/fantasy-tournament/{}/invite/{}", self.tournament, segment(to));
                cx.api.post(&path, None::<&()>)
            });
        }
        (cancel || close) && !self.submit.busy()
    }
}
