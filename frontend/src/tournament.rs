//! One tournament: the trading window, standings, competitions and trades.

use crate::api::{segment, Load, Submit};
use crate::create_dialog::{CreateDialog, Outcome};
use crate::event_picker::EventPicker;
use crate::route::Route;
use crate::settings_dialog::{self, SettingsDialog};
use crate::theme;
use crate::types::{is_placeholder, Competition, ExchangeWindow, Participant, Parts, Tournament};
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
    add: Option<(EventPicker, Submit)>,
    parts: Load<Parts>,
    new_sub: Option<CreateDialog>,
    settings: Option<SettingsDialog>,
    /// Asking whether to remove this sub-tournament.
    remove: Option<Submit>,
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
            parts: Load::new(api.get(&parts_path(id))),
            new_sub: None,
            settings: None,
            remove: None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.tournament.poll(cx.api);
        self.competitions.poll(cx.api);
        self.trades.poll(cx.api);
        self.window.poll(cx.api);
        self.participants.poll(cx.api);
        self.parts.poll(cx.api);

        let owner = self.tournament.ok().is_some_and(|t| t.owner_id == cx.me);
        let sub = self.tournament.ok().is_some_and(|t| t.parent_id.is_some());
        if let Some(parts) = self.parts.ok().filter(|p| !p.subs.is_empty()) {
            ui.horizontal_wrapped(|ui| {
                for part in std::iter::once(&parts.main).chain(&parts.subs) {
                    let here = part.id == self.id;
                    if ui.selectable_label(here, &part.name).clicked() && !here {
                        *cx.go = Some(Route::Tournament(part.id));
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            widgets::loaded(ui, &self.tournament, |ui, t| {
                ui.heading(&t.name);
            });
            if owner {
                if !sub && ui.add(widgets::primary_button("Invite player")).clicked() {
                    self.invite = Some(Default::default());
                }
                if ui.button("Add competition").clicked() {
                    self.add = Some(Default::default());
                }
            }
            if owner && ui.button("Settings").clicked() {
                self.settings = Some(SettingsDialog::new(cx, self.id, sub));
            }
            if ui.button("Points").clicked() {
                *cx.go = Some(Route::Points(self.id));
            }
            if owner && !sub && ui.button("New sub-tournament").clicked() {
                self.new_sub = Some(CreateDialog::new(
                    "New sub-tournament",
                    format!("/fantasy-tournament/{}/sub", self.id),
                ));
            }
            if owner && sub && ui.button("Remove").clicked() {
                self.remove = Some(Submit::default());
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
        self.new_sub_dialog(ui.ctx(), cx);
        self.settings_dialog(ui.ctx(), cx);
        self.remove_dialog(ui.ctx(), cx);
    }

    fn section(&mut self, ui: &mut Ui, cx: &mut Cx, tab: Tab) {
        let id = self.id;
        let owner = self.tournament.ok().is_some_and(|t| t.owner_id == cx.me);
        // A placeholder that the owner has clicked.
        let mut connect = None;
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
                    let mut under = format!("{} · {}", c.start_date, c.level.label());
                    let waiting = is_placeholder(c.competition_id);
                    if waiting {
                        under += " · Placeholder";
                    }
                    let clicked = widgets::row(ui, &c.name, &under, None).clicked();
                    if clicked && waiting && owner {
                        connect = Some(EventPicker::connect(
                            c.competition_id,
                            &c.name,
                            c.level,
                            c.start_date,
                        ));
                    } else if clicked {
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
        if let Some(picker) = connect {
            self.add = Some((picker, Submit::default()));
        }
    }

    fn settings_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some(dialog) = &mut self.settings else {
            return;
        };
        let participants = self.participants.ok().map_or(&[][..], |p| p.as_slice());
        match dialog.show(ctx, cx, participants) {
            settings_dialog::Outcome::Open => return,
            settings_dialog::Outcome::Cancelled => {}
            settings_dialog::Outcome::Saved => {
                cx.toasts.add(ctx, "Saved");
                let id = self.id;
                self.tournament
                    .reload(cx.api.get(&format!("/fantasy-tournament/{id}")));
                self.parts.reload(cx.api.get(&parts_path(id)));
            }
        }
        self.settings = None;
    }

    fn new_sub_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some(create) = &mut self.new_sub else {
            return;
        };
        match create.show(ctx, cx) {
            Outcome::Open => return,
            Outcome::Cancelled => {}
            Outcome::Created => {
                cx.toasts.add(ctx, "Sub-tournament created");
                self.parts.reload(cx.api.get(&parts_path(self.id)));
            }
        }
        self.new_sub = None;
    }

    fn remove_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let main = self.tournament.ok().and_then(|t| t.parent_id);
        let (Some(submit), Some(main)) = (&mut self.remove, main) else {
            return;
        };
        if submit.poll(cx.api) {
            cx.toasts.add(ctx, "Sub-tournament removed");
            self.remove = None;
            *cx.go = Some(Route::Tournament(main));
            return;
        }
        let ((send, cancel), close) = widgets::dialog(ctx, "Remove sub-tournament", |ui| {
            ui.label("Its picks, trades and results are deleted for everyone. This cannot be undone.");
            if let Some(e) = &submit.error {
                widgets::error(ui, e);
            }
            widgets::dialog_buttons(ui, "Remove", true, submit.busy())
        });
        if send {
            submit.start(
                cx.api
                    .delete(&format!("/fantasy-tournament/{main}/sub/{}", self.id)),
            );
        } else if (cancel || close) && !submit.busy() {
            self.remove = None;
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
        let Some((picker, submit)) = &mut self.add else {
            return;
        };
        if submit.poll(cx.api) {
            cx.toasts.add(ctx, "Saved");
            self.competitions.reload(
                cx.api
                    .get(&format!("/fantasy-tournament/{}/competitions", self.id)),
            );
            self.window.reload(cx.api.get(&window_path(self.id, cx.me)));
            self.add = None;
            return;
        }
        picker.poll(ctx, cx.api);
        let added: Vec<i32> = self
            .competitions
            .ok()
            .map_or(Vec::new(), |list| list.iter().map(|c| c.competition_id).collect());
        let ((remove, (send, cancel)), close) = widgets::dialog(ctx, picker.title(), |ui| {
            ui.add_enabled_ui(!submit.busy(), |ui| picker.show(ui, &added));
            let remove = picker.placeholder().is_some_and(|_| {
                ui.separator();
                ui.add_enabled(!submit.busy(), egui::Button::new("Remove placeholder"))
                    .clicked()
            });
            if submit.busy() {
                widgets::muted(ui, "Working. PDGA can take a while to answer…");
            }
            if let Some(e) = &submit.error {
                widgets::error(ui, e);
            }
            let ready = picker.request(self.id).is_some();
            (
                remove,
                widgets::dialog_buttons(ui, picker.button(), ready, submit.busy()),
            )
        });
        if let (true, Some(id)) = (remove, picker.placeholder()) {
            submit.start(
                cx.api
                    .delete(&format!("/fantasy-tournament/{}/placeholder/{id}", self.id)),
            );
        } else if let (true, Some((path, body))) = (send, picker.request(self.id)) {
            submit.start(cx.api.post(&path, Some(&body)));
        } else if (cancel || close) && !submit.busy() {
            self.add = None;
        }
    }
}

fn parts_path(tournament: i32) -> String {
    format!("/fantasy-tournament/{tournament}/parts")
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
