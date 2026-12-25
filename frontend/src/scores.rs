//! What every participant's players scored in one competition.

use crate::api::Load;
use crate::live::{self, Ticker};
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
}

impl ScoresPage {
    pub fn new(cx: &Cx, tournament: i32, competition: i32) -> Self {
        let base = format!("/fantasy-tournament/{tournament}");
        Self {
            tournament,
            live: Ticker::new(cx.api, tournament),
            competition,
            scores: Load::new(cx.api.get(&format!("{base}/competition/{competition}/scores"))),
            competitions: Load::new(cx.api.get(&format!("{base}/competitions"))),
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
                    ui.add(
                        egui::Hyperlink::from_label_and_url("Open on pdga.com", page).open_in_new_tab(true),
                    );
                }
            }
            None => {
                ui.heading(format!("Competition {}", self.competition));
            }
        }
        let live = self.live.on(self.competition);
        if let Some(live) = live {
            live::explain(ui, live);
        }
        widgets::loaded(ui, &self.scores, |ui, list| {
            let mut list: Vec<_> = list.iter().collect();
            list.sort_by_key(|u| std::cmp::Reverse(u.competition_scores.total_score));
            for u in &list {
                egui::Frame::new()
                    .fill(theme::CARD)
                    .corner_radius(8)
                    .inner_margin(14)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let total = u.competition_scores.total_score;
                        line(
                            ui,
                            RichText::new(&u.user.username).strong(),
                            RichText::new(total.to_string()).size(18.0).color(theme::ACCENT),
                            live.and_then(|l| {
                                live::change(l, |c| {
                                    c.competition_id == self.competition && c.user_id == u.user.id
                                })
                            }),
                        );
                        if u.competition_scores.scores.is_empty() {
                            widgets::muted(ui, "No scores yet");
                        }
                        for s in &u.competition_scores.scores {
                            line(
                                ui,
                                if s.placement == 0 {
                                    // Set by an admin for a player without results
                                    RichText::new(&s.player.name)
                                } else {
                                    RichText::new(format!("#{}  {}", s.placement, s.player.name))
                                },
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
                live::latest(ui, live, Some(self.competition), &names);
            }
        });
    }
}

/// Text to the left, and to the right a number after how it has changed.
fn line(ui: &mut Ui, left: RichText, right: RichText, change: Option<RichText>) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(right);
            if let Some(change) = change {
                ui.label(change);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(left).truncate());
            });
        });
    });
}
