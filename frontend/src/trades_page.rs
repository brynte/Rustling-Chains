//! Trades that participants offer each other.

use crate::api::{Load, Submit};
use crate::league::{Named, Offer, Registered};
use crate::rosters::{name, Rosters};
use crate::route::Route;
use crate::theme;
use crate::types::Pick;
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};
use serde_json::json;

#[derive(Default)]
struct New {
    to: Option<i32>,
    gives: Vec<i32>,
    wants: Vec<i32>,
    message: String,
    submit: Submit,
}

pub struct TradesPage {
    id: i32,
    offers: Load<Vec<Offer>>,
    rosters: Rosters,
    registered: Load<Option<Registered>>,
    new: Option<New>,
    answer: Submit,
}

impl TradesPage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        let t = format!("/fantasy-tournament/{id}");
        Self {
            id,
            offers: Load::new(cx.api.get(&format!("{t}/trade-offers"))),
            rosters: Rosters::new(cx, id),
            registered: Load::new(cx.api.get(&format!("{t}/registered"))),
            new: None,
            answer: Submit::default(),
        }
    }

    fn path(&self) -> String {
        format!("/fantasy-tournament/{}/trade-offers", self.id)
    }

    fn reload(&mut self, cx: &Cx) {
        self.offers.reload(cx.api.get(&self.path()));
        self.rosters.reload(cx);
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.offers.poll(cx.api);
        self.registered.poll(cx.api);
        self.rosters.poll(cx);
        if self.answer.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Done");
            self.reload(cx);
        }
        ui.heading("Trades between participants");
        if let Some(e) = &self.answer.error {
            widgets::error(ui, e);
        }
        if self.new.is_some() {
            self.form(ui, cx);
        } else if ui.add(widgets::primary_button("Offer a trade")).clicked() {
            self.new = Some(New::default());
        }
        let Some(offers) = self.offers.ok().cloned() else {
            return widgets::loaded(ui, &self.offers, |_, _| {});
        };
        let (open, over): (Vec<_>, Vec<_>) = offers.into_iter().partition(|o| o.status == "open");
        let (to_me, mine): (Vec<_>, Vec<_>) = open.into_iter().partition(|o| o.to.id == cx.me);
        for (title, list, empty) in [
            ("Offers to you", to_me, "None at the moment."),
            ("Your offers", mine, "None at the moment."),
            ("Before", over, "No trades yet."),
        ] {
            widgets::section(ui, title);
            if list.is_empty() {
                widgets::muted(ui, empty);
            }
            for o in list {
                self.offer(ui, cx, &o);
            }
        }
    }

    fn offer(&mut self, ui: &mut Ui, cx: &mut Cx, o: &Offer) {
        widgets::card(ui, |ui| {
            ui.label(RichText::new(format!("{} to {}", o.from.name, o.to.name)).strong());
            for (who, players) in [(&o.from, &o.gives), (&o.to, &o.wants)] {
                if let Some(player) = side(ui, cx, self.id, who, players) {
                    *cx.go = Some(Route::Player {
                        tournament: self.id,
                        player,
                    });
                }
            }
            if !o.message.is_empty() {
                ui.label(format!("\"{}\"", o.message));
            }
            let at = o.created_at.with_timezone(&chrono::Local).format("%-d %B, %H:%M");
            let mut under = at.to_string();
            if o.status != "open" {
                under += &format!(" · {}", o.status);
            }
            ui.label(RichText::new(under).small().color(theme::muted()));
            if o.status != "open" {
                return;
            }
            let base = format!("{}/{}", self.path(), o.id);
            let ready = !self.answer.busy();
            ui.horizontal(|ui| {
                if o.to.id == cx.me {
                    if ui.add_enabled(ready, widgets::primary_button("Accept")).clicked() {
                        self.answer
                            .start(cx.api.post(&format!("{base}/true"), None::<&()>));
                    }
                    if ui.add_enabled(ready, egui::Button::new("Decline")).clicked() {
                        self.answer
                            .start(cx.api.post(&format!("{base}/false"), None::<&()>));
                    }
                } else if o.from.id == cx.me && ui.add_enabled(ready, egui::Button::new("Withdraw")).clicked()
                {
                    self.answer.start(cx.api.delete(&base));
                }
            });
        });
    }

    fn form(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let path = self.path();
        let Some(new) = &mut self.new else { return };
        if new.submit.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "The offer is sent");
            self.new = None;
            self.reload(cx);
            return;
        }
        let registered = self.registered.ok().and_then(|r| r.as_ref());
        let (mut send, mut cancel) = (false, false);
        widgets::card(ui, |ui| {
            ui.label(RichText::new("New offer").strong().color(theme::accent()));
            if let Some(e) = self.rosters.error() {
                widgets::error(ui, e);
            }
            ui.label("With whom?");
            ui.horizontal_wrapped(|ui| {
                for (id, user) in self.rosters.users() {
                    if id != cx.me && ui.selectable_label(new.to == Some(id), user).clicked() {
                        new.to = Some(id);
                        new.wants.clear();
                    }
                }
            });
            if let Some(to) = new.to {
                ui.add_space(4.0);
                ui.label("You give");
                choose(ui, cx, self.rosters.of(cx.me), &mut new.gives, registered);
                ui.add_space(4.0);
                ui.label("You get");
                choose(ui, cx, self.rosters.of(to), &mut new.wants, registered);
                ui.add_space(4.0);
                ui.add(
                    widgets::field(&mut new.message)
                        .hint_text("A message, if you like")
                        .desired_width(f32::INFINITY),
                );
            }
            let same = new.gives.len() == new.wants.len();
            if !same {
                widgets::muted(ui, "Choose as many players from each.");
            }
            if let Some(e) = &new.submit.error {
                widgets::error(ui, e);
            }
            let ready = new.to.is_some() && same && !new.gives.is_empty();
            (send, cancel) = widgets::dialog_buttons(ui, "Send the offer", ready, new.submit.busy());
        });
        if send {
            let body = json!({
                "to": new.to, "gives": new.gives, "wants": new.wants, "message": new.message.trim(),
            });
            new.submit.start(cx.api.post(&path, Some(&body)));
        } else if cancel {
            self.new = None;
        }
    }
}

/// What one of them gives. Returns the player that is clicked.
fn side(ui: &mut Ui, cx: &Cx, tournament: i32, who: &Named, players: &[Named]) -> Option<i32> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        widgets::muted(ui, &format!("{} gives", who.name));
        for p in players {
            if widgets::player(ui, cx.api, tournament, p.id, &p.name) {
                clicked = Some(p.id);
            }
        }
    });
    clicked
}

fn choose(ui: &mut Ui, cx: &Cx, picks: &[Pick], chosen: &mut Vec<i32>, registered: Option<&Registered>) {
    if picks.is_empty() {
        widgets::muted(ui, "No players.");
    }
    for p in picks {
        ui.horizontal(|ui| {
            let mut on = chosen.contains(&p.pdga_number);
            if ui.checkbox(&mut on, "").changed() {
                if on {
                    chosen.push(p.pdga_number);
                } else {
                    chosen.retain(|n| *n != p.pdga_number);
                }
            }
            crate::portrait::portrait(ui, cx.api, p.pdga_number, 28.0);
            ui.label(name(p));
            let division = p.division.map_or("", |d| d.label());
            let mark = registered.map_or("", |r| r.mark(p.pdga_number, p.division));
            widgets::muted(ui, &format!("{division}{mark}"));
        });
    }
}
