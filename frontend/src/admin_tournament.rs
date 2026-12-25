//! Everything in one tournament, for admins to see and change.

use crate::admin::{describe, OVERVIEW};
use crate::admin_dialog::{Change, Dialog, Editor};
use crate::api::{Api, Load};
use crate::event_picker::EventPicker;
use crate::route::Route;
use crate::theme;
use crate::types::{
    is_placeholder, AdminTournament, Division, InvitationStatus, Overview, TournamentDetails,
};
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Participants,
    Picks,
    Results,
}

pub struct AdminTournamentPage {
    id: i32,
    tab: Tab,
    overview: Load<Overview>,
    details: Load<TournamentDetails>,
    editor: Editor,
}

impl AdminTournamentPage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        Self {
            id,
            tab: Tab::Participants,
            overview: Load::new(cx.api.get(OVERVIEW)),
            details: Load::new(cx.api.get(&path(id))),
            editor: Editor::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if !cx.user.admin {
            return widgets::error(ui, "Only admins can see this page.");
        }
        self.overview.poll(cx.api);
        self.details.poll(cx.api);
        let mut changed = None;
        widgets::loaded(ui, &self.overview, |ui, all| {
            let Some(t) = all.tournaments.iter().find(|t| t.id == self.id) else {
                return widgets::error(ui, "There is no such tournament.");
            };
            ui.heading(&t.name);
            if let Some(main) = t
                .parent_id
                .and_then(|p| all.tournaments.iter().find(|t| t.id == p))
            {
                widgets::muted(ui, &format!("Part of {}", main.name));
            }
            let divisions: Vec<_> = t.divisions.iter().map(|d| d.label()).collect();
            widgets::muted(
                ui,
                &format!(
                    "Owner {} · {} · {}",
                    all.username(t.owner_id),
                    crate::roster_fields::describe(
                        t.max_picks_per_user,
                        t.bench_size,
                        t.shared_slots,
                        t.divisions.len()
                    ),
                    divisions.join(" and ")
                ),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.add(widgets::primary_button("Settings")).clicked() {
                    self.editor.open(Dialog::Tournament(t.clone()));
                }
                if ui.button("Points").clicked() {
                    *cx.go = Some(Route::Points(t.id));
                }
                if ui.button("Open as a player").clicked() {
                    *cx.go = Some(Route::Tournament(t.id));
                }
                if ui.button("Delete").clicked() {
                    self.editor.open(Dialog::delete_tournament(t));
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (tab, name) in [
                    (Tab::Participants, "Participants"),
                    (Tab::Picks, "Picks"),
                    (Tab::Results, "Results"),
                ] {
                    ui.selectable_value(&mut self.tab, tab, name);
                }
            });
            let editor = &mut self.editor;
            widgets::loaded(ui, &self.details, |ui, details| match self.tab {
                Tab::Participants => participants(ui, all, t, details, editor),
                Tab::Picks => picks(ui, cx.api, all, t, details, editor),
                Tab::Results => results(ui, cx.api, all, t, details, editor),
            });
            changed = self.editor.show(ui.ctx(), cx, all);
        });
        if let Some(change) = changed {
            if change == Change::delete(path(self.id)) {
                *cx.go = Some(Route::Admin);
                return;
            }
            self.reload(cx.api);
        }
    }

    pub fn reload(&mut self, api: &Api) {
        self.overview.reload(api.get(OVERVIEW));
        self.details.reload(api.get(&path(self.id)));
    }
}

fn path(id: i32) -> String {
    format!("/admin/tournament/{id}")
}

fn participants(
    ui: &mut Ui,
    all: &Overview,
    t: &AdminTournament,
    d: &TournamentDetails,
    editor: &mut Editor,
) {
    if t.parent_id.is_some() {
        widgets::muted(
            ui,
            "Participants are the same as in the main tournament. Change them there.",
        );
    } else if ui.button("Add participant").clicked() {
        editor.open(Dialog::Member {
            tournament: t.id,
            user: None,
            adding: true,
            status: InvitationStatus::Accepted,
        });
    }
    let mut members: Vec<_> = d.members.iter().collect();
    members.sort_by_key(|m| std::cmp::Reverse(m.score));
    for m in members {
        let mut under = m.status.label().to_owned();
        if m.user_id == t.owner_id {
            under += " · Owner";
        }
        let score = RichText::new(m.score.to_string()).size(18.0).color(theme::ACCENT);
        if widgets::row(ui, all.username(m.user_id), &under, Some(score)).clicked() {
            editor.open(Dialog::Member {
                tournament: t.id,
                user: Some(m.user_id),
                adding: false,
                status: m.status,
            });
        }
    }
}

fn picks(
    ui: &mut Ui,
    api: &Api,
    all: &Overview,
    t: &AdminTournament,
    d: &TournamentDetails,
    editor: &mut Editor,
) {
    let members: Vec<i32> = d.members.iter().map(|m| m.user_id).collect();
    let mut open = |user, division, slot, number, id| {
        editor.open(Dialog::Pick {
            tournament: t.clone(),
            members: members.clone(),
            user,
            division,
            slot,
            number,
            id,
        });
    };
    if ui.button("Set pick").clicked() {
        let division = t.divisions.first().copied().unwrap_or(Division::Mpo);
        open(None, division, 1, String::new(), None);
    }
    for m in &d.members {
        widgets::section(ui, all.username(m.user_id));
        let mut own: Vec<_> = d.picks.iter().filter(|p| p.user_id == m.user_id).collect();
        own.sort_by_key(|p| ((!t.shared_slots).then_some(p.division.label()), p.slot));
        if own.is_empty() {
            widgets::muted(ui, "No picks yet.");
        }
        for p in own {
            let mut under = format!("{} slot {} · PDGA #{}", p.division.label(), p.slot, p.pdga_number);
            if p.benched {
                under += " · Bench";
            }
            if widgets::player_row(ui, api, p.pdga_number, &p.name, &under, None).clicked() {
                open(
                    Some(p.user_id),
                    p.division,
                    p.slot,
                    p.pdga_number.to_string(),
                    Some(p.id),
                );
            }
        }
    }
}

fn results(
    ui: &mut Ui,
    api: &Api,
    all: &Overview,
    t: &AdminTournament,
    d: &TournamentDetails,
    editor: &mut Editor,
) {
    if ui.button("Add competition").clicked() {
        editor.open(Dialog::AddCompetition {
            tournament: t.id,
            added: t.competitions.clone(),
            picker: Default::default(),
        });
    }
    let members: Vec<i32> = d.members.iter().map(|m| m.user_id).collect();
    // Newest first, as in the overview.
    for c in all.competitions.iter().filter(|c| t.competitions.contains(&c.id)) {
        widgets::section(ui, &c.name);
        widgets::muted(ui, &describe(c));
        ui.push_id(c.id, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Set points").clicked() {
                    editor.open(Dialog::Score {
                        tournament: t.id,
                        competition: c.id,
                        members: members.clone(),
                        user: None,
                        number: String::new(),
                        score: 0,
                        old: None,
                    });
                }
                if is_placeholder(c.id) {
                    if ui.button("Connect to PDGA").clicked() {
                        editor.open(Dialog::AddCompetition {
                            tournament: t.id,
                            added: t.competitions.clone(),
                            picker: EventPicker::connect(c.id, &c.name, c.level, c.start_date),
                        });
                    }
                } else if ui.button("Recalculate").clicked() {
                    editor.open(Dialog::recalculate(t.id, c));
                }
                if ui.button("Edit").clicked() {
                    editor.open(Dialog::competition(c));
                }
                if ui.button("Remove").clicked() {
                    editor.open(Dialog::remove_competition(t.id, c));
                }
            });
        });
        let mut any = false;
        for s in d.scores.iter().filter(|s| s.competition_id == c.id) {
            any = true;
            let mut under = format!("{} · PDGA #{}", all.username(s.user_id), s.pdga_number);
            if s.manual {
                under += " · Set by hand";
            }
            let score = RichText::new(s.score.to_string()).size(18.0).color(theme::ACCENT);
            if widgets::player_row(ui, api, s.pdga_number, &s.name, &under, Some(score)).clicked() {
                editor.open(Dialog::Score {
                    tournament: t.id,
                    competition: c.id,
                    members: members.clone(),
                    user: Some(s.user_id),
                    number: s.pdga_number.to_string(),
                    score: s.score,
                    old: Some((s.id, s.manual)),
                });
            }
        }
        if !any {
            widgets::muted(ui, "No points yet.");
        }
    }
}
