//! Other ways to see who is best: the total of a tournament and its
//! sub-tournaments, matches between two, and the guillotine.

use crate::api::Load;
use crate::formats::{Guillotine, Matches, Round, Total};
use crate::route::Route;
use crate::theme;
use crate::widgets::{self, Cx};
use chrono::Local;
use egui::{RichText, Ui};

pub enum FormatPage {
    Total(Load<Total>),
    Matches(Load<Matches>),
    Guillotine(Load<Guillotine>),
}

impl FormatPage {
    pub fn total(cx: &Cx, id: i32) -> Self {
        Self::Total(Load::new(cx.api.get(&format!("/fantasy-tournament/{id}/total"))))
    }

    pub fn matches(cx: &Cx, id: i32) -> Self {
        Self::Matches(Load::new(
            cx.api.get(&format!("/fantasy-tournament/{id}/matches")),
        ))
    }

    pub fn guillotine(cx: &Cx, id: i32) -> Self {
        Self::Guillotine(Load::new(
            cx.api.get(&format!("/fantasy-tournament/{id}/guillotine")),
        ))
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        match self {
            Self::Total(l) => {
                l.poll(cx.api);
                ui.heading("Total standings");
                widgets::loaded(ui, l, |ui, t| total(ui, cx, t));
            }
            Self::Matches(l) => {
                l.poll(cx.api);
                ui.heading("Head to head");
                widgets::loaded(ui, l, |ui, m| matches(ui, cx, m));
            }
            Self::Guillotine(l) => {
                l.poll(cx.api);
                ui.heading("Guillotine");
                widgets::loaded(ui, l, |ui, g| guillotine(ui, cx, g));
            }
        }
    }
}

fn name(cx: &Cx, id: i32, name: &str) -> RichText {
    let text = RichText::new(name);
    if id == cx.me {
        text.strong()
    } else {
        text
    }
}

fn total(ui: &mut Ui, cx: &mut Cx, t: &Total) {
    widgets::muted(
        ui,
        "The main tournament and its sub-tournaments together. The owner chooses under Rules in each of \
         them how much its points are worth here.",
    );
    ui.horizontal_wrapped(|ui| {
        for p in &t.parts {
            if ui.button(format!("{} · {} %", p.name, p.weight)).clicked() {
                *cx.go = Some(Route::Tournament(p.id));
            }
        }
    });
    for r in &t.rows {
        let place = 1 + t.rows.iter().filter(|o| o.total > r.total).count();
        widgets::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(name(cx, r.user.id, &format!("{place}. {}", r.user.username)).size(16.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(r.total.to_string())
                            .size(18.0)
                            .color(theme::accent()),
                    );
                });
            });
            let parts: Vec<String> = t
                .parts
                .iter()
                .zip(&r.scores)
                .map(|(p, s)| format!("{} {s}", p.name))
                .collect();
            widgets::muted(ui, &parts.join(" · "));
        });
    }
}

fn matches(ui: &mut Ui, cx: &Cx, m: &Matches) {
    if !m.on {
        return widgets::muted(
            ui,
            "The tournament does not have matches. The owner chooses that under Rules.",
        );
    }
    widgets::muted(
        ui,
        if m.median {
            "In each competition you meet one of the others. You win by having more points than your \
             opponent, and get another win for being in the better half."
        } else {
            "In each competition you meet one of the others, and win by having more points."
        },
    );
    widgets::section(ui, "Standings");
    egui::Grid::new("table").spacing([18.0, 8.0]).show(ui, |ui| {
        for head in ["", "Wins", "Draws", "Losses", "Points"] {
            ui.label(RichText::new(head).small().color(theme::muted()));
        }
        ui.end_row();
        for (i, r) in m.table.iter().enumerate() {
            ui.label(name(cx, r.user.id, &format!("{}. {}", i + 1, r.user.name)));
            for n in [r.wins, r.draws, r.losses] {
                ui.label(n.to_string());
            }
            ui.label(RichText::new(r.score.to_string()).color(theme::accent()));
            ui.end_row();
        }
    });
    // The next one first, or the one that is on
    for r in m.rounds.iter().rev() {
        round(ui, cx, r);
    }
    if m.rounds.is_empty() {
        widgets::muted(ui, "No competitions yet.");
    }
}

fn round(ui: &mut Ui, cx: &Cx, r: &Round) {
    widgets::section(ui, &r.competition);
    widgets::muted(
        ui,
        match (r.started, r.over) {
            (_, true) => "Over",
            (true, _) => "Going on now",
            _ => "Next",
        },
    );
    for sides in &r.matches {
        widgets::card(ui, |ui| {
            let best = sides.iter().filter_map(|s| s.score).max();
            for s in sides {
                ui.horizontal(|ui| {
                    ui.label(name(cx, s.user.id, &s.user.name));
                    if let Some(score) = s.score {
                        let mut text = RichText::new(score.to_string()).color(theme::accent());
                        if Some(score) == best && sides.len() > 1 {
                            text = text.strong();
                        }
                        ui.label(text);
                    }
                    if r.median.zip(s.score).is_some_and(|(m, s)| s as f32 > m) {
                        widgets::muted(ui, "Better half");
                    }
                });
            }
            if sides.len() == 1 {
                widgets::muted(ui, "Has no opponent this time.");
            }
        });
    }
}

fn guillotine(ui: &mut Ui, cx: &Cx, g: &Guillotine) {
    if !g.on {
        widgets::muted(
            ui,
            "The tournament does not have a guillotine. The owner chooses that under Rules.",
        );
    } else {
        widgets::muted(
            ui,
            "After each competition, the one with the fewest points in it is out, and those players become \
             free. The last one left wins.",
        );
        widgets::section(ui, &format!("Still in ({})", g.left.len()));
        for u in &g.left {
            ui.label(name(cx, u.id, &u.name));
        }
    }
    if !g.out.is_empty() {
        widgets::section(ui, "Out");
    }
    for o in &g.out {
        ui.horizontal_wrapped(|ui| {
            ui.label(name(cx, o.user.id, &o.user.name));
            let day = o.at.with_timezone(&Local).format("%-d %B");
            widgets::muted(ui, &format!("after {} · {day}", o.competition));
        });
    }
}
