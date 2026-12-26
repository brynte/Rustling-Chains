//! The side games, where everyone chooses before each competition, beside the
//! rosters or instead of them.

use crate::api::{Load, Submit};
use crate::formats::{Choice, Chosen, Entry, Game, SideCompetition, Sides};
use crate::league::Named;
use crate::theme;
use crate::types::Division;
use crate::widgets::{self, Cx};
use egui::{DragValue, RichText, Ui};
use serde_json::json;
use std::collections::HashMap;

/// As it is being chosen: one player for each division or group.
#[derive(Clone, Debug, Default, PartialEq)]
struct Draft {
    players: Vec<Option<Chosen>>,
    score: Option<i32>,
}

pub struct SidesPage {
    id: i32,
    sides: Load<Sides>,
    drafts: HashMap<(i32, Game), Draft>,
    search: String,
    submit: Submit,
}

impl SidesPage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        Self {
            id,
            sides: Load::new(cx.api.get(&path(id))),
            drafts: HashMap::new(),
            search: String::new(),
            submit: Submit::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.sides.poll(cx.api);
        if self.submit.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Saved");
            self.sides.reload(cx.api.get(&path(self.id)));
        }
        ui.heading("Side games");
        let Some(s) = self.sides.ok() else {
            return widgets::loaded(ui, &self.sides, |_, _| {});
        };
        let games: Vec<Game> = s.tables.iter().map(|t| t.game).collect();
        if games.is_empty() {
            return widgets::muted(
                ui,
                "The tournament has no side games. The owner chooses them under Rules.",
            );
        }
        for &g in &games {
            ui.label(RichText::new(g.label()).strong());
            widgets::muted(ui, &explained(s, g));
        }
        if let Some(e) = &self.submit.error {
            widgets::error(ui, e);
        }
        let open: Vec<_> = s.competitions.iter().filter(|c| c.open).collect();
        if open.is_empty() {
            widgets::muted(ui, "There is no coming competition to choose for.");
        }
        let mut send = None;
        for c in open {
            widgets::section(ui, &format!("{} · {}", c.name, c.start_date.format("%-d %B")));
            for &game in &games {
                let saved = c.entries.iter().find(|e| e.game == game && e.user.id == cx.me);
                let start = start(s, c, game, saved);
                let draft = self.drafts.entry((c.id, game)).or_insert_with(|| start.clone());
                widgets::card(ui, |ui| {
                    ui.push_id((c.id, game), |ui| {
                        ui.label(RichText::new(game.label()).strong().color(theme::accent()));
                        choose(ui, s, c, game, draft, &mut self.search);
                        let players: Option<Vec<Chosen>> = draft.players.iter().copied().collect();
                        let ready = players.is_some() && !self.submit.busy();
                        let changed = *draft != start || saved.is_none();
                        ui.horizontal_wrapped(|ui| {
                            let save = widgets::primary_button("Save");
                            if ui.add_enabled(ready && changed, save).clicked() {
                                send = players.map(|players| {
                                    let choice = Choice {
                                        players,
                                        score: draft.score,
                                    };
                                    json!({"competition_id": c.id, "game": game, "choice": choice})
                                });
                            }
                            if saved.is_some() && !changed {
                                widgets::muted(ui, "Saved. You can change it until the competition starts.");
                            }
                        });
                    });
                });
            }
        }
        for t in &s.tables {
            widgets::section(ui, &format!("Standings · {}", t.game.label()));
            for r in &t.rows {
                let place = 1 + t.rows.iter().filter(|o| o.score > r.score).count();
                ui.horizontal(|ui| {
                    ui.label(format!("{place}. {}", r.user.name));
                    ui.label(RichText::new(r.score.to_string()).color(theme::accent()));
                });
            }
        }
        for c in s.competitions.iter().rev().filter(|c| !c.open) {
            widgets::section(ui, &c.name);
            widgets::muted(ui, if c.over { "Over" } else { "Going on now" });
            if c.entries.is_empty() {
                widgets::muted(ui, "Nobody chose anything.");
            }
            for e in &c.entries {
                made(ui, s, e);
            }
        }
        if let Some(body) = send {
            self.submit.start(cx.api.post(&path(self.id), Some(&body)));
        }
    }
}

fn path(id: i32) -> String {
    format!("/fantasy-tournament/{id}/sides")
}

fn explained(s: &Sides, game: Game) -> String {
    match game {
        Game::OneAndDone => "Choose one player for each competition, who gives you points as in a roster. \
                             You cannot choose the same player again this season."
            .to_owned(),
        Game::Tips => match &s.tips {
            Some(t) => format!(
                "Guess who wins each division: {} points for each that is right. Whoever is closest to the \
                 winning score gets {}.{}",
                t.winner,
                t.closest,
                if t.in_standings {
                    " The points are added to the tournament's standings."
                } else {
                    ""
                }
            ),
            None => String::new(),
        },
        Game::Groups => match &s.groups {
            Some(g) => format!(
                "Choose one player from each group. Your best {} of {} count, and several of you can have \
                 the same player.",
                g.counting, g.groups
            ),
            None => String::new(),
        },
    }
}

/// What was saved, in the order that it is chosen in.
fn start(s: &Sides, c: &SideCompetition, game: Game, saved: Option<&Entry>) -> Draft {
    let had = saved.map_or(&[][..], |e| &e.choice.players);
    let players = match game {
        Game::OneAndDone => vec![had.first().copied()],
        Game::Tips => s
            .divisions
            .iter()
            .filter(|d| c.players.iter().any(|p| p.division == **d))
            .map(|d| had.iter().copied().find(|p| p.division == *d))
            .collect(),
        Game::Groups => c
            .groups
            .iter()
            .filter(|g| !g.is_empty())
            .map(|g| had.iter().copied().find(|p| g.contains(p)))
            .collect(),
    };
    Draft {
        players,
        score: saved.and_then(|e| e.choice.score),
    }
}

fn choose(ui: &mut Ui, s: &Sides, c: &SideCompetition, game: Game, draft: &mut Draft, search: &mut String) {
    let of = |d: Division| -> Vec<Chosen> { c.players.iter().copied().filter(|p| p.division == d).collect() };
    match game {
        Game::OneAndDone => {
            let now = draft.players.first().copied().flatten();
            // Those of other competitions
            let left: Vec<Chosen> = c
                .players
                .iter()
                .copied()
                .filter(|p| Some(*p) == now || !s.used.contains(&p.player))
                .collect();
            if let Some(slot) = draft.players.first_mut() {
                player(ui, s, "Player", slot, &left, search);
            }
        }
        Game::Tips => {
            let divisions: Vec<Division> = s
                .divisions
                .iter()
                .copied()
                .filter(|d| !of(*d).is_empty())
                .collect();
            for (slot, d) in draft.players.iter_mut().zip(&divisions) {
                player(ui, s, &format!("{} winner", d.label()), slot, &of(*d), search);
            }
            if let Some(d) = divisions.first() {
                let mut has = draft.score.is_some();
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .checkbox(&mut has, format!("Winning score in {}", d.label()))
                        .changed()
                    {
                        draft.score = has.then_some(-25);
                    }
                    if let Some(score) = &mut draft.score {
                        ui.add(DragValue::new(score).range(-150..=150));
                        widgets::muted(ui, "Over or under par, such as -32");
                    }
                });
            }
        }
        Game::Groups => {
            let groups = c.groups.iter().filter(|g| !g.is_empty());
            for (i, (slot, g)) in draft.players.iter_mut().zip(groups).enumerate() {
                player(ui, s, &format!("Group {}", i + 1), slot, g, search);
            }
        }
    }
    if c.players.is_empty() {
        widgets::muted(ui, "It is not known yet who can be chosen.");
    }
}

fn called(s: &Sides, p: &Chosen) -> String {
    let name = s.names.get(&p.player).map_or("?", |n| n.as_str());
    format!("{name} · {}", p.division.label())
}

fn player(
    ui: &mut Ui,
    s: &Sides,
    label: &str,
    slot: &mut Option<Chosen>,
    all: &[Chosen],
    search: &mut String,
) {
    ui.horizontal(|ui| {
        ui.label(label);
        // A phone has no room for more
        let width = (ui.available_width() - 12.0).min(260.0);
        egui::ComboBox::from_id_salt(label)
            .selected_text(slot.map_or("Choose…".to_owned(), |p| called(s, &p)))
            .width(width)
            .height(320.0)
            .truncate()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show_ui(ui, |ui| {
                ui.add(widgets::field(search).hint_text("Search").desired_width(230.0));
                let words = search.to_lowercase();
                let fits = |name: &str| words.split_whitespace().all(|w| name.contains(w));
                for p in all {
                    let name = called(s, p);
                    if fits(&name.to_lowercase()) && ui.selectable_label(*slot == Some(*p), name).clicked() {
                        *slot = Some(*p);
                        search.clear();
                        ui.close();
                    }
                }
            });
    });
}

fn made(ui: &mut Ui, s: &Sides, e: &Entry) {
    let Named { name, .. } = &e.user;
    let mut players: Vec<String> = e.choice.players.iter().map(|p| called(s, p)).collect();
    if let Some(score) = e.choice.score {
        players.push(format!("{score:+}"));
    }
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).strong());
            widgets::muted(ui, e.game.label());
            if let Some(score) = e.score {
                ui.label(RichText::new(score.to_string()).color(theme::accent()));
            }
        });
        ui.label(players.join(", "));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_with_what_was_saved() {
        let s: Sides = serde_json::from_value(json!({
            "one_and_done": true, "tips": null, "groups": null, "divisions": ["MPO", "FPO"],
            "used": [], "tables": [], "names": {"7": "A B"},
            "competitions": [{
                "id": 1, "name": "X", "start_date": "2027-01-01", "open": true, "over": false,
                "players": [{"player": 7, "division": "MPO"}, {"player": 9, "division": "FPO"}],
                "groups": [[{"player": 7, "division": "MPO"}], [], [{"player": 9, "division": "FPO"}]],
                "entries": [{"user": {"id": 1, "name": "a"}, "game": "Tips", "score": null,
                    "choice": {"players": [{"player": 9, "division": "FPO"}], "score": -30}}]
            }]
        }))
        .unwrap();
        let c = &s.competitions[0];
        let tips = start(&s, c, Game::Tips, c.entries.first());
        assert_eq!(tips.players[0], None);
        assert_eq!(tips.players[1].map(|p| p.player), Some(9));
        assert_eq!(tips.score, Some(-30));
        // An empty group is not chosen from
        assert_eq!(start(&s, c, Game::Groups, None).players.len(), 2);
        assert_eq!(called(&s, &c.players[0]), "A B · MPO");
    }
}
