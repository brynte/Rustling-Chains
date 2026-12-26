//! How a competition went for everyone: the winner and what stood out.

use crate::api::Load;
use crate::league::{Report, Star};
use crate::links;
use crate::route::Route;
use crate::theme;
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};

pub struct ReportPage {
    tournament: i32,
    competition: i32,
    report: Load<Report>,
}

impl ReportPage {
    pub fn new(cx: &Cx, tournament: i32, competition: i32) -> Self {
        let path = format!("/fantasy-tournament/{tournament}/competition/{competition}/report");
        Self {
            tournament,
            competition,
            report: Load::new(cx.api.get(&path)),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.report.poll(cx.api);
        let mut go = None;
        widgets::loaded(ui, &self.report, |ui, r| {
            ui.heading(format!("Report: {}", r.competition));
            let results = Route::Scores {
                tournament: self.tournament,
                competition: self.competition,
            };
            if links::page(ui, "All results", results) {
                go = Some(results);
            }
            for (i, l) in r.lines.iter().enumerate() {
                let climb = match l.climb {
                    0 => "same place as before".to_owned(),
                    n if n > 0 => format!("up {n}"),
                    n => format!("down {}", -n),
                };
                let under = format!("{} in the standings with {} · {climb}", place(l.rank), l.total);
                let score = RichText::new(l.score.to_string())
                    .size(18.0)
                    .color(theme::accent());
                let title = format!("{}. {}", i + 1, l.user.name);
                if widgets::row(ui, &title, &under, Some(score)).clicked() {
                    go = Some(Route::Picks {
                        tournament: self.tournament,
                        user: l.user.id,
                    });
                }
            }
            for (title, star, what) in [
                ("Best pick", &r.best_pick, "gave"),
                ("Best captain", &r.best_captain, "gave"),
                ("Best on a bench", &r.best_on_bench, "would have given"),
            ] {
                if let Some(player) = star.as_ref().and_then(|s| show(ui, cx, title, s, what)) {
                    go = Some(Route::Player {
                        tournament: self.tournament,
                        player,
                    });
                }
            }
            if let Some(l) = &r.biggest_climb {
                widgets::section(ui, "Biggest climb");
                ui.label(format!(
                    "{} went up {} to {} place.",
                    l.user.name,
                    if l.climb == 1 {
                        "one place".to_owned()
                    } else {
                        format!("{} places", l.climb)
                    },
                    place(l.rank)
                ));
            }
        });
        if go.is_some() {
            *cx.go = go;
        }
    }
}

/// "1st", "2nd"
fn place(n: usize) -> String {
    let end = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{end}")
}

/// Returns the player when clicked.
fn show(ui: &mut Ui, cx: &Cx, title: &str, s: &Star, what: &str) -> Option<i32> {
    widgets::section(ui, title);
    let points = RichText::new(s.score.to_string())
        .size(18.0)
        .color(theme::accent());
    let under = format!("{what} {} {} points", s.user.name, s.score);
    widgets::player_row(ui, cx.api, s.player.id, &s.player.name, &under, Some(points))
        .clicked()
        .then_some(s.player.id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn places() {
        let all: Vec<_> = [1, 2, 3, 4, 11, 12, 21, 112].map(super::place).into();
        assert_eq!(all, ["1st", "2nd", "3rd", "4th", "11th", "12th", "21st", "112th"]);
    }
}
