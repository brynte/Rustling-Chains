//! Secret bids for free players.

use crate::api::{Load, Submit};
use crate::details::Who;
use crate::league::{Bid, Bids, Registered};
use crate::player_order::PlayerOrder;
use crate::portrait::portrait;
use crate::rosters::{name, Rosters};
use crate::route::Route;
use crate::status::{countdown, local, seconds_to};
use crate::theme;
use crate::types::{Division, PoolPlayer};
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};
use serde_json::json;

const LISTED: usize = 40;

struct New {
    player: PoolPlayer,
    amount: i32,
    drops: Option<i32>,
    submit: Submit,
}

pub struct BidsPage {
    id: i32,
    bids: Load<Bids>,
    players: Load<Vec<PoolPlayer>>,
    registered: Load<Option<Registered>>,
    rosters: Rosters,
    search: String,
    division: Option<Division>,
    order: PlayerOrder,
    new: Option<New>,
    withdraw: Submit,
    fetched: f64,
}

impl BidsPage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        let t = format!("/fantasy-tournament/{id}");
        Self {
            id,
            bids: Load::new(cx.api.get(&format!("{t}/bids"))),
            players: Load::new(cx.api.get(&format!("{t}/draft/players"))),
            registered: Load::new(cx.api.get(&format!("{t}/registered"))),
            rosters: Rosters::new(cx, id),
            search: String::new(),
            division: None,
            order: PlayerOrder::default(),
            new: None,
            withdraw: Submit::default(),
            fetched: 0.0,
        }
    }

    fn path(&self) -> String {
        format!("/fantasy-tournament/{}/bids", self.id)
    }

    fn reload(&mut self, cx: &Cx) {
        self.bids.update(cx.api.get(&self.path()));
        self.rosters.reload(cx);
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.bids.poll(cx.api);
        self.players.poll(cx.api);
        self.registered.poll(cx.api);
        self.rosters.poll(cx);
        if self.withdraw.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "The bid is withdrawn");
            self.reload(cx);
        }
        let now = ui.input(|i| i.time);
        if self.fetched == 0.0 {
            self.fetched = now;
        } else if now - self.fetched > 60.0 {
            self.fetched = now;
            self.reload(cx);
        }
        ui.heading("Bids for free players");
        let Some(bids) = self.bids.ok().cloned() else {
            return widgets::loaded(ui, &self.bids, |_, _| {});
        };
        let left = bids
            .money
            .iter()
            .find(|m| m.user.id == cx.me)
            .map_or(0, |m| m.left);
        head(ui, &bids, left);
        if let Some(e) = &self.withdraw.error {
            widgets::error(ui, e);
        }

        widgets::section(ui, "Your bids");
        if bids.mine.is_empty() {
            widgets::muted(ui, "None yet. Only you see them until they are decided.");
        }
        for b in &bids.mine {
            widgets::card(ui, |ui| {
                ui.horizontal(|ui| {
                    portrait(ui, cx.api, b.player.id, 40.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ready = !self.withdraw.busy();
                        if ui.add_enabled(ready, egui::Button::new("Withdraw")).clicked() {
                            let path = format!("{}/{}", self.path(), b.id);
                            self.withdraw.start(cx.api.delete(&path));
                        }
                        ui.label(
                            RichText::new(b.amount.to_string())
                                .size(18.0)
                                .color(theme::accent()),
                        );
                        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add(egui::Label::new(RichText::new(&b.player.name).strong()).truncate());
                            if let Some(d) = &b.drops {
                                let text = format!("Instead of {}", d.name);
                                ui.add(egui::Label::new(RichText::new(text).small()).truncate());
                            }
                        });
                    });
                });
            });
        }

        self.free(ui, cx);

        widgets::section(ui, "What everyone has left");
        for m in &bids.money {
            ui.label(format!("{}: {}", m.user.name, m.left));
        }
        widgets::section(ui, "Decided");
        if bids.decided.is_empty() {
            widgets::muted(ui, "Nothing yet. Then everyone's bids are shown here.");
        }
        for b in &bids.decided {
            if decided(ui, cx, self.id, b) {
                *cx.go = Some(Route::Player {
                    tournament: self.id,
                    player: b.player.id,
                });
            }
        }
        self.dialog(ui.ctx(), cx, left);
    }

    fn free(&mut self, ui: &mut Ui, cx: &mut Cx) {
        widgets::section(ui, "Free players");
        if let Some(e) = self.rosters.error() {
            widgets::error(ui, e);
        }
        let Some(players) = self.players.ok().filter(|_| self.rosters.ready()) else {
            return widgets::loaded(ui, &self.players, |ui, _| {
                ui.spinner();
            });
        };
        ui.horizontal_wrapped(|ui| {
            ui.add(
                widgets::field(&mut self.search)
                    .hint_text("Search name or number")
                    .desired_width(200.0),
            );
            // The list has only those of the tournament's divisions
            let there = |d: &Division| players.iter().any(|p| p.division == *d);
            if Division::ALL.iter().all(there) {
                ui.selectable_value(&mut self.division, None, "All");
                for d in Division::ALL {
                    ui.selectable_value(&mut self.division, Some(d), d.label());
                }
            }
        });
        self.order.show(ui, players);
        let words: Vec<String> = self
            .search
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let registered = self.registered.ok().and_then(|r| r.as_ref());
        let mut seen = std::collections::HashSet::new();
        let mut hits = self
            .order
            .sorted(players)
            .into_iter()
            .filter(|p| self.division.is_none_or(|d| d == p.division) && p.matches(&words))
            .filter(|p| !self.rosters.is_taken(p.pdga_number))
            // Whoever plays in several divisions is there once for each
            .filter(|p| seen.insert(p.pdga_number));
        for p in hits.by_ref().take(LISTED) {
            let mark = registered.map_or("", |r| r.mark(p.pdga_number, Some(p.division)));
            let under = format!("{}{mark}", self.order.about(p));
            let bid = RichText::new("Bid").color(theme::accent()).strong();
            if widgets::player_row(ui, cx.api, p.pdga_number, &p.name, &under, Some(bid)).clicked() {
                self.new = Some(New {
                    player: p.clone(),
                    amount: 1,
                    drops: None,
                    submit: Submit::default(),
                });
            }
        }
        if hits.next().is_some() {
            widgets::muted(
                ui,
                &format!("The first {LISTED} are shown. Search to find others."),
            );
        }
    }

    fn dialog(&mut self, ctx: &egui::Context, cx: &mut Cx, left: i32) {
        let path = self.path();
        let tournament = self.id;
        let Some(new) = &mut self.new else { return };
        if new.submit.poll(cx.api) {
            cx.toasts.add(ctx, "The bid is in");
            self.new = None;
            self.reload(cx);
            return;
        }
        let mine = self.rosters.of(cx.me);
        let ((send, cancel), close) = widgets::dialog(ctx, "Bid", |ui| {
            let who = Who {
                link: false,
                ..cx.who(tournament, new.player.pdga_number, "bid")
            };
            let mut right = 0.0;
            let line = ui.horizontal(|ui| {
                who.portrait(ui, 56.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&new.player.name).strong().size(18.0));
                    widgets::muted(ui, &new.player.about());
                });
                right = who.arrow(ui);
            });
            who.show(ui, line.response.rect, right);
            ui.horizontal(|ui| {
                ui.label("Your bid");
                ui.add(egui::DragValue::new(&mut new.amount).range(0..=left.max(0)));
                widgets::muted(ui, &format!("of {left}"));
            });
            ui.label("Who leaves your roster if you win?");
            let of = |number: i32| {
                mine.iter()
                    .find(|p| p.pdga_number == number)
                    .map_or("?".to_owned(), name)
            };
            egui::ComboBox::from_id_salt("drops")
                .selected_text(new.drops.map_or("Nobody, I have an empty slot".to_owned(), of))
                .width(280.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut new.drops, None, "Nobody, I have an empty slot");
                    for p in mine {
                        ui.selectable_value(&mut new.drops, Some(p.pdga_number), name(p));
                    }
                });
            widgets::muted(ui, "A new bid for the same player replaces the old one.");
            if let Some(e) = &new.submit.error {
                widgets::error(ui, e);
            }
            widgets::dialog_buttons(ui, "Bid", true, new.submit.busy())
        });
        if send {
            let body = json!({
                "pdga_number": new.player.pdga_number,
                "amount": new.amount,
                "drops": new.drops,
            });
            new.submit.start(cx.api.post(&path, Some(&body)));
        } else if (cancel || close) && !new.submit.busy() {
            self.new = None;
        }
    }
}

fn head(ui: &mut Ui, bids: &Bids, left: i32) {
    egui::Frame::new()
        .fill(theme::info())
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            let white = |text: String| RichText::new(text).color(egui::Color32::WHITE);
            match bids.decided_next {
                Some(at) => {
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                    ui.label(white("The bids are decided in".into()).strong().size(16.0));
                    ui.label(white(countdown(seconds_to(at))).strong().size(30.0));
                    ui.label(white(local(at)).size(14.0));
                }
                None => {
                    ui.label(white("The bids wait until the competition is over".into()).strong());
                }
            }
            ui.label(white(format!("You have {left} of {} left.", bids.rules.budget)).strong());
        });
}

/// True when the player is clicked.
fn decided(ui: &mut Ui, cx: &Cx, tournament: i32, b: &Bid) -> bool {
    let won = b.status == "won";
    let mut clicked = false;
    ui.horizontal_wrapped(|ui| {
        clicked = widgets::player(ui, cx.api, tournament, b.player.id, &b.player.name);
        let mut text = if won {
            format!("to {} for {}", b.user.name, b.amount)
        } else {
            format!("{} bid {}", b.user.name, b.amount)
        };
        if let Some(d) = b.drops.as_ref().filter(|_| won) {
            text += &format!(", instead of {}", d.name);
        }
        if let Some(reason) = &b.reason {
            text += &format!(" · {reason}");
        }
        if let Some(at) = b.decided_at {
            text += &format!(" · {}", at.with_timezone(&chrono::Local).format("%-d %B"));
        }
        if won {
            ui.label(text);
        } else {
            widgets::muted(ui, &text);
        }
    });
    clicked
}
