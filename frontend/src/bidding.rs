//! What to bid in an auction: a few raises to click, or an amount of one's own.

use std::ops::RangeInclusive;

use egui::{RichText, Ui};

use crate::widgets;

/// An amount that is being written.
#[derive(Default)]
pub struct Amount {
    text: String,
}

impl Amount {
    pub fn new(amount: i32) -> Self {
        Self {
            text: amount.to_string(),
        }
    }

    pub fn clear(&mut self) {
        self.text.clear();
    }

    /// The amount, or what is wrong with it. An empty field is not wrong yet.
    pub fn read(&self, allowed: &RangeInclusive<i32>) -> Result<i32, Option<String>> {
        let text: String = self.text.chars().filter(|c| !c.is_whitespace()).collect();
        if text.is_empty() {
            return Err(None);
        }
        let Ok(amount) = text.parse::<i64>() else {
            return Err(Some("Write the bid in whole numbers.".into()));
        };
        if amount < i64::from(*allowed.start()) {
            return Err(Some(format!("Bid at least {}.", allowed.start())));
        }
        if amount > i64::from(*allowed.end()) {
            return Err(Some(format!("You can bid at most {}.", allowed.end())));
        }
        Ok(amount as i32)
    }

    fn field(&mut self, ui: &mut Ui, hint: String) -> egui::Response {
        // Its own id, or the next field would get the focus when this one is gone
        let field = widgets::field(&mut self.text)
            .id(egui::Id::new("own bid"))
            .hint_text(hint)
            .char_limit(9)
            .desired_width(90.0);
        ui.add(field)
    }

    /// For the first bid on a player. The bid, if it can be sent.
    pub fn first(&mut self, ui: &mut Ui, max: i32) -> Option<i32> {
        let allowed = 1..=max;
        ui.add_space(4.0);
        ui.label(RichText::new("Your first bid").strong());
        widgets::muted(
            ui,
            &format!("From 1 to {max}. You get the player for it if nobody bids more."),
        );
        ui.horizontal_wrapped(|ui| {
            for amount in [1, 5, 10, 25].into_iter().filter(|a| *a <= max) {
                let chosen = self.read(&allowed) == Ok(amount);
                if ui.selectable_label(chosen, amount.to_string()).clicked() {
                    *self = Self::new(amount);
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Or another amount:");
            self.field(ui, "1".into());
        });
        self.problem(ui, &allowed);
        self.read(&allowed).ok()
    }

    fn problem(&self, ui: &mut Ui, allowed: &RangeInclusive<i32>) {
        if let Err(Some(e)) = self.read(allowed) {
            widgets::error(ui, &e);
        }
    }

    /// For a higher bid than `now`. Gives the bid that was made.
    pub fn raise(&mut self, ui: &mut Ui, now: i32, max: i32, money: Option<i32>, busy: bool) -> Option<i32> {
        let allowed = now + 1..=max;
        let mut send = None;
        widgets::card(ui, |ui| {
            ui.label(RichText::new(format!("You can bid {} to {max}", now + 1)).strong());
            if let Some(money) = money {
                let kept = if money > max {
                    ", and 1 is kept for each other empty slot"
                } else {
                    ""
                };
                widgets::muted(ui, &format!("You have {money} left{kept}."));
            }
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for amount in raises(now, max) {
                        let text = format!("Raise by {} to {amount}", amount - now);
                        if ui.button(text).clicked() {
                            send = Some(amount);
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("Or another amount:");
                    let field = self.field(ui, (now + 1).to_string());
                    let entered = widgets::entered(ui, &field);
                    let own = self.read(&allowed).ok();
                    let text = own.map_or("Bid".to_owned(), |own| format!("Bid {own}"));
                    let clicked = ui
                        .add_enabled(own.is_some(), widgets::primary_button(&text))
                        .clicked();
                    if clicked || entered {
                        send = own.or(send);
                    }
                });
            });
            self.problem(ui, &allowed);
        });
        send
    }
}

/// The bids to click: 1, 5 and 10 more, as far as the money goes.
fn raises(now: i32, max: i32) -> Vec<i32> {
    [1, 5, 10]
        .into_iter()
        .map(|more| now + more)
        .filter(|amount| *amount <= max)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_amount() {
        let read = |text: &str| Amount { text: text.into() }.read(&(13..=1200));
        assert_eq!(read(""), Err(None));
        assert_eq!(read(" 1 000 "), Ok(1000));
        assert_eq!(read("13"), Ok(13));
        assert_eq!(read("12"), Err(Some("Bid at least 13.".into())));
        assert_eq!(read("-5"), Err(Some("Bid at least 13.".into())));
        assert_eq!(read("999999999"), Err(Some("You can bid at most 1200.".into())));
        assert!(read("12,5").is_err_and(|e| e.is_some()));
    }

    #[test]
    fn raises_within_the_money() {
        assert_eq!(raises(12, 100), [13, 17, 22]);
        assert_eq!(raises(12, 17), [13, 17]);
        assert_eq!(raises(12, 13), [13]);
    }
}
