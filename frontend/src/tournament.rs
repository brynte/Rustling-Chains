//! One tournament: the trading window, standings, competitions and trades.

use crate::api::{segment, Load, Submit};
use crate::route::Route;
use crate::theme;
use crate::types::{AddCompetition, Competition, ExchangeWindow, Level, Participant, Tournament};
use crate::widgets::{self, Cx};
use egui::{Color32, RichText, Ui};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Standings,
    Competitions,
    Trades,
}

const TABS: [(Tab, &str); 3] = [
    (Tab::Standings, "Standings"),
    (Tab::Competitions, "Competitions"),
    (Tab::Trades, "Trades"),
];

pub struct TournamentPage {
    id: i32,
    tournament: Load<Tournament>,
    participants: Load<Vec<Participant>>,
    competitions: Load<Vec<Competition>>,
    trades: Load<Vec<String>>,
    window: Load<ExchangeWindow>,
    tab: Tab,
    invite: Option<(String, Submit)>,
    add: Option<(String, Level, Submit)>,
}

impl TournamentPage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        let api = cx.api;
        Self {
            id,
            tournament: Load::new(api.get(&format!("/fantasy-tournament/{id}"))),
            participants: Load::new(api.get(&format!("/fantasy-tournament/{id}/users"))),
            competitions: Load::new(api.get(&format!("/fantasy-tournament/{id}/competitions"))),
            trades: Load::new(api.get(&format!("/fantasy-tournament/{id}/trade-log"))),
            window: Load::new(api.get(&window_path(id, cx.me))),
            tab: Tab::Standings,
            invite: None,
            add: None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.tournament.poll(cx.api);
        self.competitions.poll(cx.api);
        self.trades.poll(cx.api);
        self.window.poll(cx.api);
        self.participants.poll(cx.api);

        let owner = self.tournament.ok().is_some_and(|t| t.owner_id == cx.me);
        ui.horizontal_wrapped(|ui| {
            widgets::loaded(ui, &self.tournament, |ui, t| {
                ui.heading(&t.name);
            });
            if owner {
                if ui.add(widgets::primary_button("Invite player")).clicked() {
                    self.invite = Some(Default::default());
                }
                if ui.button("Add competition").clicked() {
                    self.add = Some((String::new(), Level::Elite, Submit::default()));
                }
            }
        });
        if let Some(window) = self.window.ok() {
            if trading_banner(ui, window) {
                self.window.reload(cx.api.get(&window_path(self.id, cx.me)));
            }
        }
        ui.add_space(4.0);

        if ui.available_width() >= 860.0 {
            ui.columns(3, |columns| {
                for (ui, (tab, name)) in columns.iter_mut().zip(TABS) {
                    // Columns are justified, which would stretch the lines of text.
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.label(RichText::new(name).strong().color(theme::ACCENT));
                        self.section(ui, cx, tab);
                    });
                }
            });
        } else {
            ui.horizontal(|ui| {
                for (tab, name) in TABS {
                    ui.selectable_value(&mut self.tab, tab, name);
                }
            });
            self.section(ui, cx, self.tab);
        }
        self.invite_dialog(ui.ctx(), cx);
        self.add_dialog(ui.ctx(), cx);
    }

    fn section(&self, ui: &mut Ui, cx: &mut Cx, tab: Tab) {
        let id = self.id;
        match tab {
            Tab::Standings => widgets::loaded(ui, &self.participants, |ui, list| {
                let mut list: Vec<_> = list.iter().collect();
                list.sort_by_key(|p| std::cmp::Reverse(p.score));
                for p in list {
                    // Equal scores share a place.
                    let place = 1 + self
                        .participants
                        .ok()
                        .map_or(0, |all| all.iter().filter(|o| o.score > p.score).count());
                    let you = if p.user.id == cx.me {
                        "You · see and change your picks"
                    } else {
                        "See picks"
                    };
                    let title = format!("{place}. {}", p.user.username);
                    let score = RichText::new(p.score.to_string()).size(18.0).color(theme::ACCENT);
                    if widgets::row(ui, &title, you, Some(score)).clicked() {
                        *cx.go = Some(Route::Picks {
                            tournament: id,
                            user: p.user.id,
                        });
                    }
                }
            }),
            Tab::Competitions => widgets::loaded(ui, &self.competitions, |ui, list| {
                if list.is_empty() {
                    widgets::muted(ui, "No competitions yet.");
                }
                for c in list {
                    let under = format!("{} · {}", c.start_date, c.level.label());
                    if widgets::row(ui, &c.name, &under, None).clicked() {
                        *cx.go = Some(Route::Scores {
                            tournament: id,
                            competition: c.competition_id,
                        });
                    }
                }
            }),
            Tab::Trades => widgets::loaded(ui, &self.trades, |ui, list| {
                if list.is_empty() {
                    widgets::muted(ui, "No trades yet.");
                }
                for (i, trade) in list.iter().enumerate() {
                    if i > 0 {
                        ui.separator();
                    }
                    ui.add(egui::Label::new(RichText::new(trade).size(14.0)).wrap());
                }
            }),
        }
    }

    fn invite_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some((name, submit)) = &mut self.invite else {
            return;
        };
        if submit.poll(cx.api) {
            cx.toasts.add(ctx, format!("{} is invited", name.trim()));
            self.invite = None;
            return;
        }
        let ((send, cancel), close) = widgets::dialog(ctx, "Invite player", |ui| {
            ui.label("Username");
            let field = ui.add(widgets::field(name).desired_width(f32::INFINITY));
            if name.is_empty() && ui.memory(|m| m.focused().is_none()) {
                field.request_focus();
            }
            if let Some(e) = &submit.error {
                widgets::error(ui, e);
            }
            let ready = !name.trim().is_empty();
            let (ok, cancel) = widgets::dialog_buttons(ui, "Invite", ready, submit.busy());
            (
                ok || (ready && !submit.busy() && widgets::entered(ui, &field)),
                cancel,
            )
        });
        if send {
            submit.start(cx.api.post(
                &format!("/fantasy-tournament/{}/invite/{}", self.id, segment(name.trim())),
                None::<&()>,
            ));
        } else if (cancel || close) && !submit.busy() {
            self.invite = None;
        }
    }

    fn add_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some((number, level, submit)) = &mut self.add else {
            return;
        };
        if submit.poll(cx.api) {
            cx.toasts.add(ctx, "Competition added");
            self.competitions.reload(
                cx.api
                    .get(&format!("/fantasy-tournament/{}/competitions", self.id)),
            );
            self.window.reload(cx.api.get(&window_path(self.id, cx.me)));
            self.add = None;
            return;
        }
        let parsed = number.trim().parse::<u32>().ok();
        let ((send, cancel), close) = widgets::dialog(ctx, "Add competition", |ui| {
            ui.label("PDGA event number");
            let field = ui.add(
                widgets::field(number)
                    .hint_text("e.g. 78195")
                    .desired_width(f32::INFINITY),
            );
            if number.is_empty() && ui.memory(|m| m.focused().is_none()) {
                field.request_focus();
            }
            widgets::muted(
                ui,
                "The number last in the address of the event's page on pdga.com.",
            );
            ui.horizontal_wrapped(|ui| {
                for l in Level::ALL {
                    ui.selectable_value(level, l, l.label());
                }
            });
            if parsed.is_none() && !number.trim().is_empty() {
                widgets::error(ui, "Only digits, please");
            }
            if submit.busy() {
                widgets::muted(ui, "Fetching from PDGA. This can take a while…");
            }
            if let Some(e) = &submit.error {
                widgets::error(ui, e);
            }
            widgets::dialog_buttons(ui, "Add", parsed.is_some(), submit.busy())
        });
        if let (true, Some(competition_id)) = (send, parsed) {
            submit.start(cx.api.post(
                &format!("/fantasy-tournament/{}/competition/add", self.id),
                Some(&AddCompetition {
                    competition_id,
                    level: *level,
                }),
            ));
        } else if (cancel || close) && !submit.busy() {
            self.add = None;
        }
    }
}

pub fn window_path(tournament: i32, user: i32) -> String {
    format!("/fantasy-tournament/{tournament}/user/{user}/exchange_window")
}

/// Says whether picks can be changed. True when the countdown has just ended,
/// so that the status should be fetched again.
pub fn trading_banner(ui: &mut Ui, window: &ExchangeWindow) -> bool {
    let mut ended = false;
    let (color, text) = match window {
        ExchangeWindow::AllowedToExchange => (theme::GOOD, "Your trading window is open".to_owned()),
        ExchangeWindow::Closed => (
            theme::BAD,
            "Ongoing competition: all trades are closed".to_owned(),
        ),
        ExchangeWindow::NotScheduled => (
            theme::INFO,
            "No trading window yet: it depends on the competitions".to_owned(),
        ),
        ExchangeWindow::AllowedToReorder { window_opens_at } => {
            let left = window_opens_at
                .signed_duration_since(chrono::Utc::now())
                .num_seconds();
            if left <= 0 {
                // Ask again now and then until the server agrees.
                let id = egui::Id::new("window_refetch");
                let now = ui.input(|i| i.time);
                let last = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(f64::MIN);
                if now - last > 10.0 {
                    ui.data_mut(|d| d.insert_temp(id, now));
                    ended = true;
                }
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
            (
                theme::INFO,
                format!("Your trading window opens in {}", countdown(left)),
            )
        }
    };
    egui::Frame::new()
        .fill(color)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(text).color(Color32::WHITE));
        });
    ended
}

fn countdown(seconds: i64) -> String {
    let s = seconds.max(0);
    let (days, h, m, s) = (s / 86400, s / 3600 % 24, s / 60 % 60, s % 60);
    if days > 0 {
        format!("{days} d {h:02}:{m:02}:{s:02}")
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::countdown;

    #[test]
    fn counts_down() {
        assert_eq!(countdown(3661), "01:01:01");
        assert_eq!(countdown(90000), "1 d 01:00:00");
        assert_eq!(countdown(-5), "00:00:00");
    }
}
