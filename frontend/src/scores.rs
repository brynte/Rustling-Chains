//! What every participant's players scored in one competition.

use crate::api::Load;
use crate::theme;
use crate::types::{Competition, UserScores};
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};

pub struct ScoresPage {
    competition: i32,
    scores: Load<Vec<UserScores>>,
    competitions: Load<Vec<Competition>>,
}

impl ScoresPage {
    pub fn new(cx: &Cx, tournament: i32, competition: i32) -> Self {
        let base = format!("/fantasy-tournament/{tournament}");
        Self {
            competition,
            scores: Load::new(cx.api.get(&format!("{base}/competition/{competition}/scores"))),
            competitions: Load::new(cx.api.get(&format!("{base}/competitions"))),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.scores.poll(cx.api);
        self.competitions.poll(cx.api);
        let known = self
            .competitions
            .ok()
            .and_then(|l| l.iter().find(|c| c.competition_id == self.competition));
        match known {
            Some(c) => {
                ui.heading(&c.name);
                widgets::muted(ui, &format!("{} · {}", c.start_date, c.level.label()));
            }
            None => {
                ui.heading(format!("Competition {}", self.competition));
            }
        }
        widgets::loaded(ui, &self.scores, |ui, list| {
            let mut list: Vec<_> = list.iter().collect();
            list.sort_by_key(|u| std::cmp::Reverse(u.competition_scores.total_score));
            for u in list {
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
                            );
                        }
                    });
            }
        });
    }
}

/// Text to the left and a number to the right.
fn line(ui: &mut Ui, left: RichText, right: RichText) {
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(right);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(left).truncate());
            });
        });
    });
}
