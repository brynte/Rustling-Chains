//! One tournament: the trading window, standings, competitions and trades.

use crate::api::{Api, Load, Submit};
use crate::create_dialog::{CreateDialog, Outcome};
use crate::event_picker::EventPicker;
use crate::invite_dialog::InviteDialog;
use crate::league::Board;
use crate::list_dialog::{self, ListDialog};
use crate::live::{self, Ticker};
use crate::notice::{self, NoticeDialog};
use crate::route::Route;
use crate::settings_dialog::{self, SettingsDialog};
use crate::status;
use crate::theme;
use crate::types::{is_placeholder, Competition, Participant, Parts, Tournament, TournamentStatus};
use crate::widgets::{self, Ask, Cx};
use egui::{RichText, Ui};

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
    live: Ticker,
    tournament: Load<Tournament>,
    participants: Load<Vec<Participant>>,
    competitions: Load<Vec<Competition>>,
    trades: Load<Vec<String>>,
    status: Load<TournamentStatus>,
    /// Also of the other parts of the tournament.
    all: Load<Vec<TournamentStatus>>,
    tab: Tab,
    invite: Option<InviteDialog>,
    add: Option<(EventPicker, Submit)>,
    /// Adding all of a ready-made list.
    list: Option<ListDialog>,
    parts: Load<Parts>,
    new_sub: Option<CreateDialog>,
    settings: Option<SettingsDialog>,
    /// Asking whether to remove this sub-tournament.
    remove: Option<Submit>,
    board: Load<Board>,
    notice: Option<NoticeDialog>,
}

impl TournamentPage {
    /// Something has happened to a trading window.
    pub fn refresh(&mut self, api: &Api) {
        self.status.reload(api.get(&status_path(self.id)));
        self.all.reload(api.get("/me/status"));
        self.board.update(api.get(&board_path(self.id)));
    }

    pub fn competition_added(&mut self, api: &Api) {
        self.competitions
            .reload(api.get(&format!("/fantasy-tournament/{}/competitions", self.id)));
        self.refresh(api);
    }

    pub fn new(cx: &Cx, id: i32) -> Self {
        let api = cx.api;
        Self {
            id,
            live: Ticker::new(api, id),
            tournament: Load::new(api.get(&format!("/fantasy-tournament/{id}"))),
            participants: Load::new(api.get(&format!("/fantasy-tournament/{id}/users"))),
            competitions: Load::new(api.get(&format!("/fantasy-tournament/{id}/competitions"))),
            trades: Load::new(api.get(&format!("/fantasy-tournament/{id}/trade-log"))),
            status: Load::new(api.get(&status_path(id))),
            all: Load::new(api.get("/me/status")),
            tab: Tab::Standings,
            invite: None,
            add: None,
            list: None,
            parts: Load::new(api.get(&parts_path(id))),
            new_sub: None,
            settings: None,
            remove: None,
            board: Load::new(api.get(&board_path(id))),
            notice: None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.live.poll(ui.ctx(), cx.api) {
            self.participants
                .update(cx.api.get(&format!("/fantasy-tournament/{}/users", self.id)));
        }
        self.tournament.poll(cx.api);
        self.competitions.poll(cx.api);
        self.trades.poll(cx.api);
        self.status.poll(cx.api);
        self.all.poll(cx.api);
        self.participants.poll(cx.api);
        self.parts.poll(cx.api);
        self.board.poll(cx.api);

        let owner = self.tournament.ok().is_some_and(|t| cx.owns(t.owner_id));
        let sub = self.tournament.ok().is_some_and(|t| t.parent_id.is_some());
        if let Some(parts) = self.parts.ok().filter(|p| !p.subs.is_empty()) {
            ui.horizontal_wrapped(|ui| {
                for part in std::iter::once(&parts.main).chain(&parts.subs) {
                    let here = part.id == self.id;
                    let warn = self.all.ok().is_some_and(|all| {
                        all.iter()
                            .any(|s| s.tournament_id == part.id && !s.missing.is_empty())
                    });
                    let name = format!("{}{}", if warn { "⚠ " } else { "" }, part.name);
                    if ui.selectable_label(here, name).clicked() && !here {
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
                    self.invite = Some(InviteDialog::new(cx.api, self.id));
                }
                if ui.button("Add competition").clicked() {
                    self.add = Some(Default::default());
                }
            }
            if owner && ui.button("Settings").clicked() {
                self.settings = Some(SettingsDialog::new(cx, self.id, sub));
            }
            if owner && ui.button("Notice").clicked() {
                let now = self.board.ok().and_then(|b| b.notice.clone());
                self.notice = Some(NoticeDialog::new(now.unwrap_or_default()));
            }
            if owner && !sub && ui.button("New sub-tournament").clicked() {
                self.new_sub = Some(CreateDialog::new(
                    "New sub-tournament",
                    format!("/fantasy-tournament/{}/sub", self.id),
                    self.parts.ok().is_some_and(|p| p.whole_roster),
                ));
            }
            if owner && sub && ui.button("Remove").clicked() {
                self.remove = Some(Submit::default());
            }
            if self.tournament.ok().is_some_and(|t| cx.controls(t.owner_id))
                && ui.link("View as participant").clicked()
            {
                *cx.ask = Some(Ask::ViewAsParticipant);
            }
        });
        self.pages(ui, cx);
        if let Some(board) = self.board.ok() {
            notice::show(ui, board);
        }
        if let Some(status) = self.status.ok().filter(|s| s.member) {
            if let Some(id) = status::draft(ui, status, None) {
                *cx.go = Some(Route::Draft(id));
            }
            if status::warning(ui, status, None, true) {
                *cx.go = Some(Route::Picks {
                    tournament: self.id,
                    user: cx.me,
                });
            }
            status::absent(ui, status, None);
            if status::panel(ui, status) {
                self.status.reload(cx.api.get(&status_path(self.id)));
            }
        }
        if let Some(live) = self.live.any() {
            if let Some(competition) = live::panel(ui, live) {
                *cx.go = Some(Route::Scores {
                    tournament: self.id,
                    competition,
                });
            }
        }
        ui.add_space(4.0);

        if ui.available_width() >= 860.0 {
            ui.columns(3, |columns| {
                for (ui, (tab, name)) in columns.iter_mut().zip(TABS) {
                    // Columns are justified, which would stretch the lines of text.
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.label(RichText::new(name).strong().color(theme::accent()));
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
        self.list_dialog(ui.ctx(), cx);
        self.new_sub_dialog(ui.ctx(), cx);
        self.settings_dialog(ui.ctx(), cx);
        self.remove_dialog(ui.ctx(), cx);
        if self
            .notice
            .as_mut()
            .is_some_and(|d| d.show(ui.ctx(), cx, self.id))
        {
            self.notice = None;
            self.board.reload(cx.api.get(&board_path(self.id)));
        }
    }

    /// The way to the tournament's other pages.
    fn pages(&self, ui: &mut Ui, cx: &mut Cx) {
        let id = self.id;
        let rules = self.status.ok().map(|s| &s.rules);
        let unread = self.board.ok().map_or(0, |b| b.unread);
        ui.horizontal_wrapped(|ui| {
            let mut to = |ui: &mut Ui, text: &str, route| {
                if ui.button(text).clicked() {
                    *cx.go = Some(route);
                }
            };
            // The draft fills the roster where it is
            let roster_in = self.status.ok().map_or(id, |s| s.roster_in);
            to(ui, "Draft", Route::Draft(roster_in));
            if rules.is_some_and(|r| r.bids.is_some()) {
                to(ui, "Bids", Route::Bids(id));
            }
            if rules.is_some_and(|r| r.trades) {
                to(ui, "Trade offers", Route::Trades(id));
            }
            if self.parts.ok().is_some_and(|p| !p.subs.is_empty()) {
                to(ui, "Total standings", Route::Total(id));
            }
            to(ui, "Charts", Route::Charts(id));
            if rules.is_some_and(|r| r.matches.is_some()) {
                to(ui, "Head to head", Route::Matches(id));
            }
            if rules.is_some_and(|r| r.guillotine) {
                to(ui, "Guillotine", Route::Guillotine(id));
            }
            if rules.is_some_and(|r| r.one_and_done || r.tips.is_some() || r.groups.is_some()) {
                to(ui, "Side games", Route::Sides(id));
            }
            to(ui, "Computer players", Route::Computers(id));
            to(ui, "Season", Route::Season(id));
            to(ui, "Points", Route::Points(id));
            to(ui, "Rules", Route::Rules(id));
            let chat = if unread > 0 {
                widgets::primary_button(&format!("Chat ({unread})"))
            } else {
                egui::Button::new("Chat")
            };
            if ui.add(chat).clicked() {
                *cx.go = Some(Route::Chat(id));
            }
        });
    }

    fn section(&mut self, ui: &mut Ui, cx: &mut Cx, tab: Tab) {
        let id = self.id;
        let owner = self.tournament.ok().is_some_and(|t| cx.owns(t.owner_id));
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
                    let score = RichText::new(p.score.to_string())
                        .size(18.0)
                        .color(theme::accent());
                    let change = self
                        .live
                        .any()
                        .and_then(|l| live::change(l, |c| c.user_id == p.user.id));
                    if widgets::row_with(ui, &title, you, Some(score), change).clicked() {
                        *cx.go = Some(Route::Picks {
                            tournament: id,
                            user: p.user.id,
                        });
                    }
                }
                if let Some(live) = self.live.any() {
                    let names: Vec<_> = self
                        .participants
                        .ok()
                        .into_iter()
                        .flatten()
                        .map(|p| &p.user)
                        .collect();
                    live::latest(ui, cx.api, live, None, &names);
                }
            }),
            Tab::Competitions => widgets::loaded(ui, &self.competitions, |ui, list| {
                if list.is_empty() {
                    widgets::muted(ui, "No competitions yet.");
                }
                for c in list {
                    let mut under = format!("{} · {}", c.dates(), c.level.label());
                    let waiting = is_placeholder(c.competition_id);
                    let connecting = cx.background.of(id).any(|w| w.replaces == Some(c.competition_id));
                    if connecting {
                        under += " · Being connected…";
                    } else if waiting {
                        under += " · Placeholder";
                    }
                    if self.live.on(c.competition_id).is_some() {
                        under += " · Live";
                    }
                    let clicked = widgets::row(ui, &c.name, &under, None).clicked();
                    if clicked && connecting {
                        // Its competition is on its way
                    } else if clicked && waiting && owner {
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
                self.status.reload(cx.api.get(&status_path(id)));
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
        if self.invite.as_mut().is_some_and(|d| d.show(ctx, cx)) {
            self.invite = None;
        }
    }

    fn add_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some((picker, submit)) = &mut self.add else {
            return;
        };
        if submit.poll(cx.api) {
            cx.toasts.add(ctx, "Placeholder removed");
            self.add = None;
            self.competition_added(cx.api);
            return;
        }
        picker.poll(ctx, cx.api, Some(self.id));
        let added: Vec<i32> = self
            .competitions
            .ok()
            .map_or(&[][..], |list| list.as_slice())
            .iter()
            .map(|c| c.competition_id)
            // Those on their way as well
            .chain(
                cx.background
                    .of(self.id)
                    .filter_map(|w| w.event.map(|e| e as i32)),
            )
            .collect();
        let mut whole_list = false;
        let ((remove, (send, cancel)), close) = widgets::dialog(ctx, picker.title(), |ui| {
            if picker.placeholder().is_none() {
                whole_list = ui.button("Add a ready-made list").clicked();
            }
            ui.add_enabled_ui(!submit.busy(), |ui| picker.show(ui, &added));
            let remove = picker.placeholder().is_some_and(|_| {
                ui.separator();
                ui.add_enabled(!submit.busy(), egui::Button::new("Remove placeholder"))
                    .clicked()
            });
            if let Some(e) = &submit.error {
                widgets::error(ui, e);
            }
            let ready = picker.request(self.id).is_some();
            (
                remove,
                widgets::dialog_buttons(ui, picker.button(), ready, submit.busy()),
            )
        });
        if whole_list {
            self.add = None;
            self.list = Some(ListDialog::new(cx));
        } else if let (true, Some(id)) = (remove, picker.placeholder()) {
            submit.start(
                cx.api
                    .delete(&format!("/fantasy-tournament/{}/placeholder/{id}", self.id)),
            );
        } else if let (true, Some(work)) = (send, picker.work(self.id)) {
            cx.background.add(cx.api, work);
            self.add = None;
        } else if (cancel || close) && !submit.busy() {
            self.add = None;
        }
    }
}

impl TournamentPage {
    fn list_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some(dialog) = &mut self.list else {
            return;
        };
        // Until it is known what the tournament has, nothing can be told apart
        let Some(there) = self.competitions.ok() else {
            return;
        };
        match dialog.show(ctx, cx, self.id, there) {
            list_dialog::Outcome::Open => return,
            list_dialog::Outcome::Closed => {}
            list_dialog::Outcome::Add(all) => {
                for work in all {
                    cx.background.add(cx.api, work);
                }
            }
        }
        self.list = None;
    }
}

fn parts_path(tournament: i32) -> String {
    format!("/fantasy-tournament/{tournament}/parts")
}

fn board_path(tournament: i32) -> String {
    format!("/fantasy-tournament/{tournament}/board")
}

pub fn status_path(tournament: i32) -> String {
    format!("/fantasy-tournament/{tournament}/status")
}
