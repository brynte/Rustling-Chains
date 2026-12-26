//! Captains, jokers, bids and trades: what a tournament has of them. Everyone
//! can look, and the owner can change them.

use crate::api::{Load, Submit};
use crate::league::{BidRules, GroupRules, HardCourse, KeeperRules, MatchRules, Rules, TipRules, DAYS};
use crate::types::Tournament;
use crate::widgets::{self, Cx};
use egui::{DragValue, Ui};

pub struct RulesPage {
    id: i32,
    tournament: Load<Tournament>,
    saved: Load<Rules>,
    /// As it is being edited.
    draft: Option<Rules>,
    submit: Submit,
}

impl RulesPage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        Self {
            id,
            tournament: Load::new(cx.api.get(&format!("/fantasy-tournament/{id}"))),
            saved: Load::new(cx.api.get(&path(id))),
            draft: None,
            submit: Submit::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.tournament.poll(cx.api);
        if self.saved.poll(cx.api) {
            self.draft = self.saved.ok().cloned();
        }
        if self.submit.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Rules saved");
            self.saved.reload(cx.api.get(&path(self.id)));
        }
        let editable = self.tournament.ok().is_some_and(|t| cx.controls(t.owner_id));
        widgets::loaded(ui, &self.tournament, |ui, t| {
            ui.heading(format!("Rules in {}", t.name));
        });
        let (Some(draft), Some(saved)) = (&mut self.draft, self.saved.ok()) else {
            return widgets::loaded(ui, &self.saved, |_, _| {});
        };
        if !editable {
            widgets::muted(ui, "The owner of the tournament chooses these.");
        }
        ui.add_enabled_ui(editable && !self.submit.busy(), |ui| edit(ui, draft));
        if !editable {
            return;
        }
        ui.add_space(10.0);
        if let Some(e) = &self.submit.error {
            widgets::error(ui, e);
        }
        ui.horizontal(|ui| {
            let can = draft != saved && !self.submit.busy();
            if ui.add_enabled(can, widgets::primary_button("Save")).clicked() {
                self.submit.start(cx.api.post(&path(self.id), Some(&*draft)));
            }
            if ui.add_enabled(can, egui::Button::new("Undo changes")).clicked() {
                draft.clone_from(saved);
            }
        });
        widgets::muted(ui, "Competitions that have been played keep their points.");
    }
}

fn path(id: i32) -> String {
    format!("/fantasy-tournament/{id}/rules")
}

/// A box to tick, which gives the value a start.
fn on<T>(ui: &mut Ui, value: &mut Option<T>, text: &str, start: impl FnOnce() -> T) {
    let mut has = value.is_some();
    if ui.checkbox(&mut has, text).changed() {
        *value = has.then(start);
    }
}

fn edit(ui: &mut Ui, r: &mut Rules) {
    widgets::section(ui, "Captain");
    on(ui, &mut r.captain, "Everyone chooses a captain", || 200);
    if let Some(percent) = &mut r.captain {
        ui.horizontal(|ui| {
            ui.label("The captain's points are multiplied by");
            let mut times = f64::from(*percent) / 100.0;
            let drag = DragValue::new(&mut times)
                .range(1.0..=10.0)
                .speed(0.05)
                .max_decimals(2);
            if ui.add(drag).changed() {
                *percent = (times * 100.0).round() as i32;
            }
        });
    }
    widgets::muted(
        ui,
        "The captain is chosen on the page with one's picks, before each competition.",
    );

    widgets::section(ui, "Jokers");
    widgets::muted(
        ui,
        "How many times each participant can play them in a season. At most one in each competition.",
    );
    egui::Grid::new("jokers").spacing([12.0, 8.0]).show(ui, |ui| {
        ui.label("Triple captain");
        ui.add_enabled(
            r.captain.is_some(),
            DragValue::new(&mut r.triple_captains).range(0..=20),
        );
        widgets::muted(ui, "Captain ×3");
        ui.end_row();
        ui.label("Bench boost");
        ui.add(DragValue::new(&mut r.bench_boosts).range(0..=20));
        widgets::muted(ui, "The bench counts too");
        ui.end_row();
    });
    if r.captain.is_none() {
        r.triple_captains = 0;
    }

    widgets::section(ui, "Free players");
    let mut bids = r.bids.is_some();
    ui.radio_value(&mut bids, false, "They are picked in trading windows");
    ui.radio_value(&mut bids, true, "They are won by secret bids");
    if bids != r.bids.is_some() {
        r.bids = bids.then_some(BidRules {
            budget: 100,
            weekday: Some(2),
            hour: 20,
        });
    }
    if let Some(b) = &mut r.bids {
        ui.horizontal_wrapped(|ui| {
            ui.label("Each has");
            ui.add(DragValue::new(&mut b.budget).range(1..=1_000_000));
            ui.label("to bid with in a season");
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Bids are decided");
            egui::ComboBox::from_id_salt("weekday")
                .selected_text(b.weekday.map_or("every day", |d| DAYS[d as usize % 7]))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut b.weekday, None, "every day");
                    for (i, day) in DAYS.iter().enumerate() {
                        ui.selectable_value(&mut b.weekday, Some(i as u32), *day);
                    }
                });
            ui.label("at");
            egui::ComboBox::from_id_salt("hour")
                .selected_text(format!("{:02}:00", b.hour))
                .show_ui(ui, |ui| {
                    for hour in 0..24 {
                        ui.selectable_value(&mut b.hour, hour, format!("{hour:02}:00"));
                    }
                });
        });
        widgets::muted(
            ui,
            "Swedish time. While a competition is on they wait until it is over. The highest bid wins, and \
             the last in the standings when bids are equal. There are no trading windows.",
        );
    }

    widgets::section(ui, "Trades");
    ui.checkbox(&mut r.trades, "Participants can trade players with each other");
    widgets::muted(
        ui,
        "One offers a trade and the other accepts or declines. Not while a competition is on.",
    );

    counting(ui, r);
    formats(ui, r);
    side_games(ui, r);

    widgets::section(ui, "When someone cannot play");
    ui.checkbox(
        &mut r.autopilot,
        "Participants can let the computer play for them for a while",
    );
    widgets::muted(
        ui,
        "They choose the days themselves, under Computer players. It is the main tournament's rule that \
         counts, also in the sub-tournaments.",
    );
}

/// How points are counted.
fn counting(ui: &mut Ui, r: &mut Rules) {
    widgets::section(ui, "Which players count");
    ui.radio_value(&mut r.best_ball, false, "The first in the roster who play");
    ui.radio_value(&mut r.best_ball, true, "Those who did best (best ball)");
    widgets::muted(
        ui,
        "With best ball nobody needs to put the roster in order. As many count as otherwise.",
    );

    widgets::section(ui, "Bonus for a difficult course");
    on(
        ui,
        &mut r.hard_course,
        "More points when the course was hard",
        || HardCourse {
            per_throw: 5,
            most: 50,
        },
    );
    if let Some(h) = &mut r.hard_course {
        ui.horizontal_wrapped(|ui| {
            ui.add(DragValue::new(&mut h.per_throw).range(1..=50).suffix(" %"));
            ui.label("more for each throw over par, at most");
            ui.add(DragValue::new(&mut h.most).range(1..=200).suffix(" %"));
        });
        widgets::muted(
            ui,
            "It is what a player rated 1000 would have thrown over par in a round, judged by everyone's \
             results and ratings. An easy course takes nothing away.",
        );
    }

    widgets::section(ui, "Weight in the total standings");
    let mut weight = r.weight.unwrap_or(100);
    ui.horizontal(|ui| {
        ui.label("The points here are worth");
        if ui
            .add(DragValue::new(&mut weight).range(0..=1000).suffix(" %"))
            .changed()
        {
            r.weight = (weight != 100).then_some(weight);
        }
    });
    widgets::muted(
        ui,
        "The total adds a main tournament and its sub-tournaments. Each has a weight of its own.",
    );
}

fn formats(ui: &mut Ui, r: &mut Rules) {
    widgets::section(ui, "Head to head");
    on(
        ui,
        &mut r.matches,
        "Everyone meets one of the others in each competition",
        || MatchRules { median: false },
    );
    if let Some(m) = &mut r.matches {
        ui.checkbox(&mut m.median, "Also a win for being in the better half");
    }
    widgets::muted(
        ui,
        "Wins and losses have standings of their own, beside the usual ones.",
    );

    widgets::section(ui, "Guillotine");
    ui.checkbox(
        &mut r.guillotine,
        "The one with the fewest points is out after each competition",
    );
    widgets::muted(
        ui,
        "The players of whoever is out become free. It counts from the next competition, and best with six \
         participants or more.",
    );

    widgets::section(ui, "Players kept to the next season");
    on(ui, &mut r.keepers, "Everyone can keep some players", || {
        KeeperRules {
            count: 2,
            cost_round: true,
        }
    });
    if let Some(k) = &mut r.keepers {
        ui.horizontal(|ui| {
            ui.label("At most");
            ui.add(DragValue::new(&mut k.count).range(1..=50));
            ui.label("each");
        });
        ui.checkbox(
            &mut k.cost_round,
            "A kept player costs the pick in the round where they were drafted",
        );
        widgets::muted(
            ui,
            "They are chosen on the page with one's picks, before the season ends, and are there when the \
             next draft starts.",
        );
    }
}

fn side_games(ui: &mut Ui, r: &mut Rules) {
    widgets::section(ui, "Side games");
    widgets::muted(
        ui,
        "Everyone chooses before each competition. They need no draft and no roster.",
    );
    ui.checkbox(
        &mut r.one_and_done,
        "One and done: one player for each competition, never the same twice in a season",
    );
    on(
        ui,
        &mut r.tips,
        "Predictions: guess the winners and the winning score",
        || TipRules {
            winner: 20,
            closest: 10,
            in_standings: false,
        },
    );
    if let Some(t) = &mut r.tips {
        ui.horizontal_wrapped(|ui| {
            ui.label("Points for each right winner");
            ui.add(DragValue::new(&mut t.winner).range(0..=1000));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Points for being closest to the winning score");
            ui.add(DragValue::new(&mut t.closest).range(0..=1000));
        });
        ui.checkbox(&mut t.in_standings, "Add them to the tournament's standings");
    }
    on(
        ui,
        &mut r.groups,
        "Rating groups: one player from each group",
        || GroupRules {
            groups: 6,
            counting: 4,
        },
    );
    if let Some(g) = &mut r.groups {
        ui.horizontal_wrapped(|ui| {
            ui.add(DragValue::new(&mut g.groups).range(2..=10));
            ui.label("groups, where the best");
            g.counting = g.counting.min(g.groups);
            ui.add(DragValue::new(&mut g.counting).range(1..=g.groups));
            ui.label("players count");
        });
    }
}
