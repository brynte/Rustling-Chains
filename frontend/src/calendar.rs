//! A month to click a day in.

use crate::theme;
use chrono::{Datelike, Days, Months, NaiveDate};
use egui::{RichText, Ui};

const DAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];
const CELL: egui::Vec2 = egui::vec2(38.0, 34.0);

/// The Monday that the first week of the month begins with.
fn first_monday(month: NaiveDate) -> NaiveDate {
    let first = month.with_day(1).unwrap_or(month);
    first - Days::new(first.weekday().num_days_from_monday().into())
}

/// `month` is any day in the month that is shown. Days before `from` cannot be
/// chosen. True when a day is clicked.
pub fn show(ui: &mut Ui, month: &mut NaiveDate, chosen: &mut Option<NaiveDate>, from: NaiveDate) -> bool {
    let start = month.with_day(1).unwrap_or(*month);
    let mut clicked = false;
    ui.horizontal(|ui| {
        let back = ui.add_enabled(start > from, egui::Button::new("⏴").min_size(CELL));
        if back.clicked() {
            *month = start - Months::new(1);
        }
        if ui.add(egui::Button::new("⏵").min_size(CELL)).clicked() {
            *month = start + Months::new(1);
        }
        ui.label(RichText::new(start.format("%B %Y").to_string()).strong());
    });
    egui::Grid::new("calendar").spacing([3.0, 3.0]).show(ui, |ui| {
        for day in DAYS {
            ui.add_sized(
                [CELL.x, 18.0],
                egui::Label::new(RichText::new(day).small().color(theme::muted())),
            );
        }
        ui.end_row();
        // As many rows in every month, so that nothing below moves
        for (i, day) in first_monday(start).iter_days().take(42).enumerate() {
            if day.month() == start.month() {
                let on = *chosen == Some(day);
                let mut text = RichText::new(day.day().to_string());
                if on {
                    text = text.color(theme::on_accent()).strong();
                }
                let mut button = egui::Button::new(text).min_size(CELL);
                if on {
                    button = button.fill(theme::accent());
                }
                if ui.add_enabled(day >= from, button).clicked() {
                    *chosen = Some(day);
                    clicked = true;
                }
            } else {
                ui.allocate_space(CELL);
            }
            if i % 7 == 6 {
                ui.end_row();
            }
        }
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weeks_begin_on_mondays() {
        let day = |d: &str| d.parse::<NaiveDate>().unwrap();
        // 1 April 2027 is a Thursday, 1 February a Monday and 1 August a Sunday
        assert_eq!(first_monday(day("2027-04-20")), day("2027-03-29"));
        assert_eq!(first_monday(day("2027-02-28")), day("2027-02-01"));
        assert_eq!(first_monday(day("2027-08-01")), day("2027-07-26"));
    }
}
