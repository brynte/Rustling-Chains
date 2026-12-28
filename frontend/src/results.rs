//! Pausing the results, on the start page. It never tells a result.

use crate::api::{Load, Submit};
use crate::theme;
use crate::widgets::{self, Ask, Cx};
use chrono::{Datelike, Days, Local, NaiveDate};
use egui::{RichText, Ui};
use serde::Deserialize;
use serde_json::json;

const PATH: &str = "/me/results";

#[derive(Clone, Debug, Deserialize)]
pub struct Week {
    pub monday: NaiveDate,
    pub competitions: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Weeks {
    pub weeks: Vec<Week>,
}

impl Week {
    fn sunday(&self) -> NaiveDate {
        self.monday + Days::new(6)
    }
}

pub struct ResultsPanel {
    weeks: Load<Weeks>,
    save: Submit,
    /// What is being saved.
    chosen: Option<NaiveDate>,
}

fn monday(day: NaiveDate) -> NaiveDate {
    day - Days::new(u64::from(day.weekday().num_days_from_monday()))
}

/// "week 14 (5–11 April 2027)", for its last day.
fn name(sunday: NaiveDate) -> String {
    let first = monday(sunday);
    let start = if first.month() == sunday.month() {
        first.format("%-d")
    } else {
        first.format("%-d %B")
    };
    format!(
        "week {} ({start}–{})",
        sunday.iso_week().week(),
        sunday.format("%-d %B %Y")
    )
}

/// The last days that one can step between: before everything, and each week
/// with a competition.
fn stops(weeks: &[Week]) -> Vec<NaiveDate> {
    let before = weeks.first().map(|w| w.monday - Days::new(1));
    before.into_iter().chain(weeks.iter().map(Week::sunday)).collect()
}

impl ResultsPanel {
    pub fn new(cx: &Cx) -> Self {
        Self {
            weeks: Load::new(cx.api.get(PATH)),
            save: Submit::default(),
            chosen: None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.weeks.poll(cx.api);
        if self.save.poll(cx.api) {
            *cx.ask = Some(Ask::ResultsUntil(self.chosen));
        }
        let mut new = None;
        let weeks = self.weeks.ok().map_or(&[][..], |w| w.weeks.as_slice());
        let until = cx.user.results_until;
        widgets::card(ui, |ui| {
            ui.add_enabled_ui(!self.save.busy(), |ui| {
                ui.label(RichText::new("Results").strong());
                match until {
                    None => {
                        widgets::muted(ui, "You see all results as they come.");
                        if ui.button("⏸ Pause results").clicked() {
                            // This week is what one does not want to know of
                            let last = monday(Local::now().date_naive()) - Days::new(1);
                            new = Some(Some(last));
                        }
                    }
                    Some(until) => new = paused(ui, until, weeks),
                }
            });
        });
        if let Some(e) = &self.save.error {
            widgets::error(ui, e);
        }
        if let Some(until) = new {
            self.chosen = until;
            self.save.start(cx.api.post(PATH, Some(&json!({"until": until}))));
        }
    }
}

/// What is chosen instead, if anything is.
fn paused(ui: &mut Ui, until: NaiveDate, weeks: &[Week]) -> Option<Option<NaiveDate>> {
    let mut new = None;
    let nothing = weeks.first().is_some_and(|w| until < w.monday);
    let text = if nothing {
        "Paused. You see no results at all.".to_owned()
    } else {
        format!("Paused. You see the results up to and including {}.", name(until))
    };
    ui.label(RichText::new(text).color(theme::accent()));
    if let Some(week) = weeks.iter().find(|w| w.sunday() == until) {
        widgets::muted(ui, &format!("Ended that week: {}", week.competitions.join(", ")));
    }
    let stops = stops(weeks);
    ui.horizontal_wrapped(|ui| {
        let earlier = stops.iter().rev().find(|s| **s < until);
        let later = stops.iter().find(|s| **s > until);
        if ui
            .add_enabled(earlier.is_some(), egui::Button::new("⏴ Earlier week"))
            .clicked()
        {
            new = earlier.map(|e| Some(*e));
        }
        if ui
            .add_enabled(later.is_some(), egui::Button::new("Later week ⏵"))
            .clicked()
        {
            new = later.map(|l| Some(*l));
        }
        if ui.button("Show all results").clicked() {
            new = Some(None);
        }
    });
    if !weeks.is_empty() {
        let mut chosen = until;
        egui::ComboBox::from_id_salt("week")
            .selected_text("Choose week")
            .width(180.0)
            .show_ui(ui, |ui| {
                for w in weeks.iter().rev() {
                    let text = format!("Up to {}", name(w.sunday()));
                    ui.selectable_value(&mut chosen, w.sunday(), text);
                }
            });
        if chosen != until {
            new = Some(Some(chosen));
        }
    }
    widgets::muted(ui, "Warnings about your roster come as usual.");
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, m, d).unwrap()
    }

    #[test]
    fn names_of_weeks() {
        assert_eq!(name(day(4, 11)), "week 14 (5–11 April 2027)");
        assert_eq!(name(day(5, 2)), "week 17 (26 April–2 May 2027)");
    }

    #[test]
    fn steps_between_weeks_with_competitions() {
        let week = |monday| Week {
            monday,
            competitions: vec!["A".into()],
        };
        let all = [week(day(4, 5)), week(day(4, 19))];
        assert_eq!(stops(&all), [day(4, 4), day(4, 11), day(4, 25)]);
        assert!(stops(&[]).is_empty());
    }
}
