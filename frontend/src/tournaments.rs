//! The start page: the user's tournaments, invitations and a new tournament.

use crate::api::{Load, Submit};
use crate::route::Route;
use crate::theme;
use crate::types::{CreateTournament, Division, InvitationStatus, Tournament};
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};

pub struct TournamentsPage {
    list: Load<Vec<Tournament>>,
    show_declined: bool,
    create: Option<Create>,
    answer: Submit,
}

struct Create {
    name: String,
    max_picks: i32,
    divisions: [bool; 2],
    submit: Submit,
}

const LIST: &str = "/my-tournaments";

impl TournamentsPage {
    pub fn new(cx: &Cx) -> Self {
        Self {
            list: Load::new(cx.api.get(LIST)),
            show_declined: false,
            create: None,
            answer: Submit::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.list.poll(cx.api);
        if self.answer.poll(cx.api) {
            self.list.reload(cx.api.get(LIST));
        }

        ui.horizontal_wrapped(|ui| {
            ui.heading("Tournaments");
            if ui.add(widgets::primary_button("New tournament")).clicked() {
                self.create = Some(Create {
                    name: String::new(),
                    max_picks: 3,
                    divisions: [true, true],
                    submit: Submit::default(),
                });
            }
            if ui.button("Refresh").clicked() {
                self.list.reload(cx.api.get(LIST));
            }
        });
        if let Some(e) = &self.answer.error {
            widgets::error(ui, e);
        }

        let show_declined = &mut self.show_declined;
        let answer = &mut self.answer;
        widgets::loaded(ui, &self.list, |ui, list| {
            use InvitationStatus::*;
            let with = |status| list.iter().filter(move |t| t.invitation_status == status);

            for t in with(Pending) {
                invitation(ui, cx, t, answer);
            }
            for t in with(Accepted) {
                let owner =
                    (t.owner_id == cx.me).then(|| RichText::new("Owner").small().color(theme::ACCENT));
                if widgets::row(ui, &t.name, "", owner).clicked() {
                    *cx.go = Some(Route::Tournament(t.id));
                }
            }
            if with(Pending).chain(with(Accepted)).next().is_none() {
                widgets::muted(
                    ui,
                    "No tournaments yet. Create one, or ask a friend to invite you.",
                );
            }
            if with(Declined).next().is_some() {
                ui.checkbox(show_declined, "Show declined");
                if *show_declined {
                    for t in with(Declined) {
                        invitation(ui, cx, t, answer);
                    }
                }
            }
        });
        self.create_dialog(ui.ctx(), cx);
    }

    fn create_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some(c) = &mut self.create else { return };
        if c.submit.poll(cx.api) {
            cx.toasts.add(ctx, "Tournament created");
            self.list.reload(cx.api.get(LIST));
            self.create = None;
            return;
        }
        let ((send, cancel), close) = widgets::dialog(ctx, "New tournament", |ui| {
            ui.label("Name");
            let name = ui.add(widgets::field(&mut c.name).desired_width(f32::INFINITY));
            if c.name.is_empty() && !c.submit.busy() && ui.memory(|m| m.focused().is_none()) {
                name.request_focus();
            }
            ui.horizontal(|ui| {
                ui.label("Picks per player");
                ui.add(egui::DragValue::new(&mut c.max_picks).range(1..=50));
            });
            ui.horizontal(|ui| {
                ui.label("Divisions");
                for (on, division) in c.divisions.iter_mut().zip(Division::ALL) {
                    ui.checkbox(on, division.label());
                }
            });
            if let Some(e) = &c.submit.error {
                widgets::error(ui, e);
            }
            let ready = !c.name.trim().is_empty() && c.divisions.contains(&true);
            let (ok, cancel) = widgets::dialog_buttons(ui, "Create", ready, c.submit.busy());
            (
                ok || (ready && !c.submit.busy() && widgets::entered(ui, &name)),
                cancel,
            )
        });
        if send {
            c.submit.start(
                cx.api.post(
                    "/fantasy-tournament",
                    Some(&CreateTournament {
                        name: c.name.trim().to_owned(),
                        max_picks_per_user: c.max_picks,
                        divisions: Division::ALL
                            .into_iter()
                            .zip(c.divisions)
                            .filter_map(|(d, on)| on.then_some(d))
                            .collect(),
                    }),
                ),
            );
        } else if (cancel || close) && !c.submit.busy() {
            self.create = None;
        }
    }
}

fn invitation(ui: &mut Ui, cx: &Cx, t: &Tournament, answer: &mut Submit) {
    let declined = t.invitation_status == InvitationStatus::Declined;
    egui::Frame::new()
        .fill(theme::CARD)
        .stroke(egui::Stroke::new(
            1.0,
            if declined { theme::BAD } else { theme::GOOD },
        ))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&t.name).strong());
            widgets::muted(
                ui,
                if declined {
                    "You declined the invitation"
                } else {
                    "You are invited"
                },
            );
            ui.horizontal(|ui| {
                let mut choice = None;
                if ui
                    .add_enabled(!answer.busy(), widgets::primary_button("Accept"))
                    .clicked()
                {
                    choice = Some(true);
                }
                if !declined
                    && ui
                        .add_enabled(!answer.busy(), egui::Button::new("Decline"))
                        .clicked()
                {
                    choice = Some(false);
                }
                if let Some(yes) = choice {
                    answer.start(cx.api.post(
                        &format!("/fantasy-tournament/{}/answer-invite/{yes}", t.id),
                        None::<&()>,
                    ));
                }
            });
        });
}
