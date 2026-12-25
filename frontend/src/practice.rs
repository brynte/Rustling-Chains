//! A draft against the computer, to try the models. Nothing of it is saved.

use crate::api::Load;
use crate::theme;
use crate::types::{Division, DraftModel, DraftPageData, PoolPlayer};
use crate::widgets::{self, Cx};
use egui::{DragValue, RichText, Ui};

const LISTED: usize = 40;
/// Between the computer's picks, in seconds.
const PAUSE: f64 = 0.6;
const MODELS: [DraftModel; 5] = [
    DraftModel::Snake,
    DraftModel::ThirdRoundReversal,
    DraftModel::ThueMorse,
    DraftModel::Linear,
    DraftModel::RandomRounds,
];

/// Enough chance for a game: xorshift.
struct Chance(u64);

impl Chance {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % n.max(1)
    }

    fn shuffled(&mut self, n: usize) -> Vec<usize> {
        let mut all: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            all.swap(i, self.below(i + 1));
        }
        all
    }
}

fn digit_sum(mut number: usize, base: usize) -> usize {
    let mut sum = 0;
    while number > 0 {
        sum += number % base;
        number /= base;
    }
    sum
}

/// Whose turn each pick is, as in the server's `draft_rules.rs`.
fn turns(model: DraftModel, teams: usize, rounds: usize, chance: &mut Chance) -> Vec<usize> {
    let mut all = Vec::new();
    for round in 0..rounds {
        let backwards = match model {
            DraftModel::Snake => round % 2 == 1,
            DraftModel::ThirdRoundReversal => round == 1 || (round >= 2 && round % 2 == 0),
            _ => false,
        };
        match model {
            DraftModel::RandomRounds => all.extend(chance.shuffled(teams)),
            DraftModel::ThueMorse => {
                all.extend((0..teams).map(|i| digit_sum(round * teams + i, teams.max(2)) % teams))
            }
            _ if backwards => all.extend((0..teams).rev()),
            _ => all.extend(0..teams),
        }
    }
    all
}

struct Game {
    teams: usize,
    me: usize,
    slots: usize,
    shared: bool,
    divisions: Vec<Division>,
    turns: Vec<usize>,
    /// (team, player)
    picks: Vec<(usize, PoolPlayer)>,
    chance: Chance,
    next_at: f64,
}

impl Game {
    fn on_turn(&self) -> Option<usize> {
        self.turns.get(self.picks.len()).copied()
    }

    fn room(&self, team: usize, division: Division) -> bool {
        self.divisions.contains(&division)
            && self
                .picks
                .iter()
                .filter(|(t, p)| *t == team && (self.shared || p.division == division))
                .count()
                < self.slots
    }

    fn owner(&self, player: i32) -> Option<usize> {
        let pick = self.picks.iter().find(|(_, p)| p.pdga_number == player);
        pick.map(|(team, _)| *team)
    }

    fn is_free(&self, player: i32) -> bool {
        self.owner(player).is_none()
    }

    /// One of the best that there is room for; mostly the very best. The players
    /// are in the order of their ratings.
    fn choice(&mut self, players: &[PoolPlayer], team: usize) -> Option<PoolPlayer> {
        let mut candidates = Vec::new();
        for d in Division::ALL.into_iter().filter(|d| self.room(team, *d)) {
            // Women's and men's ratings are not compared, but their places
            let best = players
                .iter()
                .filter(|p| p.division == d && self.is_free(p.pdga_number));
            candidates.extend(best.take(4).enumerate());
        }
        candidates.sort_by_key(|(place, _)| *place);
        let mut i = 0;
        while i + 1 < candidates.len() && self.chance.below(100) < 45 {
            i += 1;
        }
        candidates.get(i).map(|(_, p)| (*p).clone())
    }
}

pub struct PracticePage {
    players: Load<Vec<PoolPlayer>>,
    page: Load<DraftPageData>,
    model: DraftModel,
    teams: usize,
    /// The first is 1; 0 for a drawn one.
    place: usize,
    slots: usize,
    shared: bool,
    divisions: Vec<Division>,
    game: Option<Game>,
    search: String,
    division: Option<Division>,
}

impl PracticePage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        let t = format!("/fantasy-tournament/{id}/draft");
        Self {
            players: Load::new(cx.api.get(&format!("{t}/players"))),
            page: Load::new(cx.api.get(&t)),
            model: DraftModel::Snake,
            teams: 4,
            place: 0,
            slots: 3,
            shared: false,
            divisions: Division::ALL.to_vec(),
            game: None,
            search: String::new(),
            division: None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.players.poll(cx.api);
        if self.page.poll(cx.api) {
            // As in the tournament, to begin with
            if let Some(r) = self.page.ok().and_then(|p| p.rosters.first()) {
                self.slots = r.slots.max(1) as usize;
                self.shared = r.shared;
                self.divisions.clone_from(&r.divisions);
            }
        }
        ui.heading("Practice draft");
        widgets::muted(
            ui,
            "Against the computer. Nobody else sees it, and it changes nothing.",
        );
        let Some(players) = self.players.ok() else {
            return widgets::loaded(ui, &self.players, |_, _| {});
        };
        if self.game.is_none() {
            let of = |d: &Division| players.iter().filter(|p| p.division == *d).count();
            let needs = self.teams * self.slots;
            let enough = !self.divisions.is_empty()
                && if self.shared {
                    self.divisions.iter().map(of).sum::<usize>() >= needs
                } else {
                    self.divisions.iter().all(|d| of(d) >= needs)
                };
            return self.setup(ui, enough);
        }
        self.play(ui, cx);
    }

    fn setup(&mut self, ui: &mut Ui, enough: bool) {
        widgets::section(ui, "Model");
        widgets::choice(ui, &mut self.model, &MODELS, DraftModel::label);
        widgets::muted(ui, self.model.about());
        widgets::section(ui, "Teams and rosters");
        ui.horizontal(|ui| {
            ui.label("Teams");
            ui.add(DragValue::new(&mut self.teams).range(2..=16));
        });
        self.place = self.place.min(self.teams);
        ui.horizontal(|ui| {
            ui.label("Your place in the first round");
            egui::ComboBox::from_id_salt("place")
                .selected_text(if self.place == 0 {
                    "Drawn".to_owned()
                } else {
                    self.place.to_string()
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.place, 0, "Drawn");
                    for i in 1..=self.teams {
                        ui.selectable_value(&mut self.place, i, i.to_string());
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label(if self.shared {
                "Players for each"
            } else {
                "Players for each, in each division"
            });
            ui.add(DragValue::new(&mut self.slots).range(1..=20));
        });
        ui.checkbox(&mut self.shared, "The divisions share the slots");
        ui.add_space(8.0);
        if !enough {
            widgets::error(ui, "There are not enough players for that many teams and slots.");
        }
        if ui.add_enabled(enough, widgets::primary_button("Start")).clicked() {
            let seed = chrono::Utc::now().timestamp_micros() as u64 | 1;
            let mut chance = Chance(seed);
            let me = self
                .place
                .checked_sub(1)
                .unwrap_or_else(|| chance.below(self.teams));
            let rounds = self.slots * if self.shared { 1 } else { self.divisions.len() };
            self.game = Some(Game {
                teams: self.teams,
                me,
                slots: self.slots,
                shared: self.shared,
                divisions: self.divisions.clone(),
                turns: turns(self.model, self.teams, rounds, &mut chance),
                picks: Vec::new(),
                chance,
                next_at: ui.input(|i| i.time) + PAUSE,
            });
        }
    }

    fn play(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let now = ui.input(|i| i.time);
        let (Some(game), Some(players)) = (&mut self.game, self.players.ok()) else {
            return;
        };
        let turn = game.on_turn();
        if let Some(team) = turn.filter(|t| *t != game.me) {
            if now >= game.next_at {
                if let Some(p) = game.choice(players, team) {
                    game.picks.push((team, p));
                }
                game.next_at = now + PAUSE;
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(PAUSE / 2.0));
        }
        let (color, text) = match game.on_turn() {
            None => (theme::GOOD, "The practice draft is done".to_owned()),
            Some(t) if t == game.me => (theme::WARN, "Your turn to pick".to_owned()),
            Some(t) => (theme::INFO, format!("{} is picking", team_name(game, t))),
        };
        egui::Frame::new()
            .fill(color)
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(text)
                        .strong()
                        .size(18.0)
                        .color(egui::Color32::WHITE),
                );
                let coming = game.turns.iter().skip(game.picks.len() + 1).take(6);
                let next: Vec<_> = coming.map(|t| team_name(game, *t)).collect();
                if !next.is_empty() {
                    let next = format!("Next: {}", next.join(", "));
                    ui.label(RichText::new(next).size(14.0).color(egui::Color32::WHITE));
                }
            });
        let mut again = false;
        ui.horizontal(|ui| again = ui.button("Start again").clicked());
        let done = game.on_turn().is_none();
        if done {
            teams(ui, cx, game);
        } else if ui.available_width() >= 860.0 {
            ui.columns(2, |columns| {
                for (i, ui) in columns.iter_mut().enumerate() {
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        if i == 0 {
                            list(ui, cx, game, players, &mut self.search, &mut self.division, now);
                        } else {
                            teams(ui, cx, game);
                        }
                    });
                }
            });
        } else {
            list(ui, cx, game, players, &mut self.search, &mut self.division, now);
            widgets::section(ui, "Teams");
            teams(ui, cx, game);
        }
        if again {
            self.game = None;
        }
    }
}

fn team_name(game: &Game, team: usize) -> String {
    if team == game.me {
        "You".to_owned()
    } else {
        format!("Computer {}", team + 1)
    }
}

fn list(
    ui: &mut Ui,
    cx: &Cx,
    game: &mut Game,
    players: &[PoolPlayer],
    search: &mut String,
    division: &mut Option<Division>,
    now: f64,
) {
    ui.horizontal_wrapped(|ui| {
        ui.add(
            widgets::field(search)
                .hint_text("Search name or number")
                .desired_width(200.0),
        );
        if game.divisions.len() > 1 {
            ui.selectable_value(division, None, "All");
            for d in game.divisions.clone() {
                ui.selectable_value(division, Some(d), d.label());
            }
        }
    });
    let words: Vec<String> = search
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mine = game.on_turn() == Some(game.me);
    let mut pick = None;
    let listed = players
        .iter()
        .filter(|p| !game.is_free(p.pdga_number) || game.room(game.me, p.division))
        .filter(|p| division.is_none_or(|d| d == p.division) && p.matches(&words));
    // Those who are taken stay in their places, and do not count
    let mut count = 0;
    let shown: Vec<&PoolPlayer> = listed
        .take_while(|p| {
            count += usize::from(game.is_free(p.pdga_number));
            count <= LISTED
        })
        .collect();
    for p in shown {
        let owner = game.owner(p.pdga_number);
        let can = mine && owner.is_none();
        let right = match owner {
            Some(team) => {
                Some(RichText::new(format!("Taken: {}", team_name(game, team))).color(theme::MUTED))
            }
            None => can.then(|| RichText::new("Pick").strong().color(theme::ACCENT)),
        };
        let row = widgets::player_row(ui, cx.api, p.pdga_number, &p.name, &p.about(), right);
        if row.clicked() && can {
            pick = Some(p.clone());
        }
    }
    if let Some(p) = pick {
        game.picks.push((game.me, p));
        game.next_at = now + PAUSE;
    }
}

fn teams(ui: &mut Ui, cx: &Cx, game: &Game) {
    let mut order: Vec<usize> = (0..game.teams).collect();
    order.sort_by_key(|t| *t != game.me);
    for t in order {
        widgets::card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(RichText::new(team_name(game, t)).strong());
            for (_, p) in game.picks.iter().filter(|(team, _)| *team == t) {
                ui.horizontal(|ui| {
                    crate::portrait::portrait(ui, cx.api, p.pdga_number, 28.0);
                    ui.add(egui::Label::new(format!("{} · {}", p.division.label(), p.name)).truncate());
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whose_turn() {
        let mut chance = Chance(42);
        let mut of = |model, teams, rounds| turns(model, teams, rounds, &mut chance);
        assert_eq!(of(DraftModel::Snake, 2, 3), [0, 1, 1, 0, 0, 1]);
        assert_eq!(
            of(DraftModel::ThirdRoundReversal, 2, 5),
            [0, 1, 1, 0, 1, 0, 0, 1, 1, 0]
        );
        assert_eq!(of(DraftModel::ThueMorse, 2, 4), [0, 1, 1, 0, 1, 0, 0, 1]);
        assert_eq!(
            of(DraftModel::ThueMorse, 3, 4),
            [0, 1, 2, 1, 2, 0, 2, 0, 1, 1, 2, 0]
        );
        let random = of(DraftModel::RandomRounds, 5, 3);
        for round in random.chunks(5) {
            let mut sorted = round.to_vec();
            sorted.sort_unstable();
            assert_eq!(sorted, [0, 1, 2, 3, 4]);
        }
    }

    #[test]
    fn the_computer_fills_its_roster() {
        let players: Vec<PoolPlayer> = (0..40)
            .map(|i| PoolPlayer {
                pdga_number: i,
                name: i.to_string(),
                division: Division::ALL[i as usize % 2],
                rating: Some(1000 - i),
            })
            .collect();
        let mut chance = Chance(7);
        let mut game = Game {
            teams: 3,
            me: 9,
            slots: 2,
            shared: false,
            divisions: Division::ALL.to_vec(),
            turns: turns(DraftModel::Snake, 3, 4, &mut chance),
            picks: Vec::new(),
            chance,
            next_at: 0.0,
        };
        while let Some(t) = game.on_turn() {
            let p = game.choice(&players, t).unwrap();
            assert!(game.is_free(p.pdga_number));
            game.picks.push((t, p));
        }
        for t in 0..3 {
            for d in Division::ALL {
                let has = |(team, p): &&(usize, PoolPlayer)| *team == t && p.division == d;
                assert_eq!(game.picks.iter().filter(has).count(), 2);
            }
        }
    }
}
