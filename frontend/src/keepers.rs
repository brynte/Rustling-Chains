//! Choosing which players to keep when the season ends.

use crate::api::{Load, Submit};
use crate::formats::Keepers;
use crate::rosters::{name, path};
use crate::theme;
use crate::types::Picks;
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};

pub struct KeepersPanel {
    tournament: i32,
    keepers: Load<Keepers>,
    roster: Load<Picks>,
    submit: Submit,
}

impl KeepersPanel {
    pub fn new(cx: &Cx, tournament: i32) -> Self {
        Self {
            tournament,
            keepers: Load::new(cx.api.get(&url(tournament))),
            roster: Load::new(cx.api.get(&path(tournament, cx.me))),
            submit: Submit::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.keepers.poll(cx.api);
        self.roster.poll(cx.api);
        if self.submit.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Saved");
            self.keepers.update(cx.api.get(&url(self.tournament)));
        }
        let (Some(k), Some(roster)) = (self.keepers.ok(), self.roster.ok()) else {
            return;
        };
        let Some(rules) = &k.rules else { return };
        let mut players = k.players.clone();
        widgets::card(ui, |ui| {
            ui.label(
                RichText::new(format!(
                    "Kept for next season: {} of {}",
                    players.len(),
                    rules.count
                ))
                .strong()
                .color(theme::accent()),
            );
            if k.settled {
                return widgets::muted(
                    ui,
                    "They are decided, and will be yours when the next draft starts.",
                );
            }
            for p in &roster.picks {
                let number = p.pdga_number;
                let mut keep = players.contains(&number);
                let mut text = name(p);
                if let Some(round) = k.rounds.get(&number).filter(|_| rules.cost_round) {
                    text += &format!(" · costs your pick in round {round}");
                }
                let can = !self.submit.busy() && (keep || players.len() < rules.count as usize);
                if ui
                    .add_enabled(can, egui::Checkbox::new(&mut keep, text))
                    .changed()
                {
                    players.retain(|n| *n != number);
                    if keep {
                        players.push(number);
                    }
                }
            }
            widgets::muted(ui, "You can change them until the owner ends the season.");
            if let Some(e) = &self.submit.error {
                widgets::error(ui, e);
            }
        });
        if players != k.players {
            self.submit
                .start(cx.api.post(&url(self.tournament), Some(&players)));
        }
    }
}

fn url(id: i32) -> String {
    format!("/fantasy-tournament/{id}/keepers")
}
