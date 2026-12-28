//! How the points have grown over the season: for the participants, for the team
//! of one of them, and for the disc golfers.

use crate::api::Load;
use crate::chart::{self, Line, Stop, COLOURS};
use crate::formats::Column;
use crate::league::Named;
use crate::theme;
use crate::widgets::{self, Cx};
use chrono::NaiveDate;
use egui::{Align, Layout, RichText, Ui};
use serde::Deserialize;

/// How many disc golfers to compare at a time.
const COMPARED: usize = 4;

#[derive(Clone, Debug, Deserialize)]
struct Played {
    id: i32,
    name: String,
    start_date: NaiveDate,
    over: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct Point {
    tournament_id: i32,
    competition_id: i32,
    user_id: i32,
    pdga_number: Option<i32>,
    points: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Progress {
    parts: Vec<Column>,
    competitions: Vec<Played>,
    participants: Vec<Named>,
    players: Vec<Named>,
    points: Vec<Point>,
}

impl Progress {
    fn in_scope(&self, scope: Option<i32>, p: &Point) -> bool {
        scope.is_none_or(|s| s == p.tournament_id)
    }

    /// The competitions that have given points.
    fn stops(&self, scope: Option<i32>) -> Vec<&Played> {
        let gave = |c: &&Played| {
            self.points
                .iter()
                .any(|p| p.competition_id == c.id && self.in_scope(scope, p))
        };
        self.competitions.iter().filter(gave).collect()
    }

    /// The sum after each of the competitions. All parts together are counted as
    /// in the total standings, where each is worth what its owner has chosen.
    fn curve(&self, scope: Option<i32>, stops: &[&Played], of: impl Fn(&Point) -> bool) -> Vec<i32> {
        let mut sums = vec![0; self.parts.len()];
        stops
            .iter()
            .map(|c| {
                for p in self.points.iter().filter(|p| p.competition_id == c.id && of(p)) {
                    if let Some(i) = self.parts.iter().position(|t| t.id == p.tournament_id) {
                        sums[i] += p.points;
                    }
                }
                let worth = |(t, sum): (&Column, &i32)| match scope {
                    Some(s) => (s == t.id).then_some(*sum).unwrap_or(0),
                    None => (f64::from(*sum) * f64::from(t.weight) / 100.0).round() as i32,
                };
                self.parts.iter().zip(&sums).map(worth).sum()
            })
            .collect()
    }
}

/// From sums to what each competition gave.
fn each(curve: &[i32]) -> Vec<i32> {
    let before = std::iter::once(&0).chain(curve);
    curve.iter().zip(before).map(|(a, b)| a - b).collect()
}

fn last(curve: &[i32]) -> i32 {
    curve.last().copied().unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Participants,
    Team,
    Golfers,
}

pub struct ChartsPage {
    tournament: i32,
    progress: Option<Load<Progress>>,
    tab: Tab,
    /// One of the parts, or all together.
    scope: Option<i32>,
    team: Option<i32>,
    table: bool,
    /// Each keeps its place, and so its colour, while others come and go.
    compared: Option<[Option<i32>; COMPARED]>,
}

impl ChartsPage {
    pub fn new(cx: &Cx, tournament: i32) -> Self {
        Self {
            tournament,
            progress: Some(Load::new(
                cx.api.get(&format!("/fantasy-tournament/{tournament}/progress")),
            )),
            tab: Tab::Participants,
            scope: None,
            team: None,
            table: false,
            compared: None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        ui.heading("Charts");
        // Taken out while the charts change what is chosen
        let Some(mut load) = self.progress.take() else {
            return;
        };
        load.poll(cx.api);
        widgets::loaded(ui, &load, |ui, p| self.charts(ui, cx, p));
        self.progress = Some(load);
    }

    fn charts(&mut self, ui: &mut Ui, cx: &mut Cx, p: &Progress) {
        let before = (self.tab, self.scope, self.team);
        widgets::choice(
            ui,
            &mut self.tab,
            &[Tab::Participants, Tab::Team, Tab::Golfers],
            |t| match t {
                Tab::Participants => "Participants",
                Tab::Team => "Teams",
                Tab::Golfers => "Disc golfers",
            },
        );
        if p.parts.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.scope, None, "All together");
                for t in &p.parts {
                    ui.selectable_value(&mut self.scope, Some(t.id), &t.name);
                }
            });
        }
        let team = self
            .team
            .or(p.participants.iter().map(|u| u.id).find(|u| *u == cx.me))
            .or(p.participants.first().map(|u| u.id));
        if self.tab == Tab::Team {
            ui.horizontal_wrapped(|ui| {
                for u in &p.participants {
                    if ui.selectable_label(team == Some(u.id), &u.name).clicked() {
                        self.team = Some(u.id);
                    }
                }
            });
        }
        if before != (self.tab, self.scope, self.team) {
            self.compared = None;
        }
        let played = p.stops(self.scope);
        if played.is_empty() {
            widgets::muted(
                ui,
                "There are no points yet. The charts begin with the first competition.",
            );
            return;
        }
        let stops: Vec<Stop> = played
            .iter()
            .map(|c| Stop {
                short: c.start_date.format("%-d %b").to_string(),
                name: if c.over {
                    c.name.clone()
                } else {
                    format!("{} (going on now)", c.name)
                },
            })
            .collect();
        ui.checkbox(&mut self.table, "Show the numbers in a table");
        match self.tab {
            Tab::Participants => self.participants(ui, cx, p, &played, &stops),
            Tab::Team => {
                if let Some(team) = team {
                    self.team(ui, p, &played, &stops, team);
                    self.golfers(ui, cx, p, &played, &stops, Some(team));
                }
            }
            Tab::Golfers => self.golfers(ui, cx, p, &played, &stops, None),
        }
    }

    fn drawn(&self, ui: &mut Ui, id: &str, stops: &[Stop], lines: &[Line]) {
        widgets::card(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.table {
                return chart::table(ui, id, stops, lines);
            }
            let at = ui.push_id(id, |ui| chart::lines(ui, stops, lines)).inner;
            let about = at.or(stops.len().checked_sub(1)).map_or("", |i| &stops[i].name);
            widgets::muted(ui, &format!("After {about}"));
            chart::legend(ui, lines, at);
        });
    }

    fn participants(&self, ui: &mut Ui, cx: &Cx, p: &Progress, played: &[&Played], stops: &[Stop]) {
        widgets::section(ui, "Points over the season");
        widgets::muted(
            ui,
            "Point at the chart or tap it to see the points after a competition.",
        );
        let mut all: Vec<_> = p
            .participants
            .iter()
            .map(|u| (u, p.curve(self.scope, played, |x| x.user_id == u.id)))
            .collect();
        // Colours for the reader and the best, by who they are and not by their place
        let mut best: Vec<(bool, i32, i32)> = all
            .iter()
            .map(|(u, _)| {
                let total = last(&p.curve(None, &p.stops(None), |x| x.user_id == u.id));
                (u.id != cx.me, -total, u.id)
            })
            .collect();
        best.sort_unstable();
        let mut coloured: Vec<i32> = best.iter().take(COLOURS).map(|b| b.2).collect();
        coloured.sort_unstable();
        all.sort_by_key(|(_, curve)| std::cmp::Reverse(last(curve)));
        let lines: Vec<Line> = all
            .into_iter()
            .map(|(u, values)| Line {
                name: u.name.clone(),
                slot: coloured.iter().position(|c| *c == u.id),
                strong: u.id == cx.me,
                values,
            })
            .collect();
        self.drawn(ui, "participants", stops, &lines);
        if lines.len() > COLOURS {
            widgets::muted(ui, "You and the best have colours. The others are grey.");
        }
    }

    fn team(&self, ui: &mut Ui, p: &Progress, played: &[&Played], stops: &[Stop], team: i32) {
        widgets::section(ui, "Points in each competition");
        let curve = p.curve(self.scope, played, |x| x.user_id == team);
        let gave = each(&curve);
        let tips = last(&p.curve(self.scope, played, |x| {
            x.user_id == team && x.pdga_number.is_none()
        }));
        widgets::card(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.table {
                let line = |name: &str, values| Line {
                    name: name.into(),
                    slot: None,
                    strong: false,
                    values,
                };
                let lines = [line("Points", gave), line("Total", curve)];
                return chart::table(ui, "team", stops, &lines);
            }
            let at = ui.push_id("team", |ui| chart::columns(ui, stops, &gave)).inner;
            let i = at.unwrap_or(stops.len() - 1);
            widgets::muted(ui, &stops[i].name);
            ui.label(RichText::new(format!("{} points, {} in total", gave[i], curve[i])).strong());
        });
        if tips != 0 {
            widgets::muted(ui, &format!("{tips} of the points are from tips."));
        }
    }

    fn golfers(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        p: &Progress,
        played: &[&Played],
        stops: &[Stop],
        team: Option<i32>,
    ) {
        let mut all: Vec<_> = p
            .players
            .iter()
            .filter(|g| {
                p.points.iter().any(|x| {
                    x.pdga_number == Some(g.id)
                        && team.is_none_or(|t| t == x.user_id)
                        && p.in_scope(self.scope, x)
                })
            })
            .map(|g| {
                let own = |x: &Point| x.pdga_number == Some(g.id) && team.is_none_or(|t| t == x.user_id);
                (g, p.curve(self.scope, played, own))
            })
            .collect();
        all.sort_by_key(|(g, curve)| (-last(curve), g.name.clone()));
        let best = || std::array::from_fn(|i| all.get(i).map(|(g, _)| g.id));
        let compared = self.compared.get_or_insert_with(best);
        let title = if team.is_some() {
            "The disc golfers in the team"
        } else {
            "Compare disc golfers"
        };
        widgets::section(ui, title);
        widgets::muted(
            ui,
            "What they have given in fantasy points. Tick up to four in the list to see them in the chart.",
        );
        let slots = *compared;
        let lines: Vec<Line> = slots
            .iter()
            .enumerate()
            .filter_map(|(slot, id)| {
                let (g, curve) = all.iter().find(|(g, _)| Some(g.id) == *id)?;
                Some(Line {
                    name: g.name.clone(),
                    slot: Some(slot),
                    strong: false,
                    values: curve.clone(),
                })
            })
            .collect();
        if !lines.is_empty() {
            self.drawn(ui, "golfers", stops, &lines);
        }
        let highest = all.first().map_or(0, |(_, curve)| last(curve));
        let compared = self.compared.as_mut().expect("Set above");
        for (g, curve) in &all {
            let slot = slots.iter().position(|s| *s == Some(g.id));
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut on = slot.is_some();
                    let free = compared.iter().position(Option::is_none);
                    let tick = ui
                        .add_enabled(on || free.is_some(), egui::Checkbox::without_text(&mut on))
                        .on_disabled_hover_text("Untick one of the others first");
                    if tick.changed() {
                        match (slot, free) {
                            (Some(s), _) => compared[s] = None,
                            (None, Some(s)) => compared[s] = Some(g.id),
                            _ => {}
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(last(curve).to_string())
                                .size(16.0)
                                .color(theme::accent()),
                        );
                        chart::spark(ui, curve, highest, chart::colour(slot));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            if widgets::player(ui, cx.api, self.tournament, g.id, &g.name) {
                                *cx.go = Some(crate::route::Route::Player {
                                    tournament: self.tournament,
                                    player: g.id,
                                });
                            }
                        });
                    });
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums() {
        let p: Progress = serde_json::from_str(
            r#"{"parts":[{"id":1,"name":"A","weight":100},{"id":2,"name":"B","weight":50}],
            "competitions":[{"id":7,"name":"X","start_date":"2027-02-01","over":true},
                {"id":8,"name":"Y","start_date":"2027-03-01","over":true},
                {"id":9,"name":"Z","start_date":"2027-04-01","over":false}],
            "participants":[{"id":5,"name":"a"}],"players":[{"id":3,"name":"P"}],
            "points":[{"tournament_id":1,"competition_id":7,"user_id":5,"pdga_number":3,"points":100},
                {"tournament_id":2,"competition_id":8,"user_id":5,"pdga_number":3,"points":25},
                {"tournament_id":2,"competition_id":9,"user_id":5,"pdga_number":null,"points":50}]}"#,
        )
        .unwrap();
        let curve = |scope| p.curve(scope, &p.stops(scope), |x| x.user_id == 5);
        assert_eq!(curve(None), [100, 113, 138]);
        assert_eq!(curve(Some(1)), [100]);
        assert_eq!(curve(Some(2)), [25, 75]);
        assert_eq!(each(&curve(None)), [100, 13, 25]);
        let own = p.curve(None, &p.stops(None), |x| x.pdga_number == Some(3));
        assert_eq!(own, [100, 113, 113]);
    }
}
