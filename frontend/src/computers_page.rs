//! Players that the computer plays, and handing over to it for a while.

use crate::api::{Load, Submit};
use crate::calendar;
use crate::formats::{Computers, Period};
use crate::theme;
use crate::types::Tournament;
use crate::widgets::{self, Cx};
use chrono::{Days, Local, NaiveDate};
use egui::{DragValue, RichText, Ui};
use serde_json::json;

struct Day {
    text: String,
    month: NaiveDate,
}

impl Day {
    fn new(day: NaiveDate) -> Self {
        Self {
            text: day.to_string(),
            month: day,
        }
    }

    fn get(&self) -> Option<NaiveDate> {
        self.text.trim().parse().ok()
    }

    fn show(&mut self, ui: &mut Ui, label: &str) {
        ui.push_id(label, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(label);
                ui.add(
                    widgets::field(&mut self.text)
                        .hint_text("2027-04-02")
                        .desired_width(110.0),
                );
                let config = egui::containers::menu::MenuConfig::new()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                egui::containers::menu::MenuButton::new("Calendar")
                    .config(config)
                    .ui(ui, |ui| {
                        let mut day = self.get();
                        let today = Local::now().date_naive();
                        if calendar::show(ui, &mut self.month, &mut day, today) {
                            self.text = day.map_or(String::new(), |d| d.to_string());
                            ui.close();
                        }
                    });
            });
        });
    }
}

pub struct ComputersPage {
    id: i32,
    tournament: Load<Tournament>,
    all: Load<Computers>,
    count: usize,
    from: Day,
    to: Day,
    submit: Submit,
}

impl ComputersPage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        let today = Local::now().date_naive();
        Self {
            id,
            tournament: Load::new(cx.api.get(&format!("/fantasy-tournament/{id}"))),
            all: Load::new(cx.api.get(&format!("/fantasy-tournament/{id}/computers"))),
            count: 1,
            from: Day::new(today),
            to: Day::new(today + Days::new(7)),
            submit: Submit::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.tournament.poll(cx.api);
        self.all.poll(cx.api);
        let path = format!("/fantasy-tournament/{}/computers", self.id);
        if self.submit.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Saved");
            self.all.reload(cx.api.get(&path));
        }
        ui.heading("Computer players");
        if let Some(e) = &self.submit.error {
            widgets::error(ui, e);
        }
        let (Some(all), Some(t)) = (self.all.ok(), self.tournament.ok()) else {
            widgets::loaded(ui, &self.tournament, |_, _| {});
            return widgets::loaded(ui, &self.all, |_, _| {});
        };
        let control = cx.controls(t.owner_id);
        let main = t.parent_id.is_none();
        let ready = !self.submit.busy();
        widgets::muted(
            ui,
            "They take part like everyone else: they draft, choose captains, fill empty places in their \
             rosters, answer offers of trades and play the side games.",
        );
        if all.computers.is_empty() {
            widgets::muted(ui, "There are none in this tournament.");
        }
        for c in &all.computers {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&c.name).strong());
                if control && main && ui.add_enabled(ready, egui::Button::new("Remove")).clicked() {
                    self.submit.start(cx.api.delete(&format!("{path}/{}", c.id)));
                }
            });
        }
        if control && main {
            ui.horizontal(|ui| {
                ui.label("Add");
                ui.add(DragValue::new(&mut self.count).range(1..=20));
                let button = widgets::primary_button("Add computer players");
                if ui.add_enabled(ready, button).clicked() {
                    let body = json!({"count": self.count});
                    self.submit.start(cx.api.post(&path, Some(&body)));
                }
            });
            widgets::muted(
                ui,
                "Add them before the draft, so that they are in it. A computer player that is removed \
                 leaves with its players and results.",
            );
        } else if control {
            widgets::muted(ui, "Add and remove them in the main tournament.");
        }

        widgets::section(ui, "When you cannot play yourself");
        if !all.autopilot {
            return widgets::muted(
                ui,
                if control {
                    "Participants can let the computer play for them for a while, if you allow it under \
                     Rules in the main tournament."
                } else {
                    "The owner has not allowed participants to let the computer play for them."
                },
            );
        }
        widgets::muted(
            ui,
            "Between two days the computer drafts for you, first from your own list, chooses a captain if \
             yours does not play, fills empty places in your roster and plays the side games. Where free players are won by bids, it bids with your money. It does not \
             answer offers of trades, and you can still play yourself.",
        );
        let path = format!("/fantasy-tournament/{}/autopilot", self.id);
        if let Some(mine) = all.away.iter().find(|a| a.user.id == cx.me) {
            ui.label(
                RichText::new(format!("The computer plays for you {}.", days(mine.period)))
                    .strong()
                    .color(theme::accent()),
            );
            if ui
                .add_enabled(ready, egui::Button::new("Take back control"))
                .clicked()
            {
                self.submit.start(cx.api.post(&path, Some(&None::<Period>)));
            }
        }
        self.from.show(ui, "From");
        self.to.show(ui, "To and including");
        let period = self.from.get().zip(self.to.get());
        let period = period
            .filter(|(from, to)| from <= to)
            .map(|(from, to)| Period { from, to });
        if period.is_none() {
            widgets::muted(ui, "Two dates like 2027-04-02 are needed, the first one first.");
        }
        let button = widgets::primary_button("Let the computer play");
        if ui.add_enabled(ready && period.is_some(), button).clicked() {
            self.submit.start(cx.api.post(&path, Some(&period)));
        }
        let others: Vec<_> = all.away.iter().filter(|a| a.user.id != cx.me).collect();
        if !others.is_empty() {
            widgets::section(ui, "Others that it plays for");
        }
        for a in others {
            ui.label(format!("{}: {}", a.user.name, days(a.period)));
        }
    }
}

fn days(p: Period) -> String {
    format!(
        "from {} to {}",
        p.from.format("%-d %B %Y"),
        p.to.format("%-d %B %Y")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_which_days() {
        let mut day = Day::new("2027-04-02".parse().unwrap());
        let from = day.get().unwrap();
        day.text = " 2027-04-09 ".into();
        let to = day.get().unwrap();
        assert_eq!(days(Period { from, to }), "from 2 April 2027 to 9 April 2027");
        day.text = "2027-14-09".into();
        assert_eq!(day.get(), None);
    }
}
