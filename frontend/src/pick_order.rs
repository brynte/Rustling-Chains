//! Every pick of a draft in the order it was made, and who made it.

use crate::details::Who;
use crate::theme;
use crate::widgets;
use egui::{Align, Color32, Label, Layout, RichText, Ui};

pub struct Row<'a> {
    pub golfer: Who<'a>,
    pub name: &'a str,
    /// The division, and what else there is to tell.
    pub about: String,
    pub who: String,
    pub mine: bool,
}

/// The round that a pick is in, when it is the first one there.
fn new_round(pick: usize, teams: Option<usize>) -> Option<usize> {
    let teams = teams.filter(|t| *t > 0)?;
    (pick % teams == 0).then(|| pick / teams + 1)
}

/// `teams` is how many picks there are in a round, or None without rounds.
pub fn show<'a>(ui: &mut Ui, teams: Option<usize>, rows: impl Iterator<Item = Row<'a>>) {
    let mut none = true;
    for (i, row) in rows.enumerate() {
        none = false;
        if let Some(round) = new_round(i, teams) {
            widgets::section(ui, &format!("Round {round}"));
        }
        let line = if row.mine {
            theme::accent()
        } else {
            Color32::TRANSPARENT
        };
        egui::Frame::new()
            .fill(theme::card())
            .stroke(egui::Stroke::new(1.0, line))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut right = 0.0;
                let line = ui.horizontal(|ui| {
                    let number = RichText::new(format!("{:>2}", i + 1)).monospace().strong();
                    ui.label(number.size(18.0).color(theme::accent()));
                    row.golfer.portrait(ui, 36.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        right = row.golfer.arrow(ui);
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add(Label::new(RichText::new(row.name).strong()).truncate());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let who = RichText::new(format!("Picked by {}", row.who)).size(14.0);
                                ui.label(if row.mine { who.color(theme::accent()) } else { who });
                                let about = RichText::new(format!("· {}", row.about)).size(14.0);
                                ui.add(Label::new(about.color(theme::muted())).truncate());
                            });
                        });
                    });
                });
                row.golfer.show(ui, line.response.rect, right);
            });
    }
    if none {
        widgets::muted(ui, "No picks yet.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds() {
        let all: Vec<_> = (0..7).map(|i| new_round(i, Some(3))).collect();
        assert_eq!(all, [Some(1), None, None, Some(2), None, None, Some(3)]);
        assert_eq!((new_round(0, None), new_round(0, Some(0))), (None, None));
    }
}
