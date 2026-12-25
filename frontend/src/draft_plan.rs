//! The time that a draft starts by itself.

use crate::status::{countdown, local, seconds_to};
use crate::theme;
use crate::widgets;
use chrono::{DateTime, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use egui::{Color32, RichText, Ui};

/// When to start, as the owner writes it.
#[derive(Default)]
pub struct StartTime {
    pub later: bool,
    date: String,
    time: String,
}

impl StartTime {
    pub fn at(time: DateTime<Utc>) -> Self {
        let local = time.with_timezone(&Local);
        Self {
            later: true,
            date: local.format("%Y-%m-%d").to_string(),
            time: local.format("%H:%M").to_string(),
        }
    }

    /// None while it is not a time, or one that a clock change leaves out.
    pub fn get(&self) -> Option<DateTime<Utc>> {
        let date: NaiveDate = self.date.trim().parse().ok()?;
        let time = NaiveTime::parse_from_str(&self.time.trim().replace('.', ":"), "%H:%M").ok()?;
        Local
            .from_local_datetime(&date.and_time(time))
            .earliest()
            .map(|t| t.with_timezone(&Utc))
    }

    /// Whether the draft can be started or planned like this.
    pub fn show(&mut self, ui: &mut Ui) -> bool {
        widgets::section(ui, "Start");
        ui.radio_value(&mut self.later, false, "Now");
        ui.radio_value(&mut self.later, true, "At a set time");
        if !self.later {
            return true;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Date");
            ui.add(
                widgets::field(&mut self.date)
                    .hint_text("2027-04-02")
                    .desired_width(110.0),
            );
            ui.label("Time");
            ui.add(
                widgets::field(&mut self.time)
                    .hint_text("20:00")
                    .desired_width(60.0),
            );
        });
        let given = self.get();
        let coming = given.is_some_and(|t| t > Utc::now());
        match given {
            Some(t) if coming => {
                widgets::muted(ui, &format!("{}, in your time zone.", local(t)));
            }
            Some(_) => widgets::error(ui, "That time has already passed."),
            None if self.date.trim().len() >= 10 && self.time.trim().len() >= 4 => {
                widgets::error(ui, "Write the time like 2027-04-02 and 20:00");
            }
            None => {}
        }
        widgets::muted(
            ui,
            "The participants are told the time, and reminded an hour before. Those who have joined by then \
             take part.",
        );
        coming
    }
}

/// A box with the countdown, and what `more` adds to it.
pub fn panel<R>(ui: &mut Ui, title: &str, starts_at: DateTime<Utc>, more: impl FnOnce(&mut Ui) -> R) -> R {
    let white = |text: String| RichText::new(text).color(Color32::WHITE);
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    egui::Frame::new()
        .fill(theme::INFO)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(white(title.to_owned()).strong().size(16.0));
            ui.label(white(countdown(seconds_to(starts_at))).strong().size(30.0));
            ui.label(white(local(starts_at)).size(14.0));
            more(ui)
        })
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_time() {
        let of = |date: &str, time: &str| {
            StartTime {
                later: true,
                date: date.into(),
                time: time.into(),
            }
            .get()
        };
        let t = of("2027-04-02", "20:00").unwrap();
        assert_eq!(of(" 2027-04-02 ", "20.00"), Some(t));
        // And back
        let again = StartTime::at(t);
        assert_eq!(
            (again.date.as_str(), again.time.as_str()),
            ("2027-04-02", "20:00")
        );
        assert_eq!(of("2027-04-02", "25:00"), None);
        assert_eq!(of("2 april", "20:00"), None);
    }
}
