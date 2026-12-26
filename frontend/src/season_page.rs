//! The parts of a season with their standings, and the seasons before it.

use crate::api::{Load, Submit};
use crate::calendar;
use crate::league::{History, Part, PartSettings, PastSeason, Record, Season, Standing};
use crate::links;
use crate::route::Route;
use crate::theme;
use crate::types::Tournament;
use crate::widgets::{self, Cx};
use chrono::{Local, NaiveDate};
use egui::{DragValue, RichText, Ui};
use serde_json::json;

/// A part as it is being edited.
struct Row {
    name: String,
    date: String,
    month: NaiveDate,
    qualifiers: Option<i32>,
}

impl Row {
    fn of(p: &PartSettings) -> Self {
        Self {
            name: p.name.clone(),
            date: p.starts_on.to_string(),
            month: p.starts_on,
            qualifiers: p.qualifiers,
        }
    }

    fn get(&self) -> Option<PartSettings> {
        Some(PartSettings {
            name: Some(self.name.trim()).filter(|n| !n.is_empty())?.to_owned(),
            starts_on: self.date.trim().parse().ok()?,
            qualifiers: self.qualifiers,
        })
    }
}

#[derive(Default)]
struct End {
    name: String,
    clear: bool,
    submit: Submit,
}

pub struct SeasonPage {
    id: i32,
    tournament: Load<Tournament>,
    season: Load<Season>,
    history: Load<History>,
    past: bool,
    edit: Option<Vec<Row>>,
    submit: Submit,
    end: Option<End>,
}

impl SeasonPage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        let t = format!("/fantasy-tournament/{id}");
        Self {
            id,
            tournament: Load::new(cx.api.get(&t)),
            season: Load::new(cx.api.get(&format!("{t}/season"))),
            history: Load::new(cx.api.get(&format!("{t}/history"))),
            past: false,
            edit: None,
            submit: Submit::default(),
            end: None,
        }
    }

    fn path(&self, rest: &str) -> String {
        format!("/fantasy-tournament/{}/{rest}", self.id)
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.tournament.poll(cx.api);
        self.season.poll(cx.api);
        self.history.poll(cx.api);
        if self.submit.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Saved");
            self.edit = None;
            self.season.reload(cx.api.get(&self.path("season")));
        }
        let control = self.tournament.ok().is_some_and(|t| cx.controls(t.owner_id));
        widgets::loaded(ui, &self.tournament, |ui, t| {
            ui.heading(format!("Season in {}", t.name));
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.past, false, "This season");
            ui.selectable_value(&mut self.past, true, "History");
        });
        if self.past {
            widgets::loaded(ui, &self.history, |ui, h| history(ui, cx, self.id, h));
        } else {
            self.now(ui, cx, control);
        }
        self.end_dialog(ui.ctx(), cx);
    }

    fn now(&mut self, ui: &mut Ui, cx: &mut Cx, control: bool) {
        if self.edit.is_some() {
            return self.editor(ui, cx);
        }
        let Some(season) = self.season.ok() else {
            return widgets::loaded(ui, &self.season, |_, _| {});
        };
        if control {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Parts and playoffs").clicked() {
                    self.edit = Some(season.parts.iter().map(|p| Row::of(&p.settings)).collect());
                }
                if ui.button("End the season").clicked() {
                    self.end = Some(End::default());
                }
            });
        }
        if season.parts.is_empty() {
            widgets::muted(
                ui,
                "The season is not divided. With parts, each has standings of its own and can have playoffs \
                 at the end, where only the best go on.",
            );
        }
        for p in &season.parts {
            part(ui, cx, p);
        }
    }

    fn editor(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let path = self.path("season");
        let Some(rows) = &mut self.edit else { return };
        widgets::muted(
            ui,
            "Each part has the competitions from its first day until the next part starts. In a playoff only \
             the best go on: to the first round from the whole season so far, and then from the round before.",
        );
        let today = Local::now().date_naive();
        let mut remove = None;
        for (i, row) in rows.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                widgets::card(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.add(
                            widgets::field(&mut row.name)
                                .hint_text("Name, such as Spring")
                                .desired_width(200.0),
                        );
                        if ui.button("Remove").clicked() {
                            remove = Some(i);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label("From");
                        let field = widgets::field(&mut row.date)
                            .hint_text("2027-04-02")
                            .desired_width(110.0);
                        ui.add(field);
                        let config = egui::containers::menu::MenuConfig::new()
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                        egui::containers::menu::MenuButton::new("Calendar")
                            .config(config)
                            .ui(ui, |ui| {
                                let mut day = row.date.trim().parse().ok();
                                // Parts of a season that is on may have begun
                                let from = today - chrono::Months::new(12);
                                if calendar::show(ui, &mut row.month, &mut day, from) {
                                    row.date = day.map_or(String::new(), |d: NaiveDate| d.to_string());
                                    ui.close();
                                }
                            });
                    });
                    let mut playoff = row.qualifiers.is_some();
                    if ui.checkbox(&mut playoff, "Playoff").changed() {
                        row.qualifiers = playoff.then_some(4);
                    }
                    if let Some(n) = &mut row.qualifiers {
                        ui.horizontal(|ui| {
                            ui.label("The best");
                            ui.add(DragValue::new(n).range(2..=1000));
                            ui.label("go on to it");
                        });
                    }
                });
            });
        }
        if let Some(i) = remove {
            rows.remove(i);
        }
        if ui.button("Add a part").clicked() {
            rows.push(Row {
                name: String::new(),
                date: String::new(),
                month: today,
                qualifiers: None,
            });
        }
        let parts: Option<Vec<PartSettings>> = rows.iter().map(Row::get).collect();
        if parts.is_none() {
            widgets::muted(ui, "Every part needs a name, and a date like 2027-04-02.");
        }
        if let Some(e) = &self.submit.error {
            widgets::error(ui, e);
        }
        let (save, cancel) = widgets::dialog_buttons(ui, "Save", parts.is_some(), self.submit.busy());
        if let (true, Some(parts)) = (save, parts) {
            self.submit.start(cx.api.post(&path, Some(&parts)));
        } else if cancel {
            self.edit = None;
            self.submit.error = None;
        }
    }

    fn end_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let path = self.path("season/end");
        let Some(end) = &mut self.end else { return };
        if end.submit.poll(cx.api) {
            cx.toasts.add(ctx, "The season is over");
            self.end = None;
            self.past = true;
            self.season.reload(cx.api.get(&self.path("season")));
            self.history.reload(cx.api.get(&self.path("history")));
            return;
        }
        let ((send, cancel), close) = widgets::dialog(ctx, "End the season", |ui| {
            ui.label(
                "The standings are kept in the history, and everyone starts again from zero. This cannot be \
                 undone.",
            );
            ui.label("What was the season called?");
            ui.add(
                widgets::field(&mut end.name)
                    .hint_text("Season 2027")
                    .desired_width(f32::INFINITY),
            );
            ui.checkbox(&mut end.clear, "Empty everyone's roster");
            if let Some(e) = &end.submit.error {
                widgets::error(ui, e);
            }
            let ready = !end.name.trim().is_empty();
            widgets::dialog_buttons(ui, "End the season", ready, end.submit.busy())
        });
        if send {
            let body = json!({"name": end.name.trim(), "clear_rosters": end.clear});
            end.submit.start(cx.api.post(&path, Some(&body)));
        } else if (cancel || close) && !end.submit.busy() {
            self.end = None;
        }
    }
}

fn table(ui: &mut Ui, cx: &Cx, all: &[Standing]) {
    for s in all {
        let place = 1 + all.iter().filter(|o| o.score > s.score).count();
        ui.horizontal(|ui| {
            let mut name = RichText::new(format!("{place}. {}", s.user.username));
            if s.user.id == cx.me {
                name = name.strong();
            }
            ui.label(name);
            ui.label(RichText::new(s.score.to_string()).color(theme::accent()));
        });
    }
}

fn part(ui: &mut Ui, cx: &Cx, p: &Part) {
    widgets::card(ui, |ui| {
        ui.label(
            RichText::new(&p.settings.name)
                .strong()
                .size(17.0)
                .color(theme::accent()),
        );
        let mut under = format!("From {}", p.settings.starts_on.format("%-d %B %Y"));
        if let Some(n) = p.settings.qualifiers {
            under += &format!(" · Playoff for the best {n}");
        }
        if p.over {
            under += " · Over";
        }
        widgets::muted(ui, &under);
        if !p.settled {
            widgets::muted(ui, "Not settled yet. These would go on now:");
        }
        table(ui, cx, &p.standings);
        let list = if p.competitions.is_empty() {
            "No competitions yet".to_owned()
        } else {
            p.competitions.join(", ")
        };
        ui.label(RichText::new(list).small().color(theme::muted()));
    });
}

fn history(ui: &mut Ui, cx: &mut Cx, tournament: i32, h: &History) {
    if h.seasons.is_empty() {
        widgets::muted(
            ui,
            "No season has ended yet. The records below are from this one.",
        );
    }
    for s in &h.seasons {
        season(ui, cx, tournament, s);
    }
    records(
        ui,
        cx,
        tournament,
        "Most points in one competition",
        &h.best_competitions,
    );
    records(ui, cx, tournament, "Most points from one player", &h.best_players);
    widgets::section(ui, "Most competitions won");
    if h.wins.is_empty() {
        widgets::muted(ui, "None has been played yet.");
    }
    for (name, wins) in &h.wins {
        ui.label(format!("{name}: {wins}"));
    }
}

fn season(ui: &mut Ui, cx: &mut Cx, tournament: i32, s: &PastSeason) {
    widgets::card(ui, |ui| {
        ui.label(RichText::new(&s.name).strong().size(17.0).color(theme::accent()));
        let ended = s.ended_at.with_timezone(&Local).format("%-d %B %Y");
        widgets::muted(ui, &format!("Ended {ended}"));
        if let Some(first) = s.standings.first() {
            ui.label(format!("★ {} won", first.user.username));
        }
        table(ui, cx, &s.standings);
        for (name, standings) in &s.parts {
            ui.label(RichText::new(name).color(theme::accent()));
            table(ui, cx, standings);
        }
        ui.horizontal_wrapped(|ui| {
            for c in &s.competitions {
                let to = Route::Scores {
                    tournament,
                    competition: c.id,
                };
                if links::page(ui, &c.name, to) {
                    *cx.go = Some(to);
                }
            }
        });
    });
}

fn records(ui: &mut Ui, cx: &mut Cx, tournament: i32, title: &str, all: &[Record]) {
    widgets::section(ui, title);
    if all.is_empty() {
        widgets::muted(ui, "None has been played yet.");
    }
    for r in all {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(r.score.to_string()).strong().color(theme::accent()));
            if let Some(p) = &r.player {
                if widgets::player(ui, cx.api, tournament, p.id, &p.name) {
                    *cx.go = Some(Route::Player {
                        tournament,
                        player: p.id,
                    });
                }
            }
            ui.label(&r.user);
            widgets::muted(ui, &r.competition);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_need_a_name_and_a_date() {
        let mut row = Row {
            name: " Spring ".into(),
            date: "2027-04-02 ".into(),
            month: NaiveDate::default(),
            qualifiers: None,
        };
        let part = row.get().unwrap();
        assert_eq!(part.name, "Spring");
        assert_eq!(Row::of(&part).date, "2027-04-02");
        row.date = "2027-13-02".into();
        assert!(row.get().is_none());
    }
}
