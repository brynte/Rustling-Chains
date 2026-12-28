//! What every participant's players scored in one competition.

use crate::api::Load;
use crate::details::Who;
use crate::league::{Joker, Played};
use crate::links;
use crate::live::{self, Ticker};
use crate::route::Route;
use crate::theme;
use crate::types::{Competition, UserScores};
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};

pub struct ScoresPage {
    tournament: i32,
    live: Ticker,
    competition: i32,
    scores: Load<Vec<UserScores>>,
    competitions: Load<Vec<Competition>>,
    lineups: Load<Vec<Played>>,
    /// The points tell how far it has got.
    open: bool,
}

impl ScoresPage {
    pub fn new(cx: &Cx, tournament: i32, competition: i32) -> Self {
        let base = format!("/fantasy-tournament/{tournament}");
        Self {
            tournament,
            live: Ticker::new(cx.api, tournament),
            competition,
            scores: Load::new(cx.api.get(&format!("{base}/competition/{competition}/scores"))),
            competitions: Load::new(cx.api.get(&format!("{base}/competitions?past=true"))),
            lineups: Load::new(cx.api.get(&format!("{base}/competition/{competition}/lineups"))),
            open: !cx.user.results_from_start,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.live.poll(ui.ctx(), cx.api) {
            let (t, c) = (self.tournament, self.competition);
            self.scores.update(
                cx.api
                    .get(&format!("/fantasy-tournament/{t}/competition/{c}/scores")),
            );
        }
        self.scores.poll(cx.api);
        self.competitions.poll(cx.api);
        self.lineups.poll(cx.api);
        let mut go = None;
        let known = self
            .competitions
            .ok()
            .and_then(|l| l.iter().find(|c| c.competition_id == self.competition));
        match known {
            Some(c) => {
                ui.heading(&c.name);
                ui.label(c.dates());
                widgets::muted(ui, c.level.label());
                if let Some(page) = c.page() {
                    links::web(ui, "Open on pdga.com", &page);
                }
            }
            None => {
                ui.heading(format!("Competition {}", self.competition));
            }
        }
        if widgets::row(ui, "Hole by hole", "The results of every player", None).clicked() {
            *cx.go = Some(Route::Board {
                tournament: self.tournament,
                competition: self.competition,
            });
        }
        if known.is_some_and(|c| c.is_hidden(cx.user.results_until)) {
            ui.label("You have paused the results before the week of this competition.");
            return;
        }
        if !self.open {
            widgets::muted(ui, "The points tell how the competition has gone.");
            self.open = ui.button("Show the points").clicked();
            return;
        }
        let live = self.live.on(self.competition);
        if let Some(live) = live {
            live::explain(ui, live);
        } else if self
            .scores
            .ok()
            .is_some_and(|l| l.iter().any(|u| !u.competition_scores.scores.is_empty()))
            && ui.button("Report").clicked()
        {
            go = Some(Route::Report {
                tournament: self.tournament,
                competition: self.competition,
            });
        }
        widgets::loaded(ui, &self.scores, |ui, list| {
            let mut list: Vec<_> = list.iter().collect();
            list.sort_by_key(|u| std::cmp::Reverse(u.competition_scores.total_score));
            for u in &list {
                egui::Frame::new()
                    .fill(theme::card())
                    .corner_radius(8)
                    .inner_margin(14)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let total = u.competition_scores.total_score;
                        let played = self
                            .lineups
                            .ok()
                            .and_then(|l| l.iter().find(|p| p.user_id == u.user.id));
                        line(
                            ui,
                            None,
                            RichText::new(&u.user.username).strong(),
                            RichText::new(total.to_string()).size(18.0).color(theme::accent()),
                            live.and_then(|l| {
                                live::change(l, |c| {
                                    c.competition_id == self.competition && c.user_id == u.user.id
                                })
                            }),
                        );
                        if let Some(joker) = played.and_then(|p| p.joker) {
                            widgets::muted(ui, &format!("Joker: {}", joker.label()));
                        }
                        if u.competition_scores.scores.is_empty() {
                            widgets::muted(ui, "No scores yet");
                        }
                        for s in &u.competition_scores.scores {
                            let mut text = s.player.name.clone();
                            // 0 when set by an admin for a player without results
                            if s.placement > 0 {
                                text = format!("#{}  {text}", s.placement);
                            }
                            if played.is_some_and(|p| p.captain == Some(s.player.id)) {
                                text += match played.and_then(|p| p.joker) {
                                    Some(Joker::TripleCaptain) => " · Captain ×3",
                                    _ => " · Captain",
                                };
                            }
                            line(
                                ui,
                                Some(cx.who(self.tournament, s.player.id, ("score", u.user.id))),
                                RichText::new(text),
                                RichText::new(s.score.to_string()),
                                live.and_then(|l| {
                                    live::change(l, |c| {
                                        c.competition_id == self.competition
                                            && c.user_id == u.user.id
                                            && c.pdga_number == s.player.id
                                    })
                                }),
                            );
                        }
                    });
            }
            if let Some(live) = live {
                let names: Vec<_> = list.iter().map(|u| &u.user).collect();
                live::latest(ui, cx.api, live, Some(self.competition), &names);
            }
        });
        if go.is_some() {
            *cx.go = go;
        }
    }
}

/// Text to the left, after the picture of a disc golfer, and to the right a
/// number after how it has changed.
fn line(ui: &mut Ui, player: Option<Who>, left: RichText, right: RichText, change: Option<RichText>) {
    let mut end = 0.0;
    let line = ui.horizontal(|ui| {
        if let Some(who) = player {
            who.portrait(ui, 32.0);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(right);
            if let Some(change) = change {
                ui.label(change);
            }
            if let Some(who) = player {
                end = who.arrow(ui);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(left).truncate());
            });
        });
    });
    if let Some(who) = player {
        who.show(ui, line.response.rect, end);
    }
}
