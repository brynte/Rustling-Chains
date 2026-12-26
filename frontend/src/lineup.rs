//! Choosing the captain and a joker for the next competition.

use crate::api::{Load, Submit};
use crate::league::{times, Joker, Lineup};
use crate::rosters::{name, path};
use crate::theme;
use crate::types::Picks;
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};
use serde_json::json;

pub struct LineupPanel {
    tournament: i32,
    lineup: Load<Lineup>,
    /// In all divisions, unlike what the page around it may show.
    roster: Load<Picks>,
    submit: Submit,
}

impl LineupPanel {
    pub fn new(cx: &Cx, tournament: i32) -> Self {
        Self {
            tournament,
            lineup: Load::new(cx.api.get(&format!("/fantasy-tournament/{tournament}/lineup"))),
            roster: Load::new(cx.api.get(&path(tournament, cx.me))),
            submit: Submit::default(),
        }
    }

    pub fn reload(&mut self, cx: &Cx) {
        let t = self.tournament;
        self.lineup
            .update(cx.api.get(&format!("/fantasy-tournament/{t}/lineup")));
        self.roster.update(cx.api.get(&path(t, cx.me)));
    }

    pub fn captain(&self) -> Option<i32> {
        self.lineup.ok()?.captain
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.lineup.poll(cx.api);
        self.roster.poll(cx.api);
        if self.submit.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Saved");
            self.reload(cx);
        }
        let (Some(l), Some(roster)) = (self.lineup.ok(), self.roster.ok()) else {
            return;
        };
        let jokers = [
            (
                Joker::TripleCaptain,
                l.rules.triple_captains,
                l.triple_captains_left,
            ),
            (Joker::BenchBoost, l.rules.bench_boosts, l.bench_boosts_left),
        ];
        if l.rules.captain.is_none() && jokers.iter().all(|(_, n, _)| *n == 0) {
            return;
        }
        let (mut captain, mut joker) = (l.captain, l.joker);
        widgets::card(ui, |ui| {
            ui.label(
                RichText::new(match &l.locked_for {
                    Some(c) => format!("Locked while {c} is on"),
                    None => "For the next competition".to_owned(),
                })
                .strong()
                .color(theme::accent()),
            );
            ui.add_enabled_ui(l.locked_for.is_none() && !self.submit.busy(), |ui| {
                if let Some(percent) = l.rules.captain {
                    let of = |number: i32| {
                        roster
                            .picks
                            .iter()
                            .find(|p| p.pdga_number == number)
                            .map_or("Someone who has left".to_owned(), name)
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("Captain ({})", times(percent)));
                        egui::ComboBox::from_id_salt("captain")
                            .selected_text(captain.map_or("Nobody".to_owned(), of))
                            .width(200.0)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut captain, None, "Nobody");
                                for p in &roster.picks {
                                    ui.selectable_value(&mut captain, Some(p.pdga_number), name(p));
                                }
                            });
                    });
                }
                if jokers.iter().any(|(_, n, _)| *n > 0) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Joker");
                        ui.selectable_value(&mut joker, None, "None");
                        for (one, all, left) in jokers {
                            if all == 0 {
                                continue;
                            }
                            let text = format!("{} ({left} left)", one.label());
                            let on = joker == Some(one);
                            let button = egui::Button::selectable(on, text);
                            if ui.add_enabled(on || left > 0, button).clicked() {
                                joker = Some(one);
                            }
                        }
                    });
                    widgets::muted(
                        ui,
                        match joker {
                            Some(Joker::TripleCaptain) => "The captain's points are multiplied by three.",
                            Some(Joker::BenchBoost) => "The players on your bench give points too.",
                            None => "A joker is used up when the competition starts.",
                        },
                    );
                }
            });
            if let Some(e) = &self.submit.error {
                widgets::error(ui, e);
            }
        });
        // The triple needs someone to be for
        if captain.is_none() && joker == Some(Joker::TripleCaptain) && l.captain.is_some() {
            joker = None;
        }
        if (captain, joker) != (l.captain, l.joker) {
            let path = format!("/fantasy-tournament/{}/lineup", self.tournament);
            let body = json!({"captain": captain, "joker": joker});
            self.submit.start(cx.api.post(&path, Some(&body)));
        }
    }
}
