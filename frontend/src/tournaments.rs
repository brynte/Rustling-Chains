//! The start page: the user's tournaments, invitations and a new tournament.

use crate::api::{Api, Load, Submit};
use crate::create_dialog::{CreateDialog, Outcome};
use crate::results::ResultsPanel;
use crate::route::Route;
use crate::status;
use crate::theme;
use crate::types::{ExchangeWindow, InvitationStatus, Tournament, TournamentStatus};
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};

pub struct TournamentsPage {
    list: Load<Vec<Tournament>>,
    status: Load<Vec<TournamentStatus>>,
    results: ResultsPanel,
    show_declined: bool,
    create: Option<CreateDialog>,
    answer: Submit,
}

const LIST: &str = "/my-tournaments";
const STATUS: &str = "/me/status";

impl TournamentsPage {
    /// Something has happened to a trading window.
    pub fn refresh(&mut self, api: &Api) {
        self.status.reload(api.get(STATUS));
    }

    pub fn new(cx: &Cx) -> Self {
        Self {
            list: Load::new(cx.api.get(LIST)),
            status: Load::new(cx.api.get(STATUS)),
            results: ResultsPanel::new(cx),
            show_declined: false,
            create: None,
            answer: Submit::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.list.poll(cx.api);
        self.status.poll(cx.api);
        if self.answer.poll(cx.api) {
            self.list.reload(cx.api.get(LIST));
            self.status.reload(cx.api.get(STATUS));
        }

        let new = (cx.forum > 0).then(|| {
            RichText::new(format!("{} new", cx.forum))
                .small()
                .color(theme::accent())
        });
        let about = "Talk to everyone at Rustling Chains";
        if widgets::row(ui, "Bulletin board", about, new).clicked() {
            *cx.go = Some(Route::Forum);
        }
        self.results.show(ui, cx);
        ui.horizontal_wrapped(|ui| {
            ui.heading("Tournaments");
            if ui.add(widgets::primary_button("New tournament")).clicked() {
                self.create = Some(CreateDialog::new(
                    "New tournament",
                    "/fantasy-tournament".into(),
                    false,
                ));
            }
            if ui.button("Refresh").clicked() {
                self.list.reload(cx.api.get(LIST));
                self.status.reload(cx.api.get(STATUS));
            }
        });
        if let Some(e) = &self.answer.error {
            widgets::error(ui, e);
        }

        let statuses: &[TournamentStatus] = self.status.ok().map_or(&[], |s| s.as_slice());
        for s in statuses {
            // One that fills several rosters is told of once
            if s.draft
                .as_ref()
                .is_some_and(|d| d.tournament_id == s.tournament_id)
                || s.draft_soon
                    .as_ref()
                    .is_some_and(|d| s.draft.is_none() && d.tournament_id == s.tournament_id)
            {
                if let Some(id) = status::draft(ui, s, Some(&full_name(statuses, s))) {
                    *cx.go = Some(Route::Draft(id));
                }
            }
            // Only where something can or must soon be done; the rest is in the list.
            let soon = s
                .next
                .as_ref()
                .is_some_and(|n| n.starts_at - chrono::Utc::now() < chrono::Duration::days(7));
            if soon {
                status::absent(ui, s, Some(&full_name(statuses, s)));
            }
            if (soon || s.window == ExchangeWindow::AllowedToExchange)
                && status::warning(ui, s, Some(&full_name(statuses, s)), true)
            {
                *cx.go = Some(Route::Picks {
                    tournament: s.tournament_id,
                    user: cx.me,
                });
            }
        }

        let show_declined = &mut self.show_declined;
        let answer = &mut self.answer;
        widgets::loaded(ui, &self.list, |ui, list| {
            use InvitationStatus::*;
            // Sub-tournaments are found in their main tournament.
            let with = |status| {
                list.iter()
                    .filter(move |t| t.invitation_status == status && t.parent_id.is_none())
            };

            for t in with(Pending) {
                invitation(ui, cx, t, answer);
            }
            for t in with(Accepted) {
                let owner =
                    (t.owner_id == cx.me).then(|| RichText::new("Owner").small().color(theme::accent()));
                let of = |id: i32| statuses.iter().find(|s| s.tournament_id == id);
                let under = of(t.id).map_or(String::new(), status::summary);
                if widgets::row(ui, &t.name, &under, owner).clicked() {
                    *cx.go = Some(Route::Tournament(t.id));
                }
                for sub in statuses.iter().filter(|s| s.parent_id == Some(t.id)) {
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        ui.vertical(|ui| {
                            if widgets::row(ui, &sub.name, &status::summary(sub), None).clicked() {
                                *cx.go = Some(Route::Tournament(sub.tournament_id));
                            }
                        });
                    });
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
        if self.status.ok().is_some_and(|s| !s.is_empty()) {
            // For the countdowns.
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
        self.create_dialog(ui.ctx(), cx);
    }

    fn create_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some(create) = &mut self.create else { return };
        match create.show(ctx, cx) {
            Outcome::Open => return,
            Outcome::Cancelled => {}
            Outcome::Created => {
                cx.toasts.add(ctx, "Tournament created");
                self.list.reload(cx.api.get(LIST));
                self.status.reload(cx.api.get(STATUS));
            }
        }
        self.create = None;
    }
}

/// With the main tournament's name before a part's.
fn full_name(all: &[TournamentStatus], s: &TournamentStatus) -> String {
    match all.iter().find(|m| Some(m.tournament_id) == s.parent_id) {
        Some(main) => format!("{} – {}", main.name, s.name),
        None => s.name.clone(),
    }
}

fn invitation(ui: &mut Ui, cx: &Cx, t: &Tournament, answer: &mut Submit) {
    let declined = t.invitation_status == InvitationStatus::Declined;
    egui::Frame::new()
        .fill(theme::card())
        .stroke(egui::Stroke::new(
            1.0,
            if declined { theme::bad() } else { theme::good() },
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
