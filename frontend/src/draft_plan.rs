//! The time that a draft starts by itself.

use crate::calendar;
use crate::status::{countdown, local, seconds_to};
use crate::theme;
use crate::widgets;
use chrono::{DateTime, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use egui::{Color32, RichText, Ui};

/// When to start, as the owner writes it.
pub struct StartTime {
    pub later: bool,
    /// Otherwise the draft waits for the owner to start it.
    pub automatic: bool,
    /// As written, or from the calendar.
    date: String,
    /// Any day in the month that is shown.
    month: NaiveDate,
    time: String,
    /// The list of times is open.
    listed: bool,
}

impl Default for StartTime {
    fn default() -> Self {
        Self {
            later: false,
            automatic: true,
            date: String::new(),
            month: Local::now().date_naive(),
            time: "20:00".into(),
            listed: false,
        }
    }
}

impl StartTime {
    pub fn at(time: DateTime<Utc>, automatic: bool) -> Self {
        let local = time.with_timezone(&Local);
        Self {
            later: true,
            automatic,
            date: local.date_naive().to_string(),
            month: local.date_naive(),
            time: local.format("%H:%M").to_string(),
            listed: false,
        }
    }

    fn day(&self) -> Option<NaiveDate> {
        self.date.trim().parse().ok()
    }

    fn clock(&self) -> Option<NaiveTime> {
        NaiveTime::parse_from_str(&self.time.trim().replace('.', ":"), "%H:%M").ok()
    }

    /// Every quarter of the day to choose from. Any other time can be written.
    fn times(&mut self, ui: &mut Ui) {
        let now = self.clock();
        let list = egui::ComboBox::from_id_salt("times")
            .selected_text("Choose")
            .width(90.0)
            .height(260.0)
            .show_ui(ui, |ui| {
                for minutes in (0..24 * 60).step_by(15) {
                    let text = format!("{:02}:{:02}", minutes / 60, minutes % 60);
                    // The latest one that is not after the time in the field
                    let near = now.is_some_and(|t| (t.hour() * 60 + t.minute()) / 15 * 15 == minutes);
                    let exact = near && now.is_some_and(|t| t.minute() % 15 == 0);
                    let row = ui.selectable_label(exact, &text);
                    if near && !self.listed {
                        row.scroll_to_me(Some(egui::Align::Center));
                    }
                    if row.clicked() {
                        self.time = text;
                    }
                }
            });
        self.listed = list.inner.is_some();
    }

    /// None while it is not a time, or one that a clock change leaves out.
    pub fn get(&self) -> Option<DateTime<Utc>> {
        let time = self.clock()?;
        Local
            .from_local_datetime(&self.day()?.and_time(time))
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
        ui.horizontal(|ui| {
            ui.label("Date");
            let field = widgets::field(&mut self.date)
                .hint_text("2027-04-02")
                .desired_width(110.0);
            if ui.add(field).changed() {
                if let Some(day) = self.day() {
                    self.month = day;
                }
            }
        });
        let mut day = self.day();
        if calendar::show(ui, &mut self.month, &mut day, Local::now().date_naive()) {
            self.date = day.map_or(String::new(), |d| d.to_string());
        }
        ui.horizontal(|ui| {
            ui.label("Time");
            ui.add(
                widgets::field(&mut self.time)
                    .hint_text("20:00")
                    .desired_width(60.0),
            );
            self.times(ui);
        });
        let given = self.get();
        let coming = given.is_some_and(|t| t > Utc::now());
        match given {
            Some(t) if coming => {
                widgets::muted(ui, &format!("{}, in your time zone.", local(t)));
            }
            Some(_) => widgets::error(ui, "That time has already passed."),
            None if self.date.trim().is_empty() => widgets::muted(ui, "Click the day, or write it."),
            // Not while it is being written
            None if self.day().is_none() && self.date.trim().len() < 10 => {}
            None if self.day().is_none() => widgets::error(ui, "Write the date like 2027-04-02"),
            None if self.time.trim().len() < 4 => {}
            None => widgets::error(ui, "Write the time like 20:00"),
        }
        ui.add_space(4.0);
        ui.radio_value(
            &mut self.automatic,
            true,
            "The draft starts by itself at that time",
        );
        ui.radio_value(&mut self.automatic, false, "It waits until I start it");
        widgets::muted(
            ui,
            "The participants are told the time, and reminded an hour before. Those who have joined by then \
             take part.",
        );
        coming
    }
}

/// A box with the countdown, and what `more` adds to it. `place` is said where
/// several tournaments are shown.
pub fn panel<R>(
    ui: &mut Ui,
    place: &str,
    starts_at: DateTime<Utc>,
    automatic: bool,
    more: impl FnOnce(&mut Ui) -> R,
) -> R {
    let white = |text: String| RichText::new(text).color(Color32::WHITE);
    let left = seconds_to(starts_at);
    // One that starts by itself does so within seconds
    let waits = !automatic && left <= 0;
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    egui::Frame::new()
        .fill(if waits { theme::warn() } else { theme::info() })
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            let title = if waits {
                "It is time for the draft"
            } else {
                "The draft starts in"
            };
            ui.label(white(format!("{title}{place}")).strong().size(16.0));
            if !waits {
                ui.label(white(countdown(left)).strong().size(30.0));
            }
            ui.label(white(local(starts_at)).size(14.0));
            if !automatic {
                ui.label(white("The owner of the tournament starts it.".into()).size(14.0));
            }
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
                ..Default::default()
            }
            .get()
        };
        let t = of("2027-04-02", "20:00").unwrap();
        assert_eq!(of(" 2027-04-02 ", " 20.00 "), Some(t));
        // And back
        let again = StartTime::at(t, true);
        assert_eq!(again.date, "2027-04-02");
        // Not only quarters
        assert!(of("2027-04-02", "20:10") > Some(t));
        assert_eq!(again.time, "20:00");
        assert_eq!(of("2027-04-02", "25:00"), None);
        assert_eq!(of("", "20:00"), None);
    }
}
