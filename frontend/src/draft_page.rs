//! The draft: the owner's settings before it, the players and the clock while
//! it goes on, and the teams. A practice draft is the same page, where everything
//! that is done goes to `Practice` instead of the server.

use crate::api::{Api, Load, Submit};
use crate::details::Who;
use crate::draft_notes::Notes;
use crate::draft_plan;
use crate::draft_setup::Setup;
use crate::links;
use crate::pick_order;
use crate::player_order::PlayerOrder;
use crate::portrait::portrait;
use crate::practice::{Act, Practice, Table};
use crate::route::Route;
use crate::status::countdown;
use crate::theme;
use crate::types::{
    Division, Draft, DraftPageData, DraftStatus, Participant, PlannedDraft, PoolPlayer, Tournament, User,
};
use crate::widgets::{self, Cx};
use egui::{Color32, RichText, Ui};
use serde_json::json;

/// How many players are listed; the rest are found by searching.
const LISTED: usize = 60;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Players,
    Wishes,
    Teams,
    Picks,
}

const TABS: [(Tab, &str); 4] = [
    (Tab::Players, "Players"),
    (Tab::Wishes, "My list"),
    (Tab::Teams, "Teams"),
    (Tab::Picks, "Pick order"),
];

#[derive(Clone, Copy, PartialEq)]
enum Confirm {
    /// Pick or put up this player.
    Choose(i32, Division),
    Cancel,
}

pub struct DraftPage {
    id: i32,
    tournament: Load<Tournament>,
    participants: Load<Vec<Participant>>,
    players: Load<Vec<PoolPlayer>>,
    page: Load<DraftPageData>,
    /// When the page was asked for and last arrived.
    asked: f64,
    arrived: f64,
    /// Picking, bidding and controlling.
    submit: Submit,
    /// A plan is being saved.
    planning: bool,
    /// The user's own list, which is saved as it changes.
    wishes: Vec<i32>,
    save_wishes: Submit,
    wishes_changed: bool,
    /// Saved in a practice too: what one has written should not be lost.
    notes: Notes,
    setup: Setup,
    /// Shows the settings though there is a finished draft.
    again: bool,
    tab: Tab,
    /// The other column on a wide page.
    side: Tab,
    /// When the draft is over.
    done: Tab,
    search: String,
    hide_taken: bool,
    division: Option<Division>,
    order: PlayerOrder,
    first_bid: i32,
    bid: i32,
    /// The player and bid that `bid` was suggested for.
    bid_for: (i32, i32),
    confirm: Option<Confirm>,
    /// Where the player in the dialog is to go.
    roster: usize,
    /// When this is only a practice draft.
    practice: Option<Practice>,
    now: f64,
    /// The clock has been brought into view since the draft began.
    in_view: bool,
}

impl DraftPage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        let t = format!("/fantasy-tournament/{id}");
        Self {
            id,
            tournament: Load::new(cx.api.get(&t)),
            participants: Load::new(cx.api.get(&format!("{t}/users"))),
            players: Load::new(cx.api.get(&format!("{t}/draft/players"))),
            page: Load::new(cx.api.get(&format!("{t}/draft"))),
            asked: 0.0,
            arrived: 0.0,
            submit: Submit::default(),
            planning: false,
            wishes: Vec::new(),
            save_wishes: Submit::default(),
            wishes_changed: false,
            notes: Notes::default(),
            setup: Setup::default(),
            again: false,
            tab: Tab::Players,
            side: Tab::Teams,
            done: Tab::Picks,
            search: String::new(),
            hide_taken: false,
            division: None,
            order: PlayerOrder::default(),
            first_bid: 1,
            bid: 1,
            bid_for: (0, 0),
            confirm: None,
            roster: 0,
            practice: None,
            now: 0.0,
            in_view: false,
        }
    }

    /// Against the computer. Nothing of it is saved.
    pub fn practice(cx: &Cx, id: i32) -> Self {
        let seed = chrono::Utc::now().timestamp_micros() as u64;
        Self {
            practice: Some(Practice::new(seed)),
            ..Self::new(cx, id)
        }
    }

    /// The latest draft, which may be over.
    fn current(&self) -> Option<&Draft> {
        match &self.practice {
            Some(p) => p.view.as_ref(),
            None => self.page.ok().and_then(|p| p.draft.as_ref()),
        }
    }

    fn act(&mut self, cx: &Cx, act: Act) {
        if let Some(practice) = &mut self.practice {
            let table = Table {
                me: cx.me,
                wishes: &self.wishes,
                players: self.players.ok().map_or(&[], |p| p.as_slice()),
                now: self.now,
            };
            self.submit.error = practice.act(act, &table).err();
            if self.submit.error.is_none() {
                self.confirm = None;
                self.again = false;
            }
            return;
        }
        let (rest, body) = match act {
            Act::Choose {
                player,
                division,
                roster,
                bid,
            } => {
                let bid = self.current().is_some_and(Draft::is_auction).then_some(bid);
                let body = json!({"pdga_number": player, "division": division, "roster": roster, "bid": bid});
                ("/pick", Some(body))
            }
            Act::Bid { player, amount } => ("/bid", Some(json!({"pdga_number": player, "amount": amount}))),
            Act::Pause => ("/control/pause", None),
            Act::Resume => ("/control/resume", None),
            Act::Undo => ("/control/undo", None),
            Act::Hurry => ("/control/hurry", None),
            Act::Cancel => ("/control/cancel", None),
        };
        self.submit.start(cx.api.post(&self.path(rest), body.as_ref()));
    }

    fn path(&self, rest: &str) -> String {
        format!("/fantasy-tournament/{}/draft{rest}", self.id)
    }

    fn reload(&mut self, api: &Api, now: f64) {
        self.page.reload(api.get(&self.path("")));
        self.asked = now;
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let now = ui.input(|i| i.time);
        self.now = now;
        self.tournament.poll(cx.api);
        self.participants.poll(cx.api);
        self.players.poll(cx.api);
        if self.page.poll(cx.api) {
            self.arrived = now;
            if let Some(page) = self.page.ok() {
                self.notes.arrived(&page.notes);
            }
            // Not while a change of the list is on its way
            if let Some(page) = self
                .page
                .ok()
                .filter(|_| !self.wishes_changed && !self.save_wishes.busy())
            {
                self.wishes.clone_from(&page.wishes);
            }
        }
        if self.submit.poll(cx.api) {
            if self.planning {
                cx.toasts.add(ui.ctx(), "The time and settings are saved");
            }
            self.confirm = None;
            self.again = false;
            self.reload(cx.api, now);
        }
        self.save_wishes.poll(cx.api);
        self.notes.poll(cx.api);
        if let Some(practice) = &mut self.practice {
            // The real list stays as it is
            self.wishes_changed = false;
            practice.go_on(&Table {
                me: cx.me,
                wishes: &self.wishes,
                players: self.players.ok().map_or(&[], |p| p.as_slice()),
                now,
            });
            self.arrived = now;
        }
        if self.wishes_changed && !self.save_wishes.busy() {
            self.wishes_changed = false;
            let path = self.path("/wishes");
            self.save_wishes.start(cx.api.post(&path, Some(&self.wishes)));
        }
        if self.setup.players_added(cx) {
            self.players.reload(cx.api.get(&self.path("/players")));
        }

        ui.horizontal_wrapped(|ui| {
            ui.heading(if self.practice.is_some() {
                "Practice draft"
            } else {
                "Draft"
            });
            if let Some(t) = self.tournament.ok() {
                widgets::muted(ui, &t.name);
            }
            if self.practice.is_some() {
                if links::page(ui, "To the real draft", Route::Draft(self.id)) {
                    *cx.go = Some(Route::Draft(self.id));
                }
            } else if links::page(ui, "Practice against the computer", Route::Practice(self.id)) {
                *cx.go = Some(Route::Practice(self.id));
            }
        });
        if self.practice.is_some() {
            widgets::muted(
                ui,
                "You play against the computer: it picks for everyone but you, also for those who are in the tournament. Otherwise it is just like the real draft, but nothing is saved.",
            );
        }
        let control =
            self.practice.is_some() || self.tournament.ok().is_some_and(|t| cx.controls(t.owner_id));
        let running = match self.page.get() {
            None => {
                ui.spinner();
                return;
            }
            // Keep on trying below
            Some(Err(e)) => {
                widgets::error(ui, e);
                None
            }
            Some(Ok(page)) => {
                if let Some(main) = page.going_on_in.filter(|_| self.practice.is_none()) {
                    *cx.go = Some(Route::Draft(main));
                    return;
                }
                let mut page = page.clone();
                if self.practice.is_some() {
                    page.draft = self.current().cloned();
                } else if let Some(plan) = &page.planned {
                    self.planned(ui, cx, plan, control);
                }
                match &page.draft {
                    Some(d) if !self.again => self.draft(ui, cx, d, control, now),
                    _ => self.before(ui, cx, &page, control),
                }
                Some(
                    page.draft
                        .as_ref()
                        .is_some_and(|d| d.status == DraftStatus::Running),
                )
            }
        };
        if self.practice.is_some() {
            if self.page.ok().is_none() && now - self.asked > 6.0 {
                self.reload(cx.api, now);
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
            self.confirm_dialog(ui.ctx(), cx);
            return;
        }
        // Often while something can happen, and never two at a time.
        let every = if running == Some(true) { 2.0 } else { 6.0 };
        if now - self.asked >= every && (self.arrived >= self.asked || now - self.asked > 20.0) {
            self.reload(cx.api, now);
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
        self.confirm_dialog(ui.ctx(), cx);
    }

    /// When it starts by itself, or why it did not.
    fn planned(&mut self, ui: &mut Ui, cx: &mut Cx, plan: &PlannedDraft, control: bool) {
        let (mut start, mut off) = (false, false);
        let ready = !self.submit.busy();
        match &plan.problem {
            None => {
                (start, off) = draft_plan::panel(ui, "", plan.starts_at, plan.automatic, |ui| {
                    if !control {
                        return (false, false);
                    }
                    ui.horizontal(|ui| {
                        let mut button = |text| ui.add_enabled(ready, egui::Button::new(text)).clicked();
                        (button("Start now"), button("Call it off"))
                    })
                    .inner
                });
            }
            Some(problem) if control => {
                widgets::error(ui, &format!("The draft could not start as planned: {problem}."));
                off = ui
                    .add_enabled(ready, egui::Button::new("Remove the plan"))
                    .clicked();
            }
            Some(_) => {}
        }
        if start {
            self.planning = false;
            self.submit
                .start(cx.api.post(&self.path("/plan/start"), None::<&()>));
        } else if off {
            self.planning = false;
            self.submit.start(cx.api.delete(&self.path("/plan")));
        }
        ui.add_space(6.0);
    }

    fn before(&mut self, ui: &mut Ui, cx: &mut Cx, page: &DraftPageData, control: bool) {
        self.in_view = false;
        if !control {
            widgets::muted(
                ui,
                if page.planned.as_ref().is_some_and(|p| p.problem.is_none()) {
                    "Make a list of the players you want: the first one who is free is picked if you run out \
                     of time."
                } else {
                    "The draft has not started. The owner of the tournament starts it. Meanwhile, make a list \
                     of the players you want: the first one who is free is picked if you run out of time."
                },
            );
            ui.add_space(6.0);
            self.lists(ui, cx, None);
            return;
        }
        if self.again && ui.button("Show the latest draft").clicked() {
            self.again = false;
        }
        let real = self.participants.ok().map_or(&[][..], |p| p.as_slice());
        let mut everyone = Vec::new();
        if let Some(practice) = self
            .practice
            .as_mut()
            .filter(|_| self.participants.ok().is_some())
        {
            let me = User {
                id: cx.me,
                username: cx.user.username.clone(),
            };
            everyone = practice.participants(real, me);
            widgets::section(ui, "Participants");
            ui.horizontal(|ui| {
                ui.label("Extra computer teams");
                let least = if real.len() < 2 { 1 } else { 0 };
                let extra = practice.computers.get_or_insert(least);
                ui.add(egui::DragValue::new(extra).range(least..=14));
            });
            let names: Vec<&str> = everyone.iter().map(|p| p.user.username.as_str()).collect();
            widgets::muted(ui, &names.join(", "));
        }
        let participants = if self.practice.is_some() { &everyone } else { real };
        let pool = self.players.ok().map(|p| p.as_slice());
        let start = self.setup.show(
            ui,
            cx,
            self.id,
            page,
            participants,
            pool,
            self.submit.busy(),
            self.practice.is_some(),
        );
        if let Some(e) = &self.submit.error {
            widgets::error(ui, e);
        }
        let mut start = start;
        if let Some(practice) = &mut self.practice {
            if let Some((draft, _)) = start.take() {
                let begun = practice.start(draft.settings, &page.rosters, everyone, self.now);
                self.submit.error = begun.err();
                self.again = false;
            }
        }
        if let Some((draft, at)) = start {
            self.planning = at.is_some();
            self.submit.start(match at {
                Some((at, automatic)) => {
                    let body = json!({"starts_at": at, "automatic": automatic, "draft": draft});
                    cx.api.post(&self.path("/plan"), Some(&body))
                }
                None => cx.api.post(&self.path("/start"), Some(&draft)),
            });
        }
        ui.add_space(14.0);
        self.lists(ui, cx, None);
    }

    fn draft(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Draft, control: bool, now: f64) {
        let left = d.seconds_left.map(|s| {
            if d.status == DraftStatus::Running {
                (s - (now - self.arrived)).max(0.0)
            } else {
                s
            }
        });
        self.clock(ui, cx, d, left);
        // The dialog shows its own.
        if let Some(e) = self
            .submit
            .error
            .as_ref()
            .filter(|_| !matches!(self.confirm, Some(Confirm::Choose(..))))
        {
            widgets::error(ui, e);
        }
        if control {
            self.controls(ui, cx, d);
        }
        ui.add_space(4.0);
        if d.status != DraftStatus::Done {
            latest(ui, cx, d);
        }
        if d.status == DraftStatus::Done {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.done, Tab::Picks, "Pick order");
                ui.selectable_value(&mut self.done, Tab::Teams, "Teams");
            });
            self.tab_list(ui, cx, Some(d), self.done);
            return;
        }
        self.lists(ui, cx, Some(d));
    }

    /// Whose turn it is and how long there is, or the bidding.
    fn clock(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Draft, left: Option<f64>) {
        let mine = d.on_clock == Some(cx.me);
        let name = |id: i32| d.name(id).to_owned();
        let (color, title) = match (&d.status, &d.lot, d.on_clock) {
            (DraftStatus::Done, ..) => (theme::good(), "The draft is done".to_owned()),
            (DraftStatus::Paused, ..) => (theme::info(), "The draft is paused".to_owned()),
            (_, Some(lot), _) if lot.bidder == cx.me => {
                (theme::good(), format!("Bidding for {} – you lead", lot.player))
            }
            (_, Some(lot), _) => (theme::info(), format!("Bidding for {}", lot.player)),
            (_, _, Some(_)) if mine && d.is_auction() => {
                (theme::warn(), "Your turn to put up a player".to_owned())
            }
            (_, _, Some(_)) if mine => (theme::warn(), "Your turn to pick".to_owned()),
            (_, _, Some(id)) => (theme::info(), format!("{} is picking", name(id))),
            _ => (theme::info(), "Waiting".to_owned()),
        };
        let shown = egui::Frame::new()
            .fill(color)
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                let white = |text: String| RichText::new(text).color(Color32::WHITE);
                ui.label(white(title).strong().size(18.0));
                if d.status == DraftStatus::Done {
                    ui.label(white(
                        if self.practice.is_some() {
                            "This was only practice, so nobody has got any players."
                        } else {
                            "The players are in everyone's picks. Trading follows the windows from now on."
                        }
                        .into(),
                    ));
                    return;
                }
                if let Some(left) = left {
                    ui.label(
                        white(countdown(left.ceil() as i64))
                            .strong()
                            .size(30.0)
                            .monospace(),
                    );
                }
                if let Some(lot) = &d.lot {
                    portrait(ui, cx.api, lot.pdga_number, 56.0);
                    ui.label(
                        white(format!(
                            "{}{} · Highest bid {} by {}",
                            lot.division.label(),
                            d.roster_name(lot.roster)
                                .map_or(String::new(), |r| format!(" · for {r}")),
                            lot.bid,
                            name(lot.bidder)
                        ))
                        .strong(),
                    );
                }
                if !d.coming.is_empty() {
                    let next: Vec<String> = d.coming.iter().take(6).map(|u| name(*u)).collect();
                    ui.label(white(format!("Next: {}", next.join(", "))).size(14.0));
                }
                self.bidding(ui, cx, d);
            });
        // The settings before it were longer, and may have been scrolled
        if !std::mem::replace(&mut self.in_view, true) {
            shown.response.scroll_to_me(Some(egui::Align::TOP));
        }
    }

    fn bidding(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Draft) {
        let (Some(lot), Some(me)) = (&d.lot, d.teams.iter().find(|t| t.user_id == cx.me)) else {
            return;
        };
        if d.status != DraftStatus::Running || lot.bidder == cx.me {
            return;
        }
        let max = me.highest_bid.unwrap_or(0);
        if !lot.can_bid {
            ui.label(RichText::new("You cannot bid more on this player.").color(Color32::WHITE));
            return;
        }
        // A new suggestion when someone else has bid
        if self.bid_for != (lot.pdga_number, lot.bid) {
            self.bid_for = (lot.pdga_number, lot.bid);
            if self.bid <= lot.bid || self.bid > max {
                self.bid = lot.bid + 1;
            }
        }
        let mut send = None;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!self.submit.busy(), |ui| {
                for more in [1, 5, 10] {
                    let amount = lot.bid + more;
                    if amount <= max && ui.button(format!("Bid {amount}")).clicked() {
                        send = Some(amount);
                    }
                }
                ui.add(egui::DragValue::new(&mut self.bid).range(lot.bid + 1..=max));
                if ui.add(widgets::primary_button("Bid this")).clicked() {
                    send = Some(self.bid);
                }
            });
            ui.label(RichText::new(format!("At most {max}")).color(Color32::WHITE));
        });
        if let Some(amount) = send {
            let player = lot.pdga_number;
            self.act(cx, Act::Bid { player, amount });
        }
    }

    fn controls(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Draft) {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!self.submit.busy(), |ui| {
                match d.status {
                    DraftStatus::Done => {
                        if ui.button("New draft").clicked() {
                            self.again = true;
                        }
                        return;
                    }
                    DraftStatus::Running => {
                        if ui.button("Pause").clicked() {
                            action = Some(Act::Pause);
                        }
                        let hurry = if d.lot.is_some() {
                            "Sell now"
                        } else if d.on_clock == Some(cx.me) {
                            "Pick for me"
                        } else {
                            "Pick for them"
                        };
                        if ui
                            .button(hurry)
                            .on_hover_text("Does what happens when the time is up")
                            .clicked()
                        {
                            action = Some(Act::Hurry);
                        }
                    }
                    DraftStatus::Paused => {
                        if ui.add(widgets::primary_button("Go on")).clicked() {
                            action = Some(Act::Resume);
                        }
                    }
                }
                let undo = !d.picks.is_empty() || d.lot.is_some();
                if ui.add_enabled(undo, egui::Button::new("Undo")).clicked() {
                    action = Some(Act::Undo);
                }
                if ui.button("Cancel draft").clicked() {
                    self.submit.error = None;
                    self.confirm = Some(Confirm::Cancel);
                }
            });
        });
        if let Some(action) = action {
            self.act(cx, action);
        }
    }

    fn lists(&mut self, ui: &mut Ui, cx: &mut Cx, d: Option<&Draft>) {
        let usable = |tab: Tab| d.is_some() || matches!(tab, Tab::Players | Tab::Wishes);
        if ui.available_width() >= 860.0 {
            ui.columns(2, |columns| {
                columns[0].with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.label(RichText::new("Players").strong().color(theme::accent()));
                    self.tab_content(ui, cx, d, Tab::Players);
                });
                columns[1].with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    if !usable(self.side) {
                        self.side = Tab::Wishes;
                    }
                    ui.horizontal(|ui| {
                        for (tab, name) in TABS.into_iter().skip(1).filter(|(t, _)| usable(*t)) {
                            ui.selectable_value(&mut self.side, tab, name);
                        }
                    });
                    self.tab_content(ui, cx, d, self.side);
                });
            });
            return;
        }
        if !usable(self.tab) {
            self.tab = Tab::Players;
        }
        ui.horizontal_wrapped(|ui| {
            for (tab, name) in TABS.into_iter().filter(|(t, _)| usable(*t)) {
                ui.selectable_value(&mut self.tab, tab, name);
            }
        });
        self.tab_content(ui, cx, d, self.tab);
    }

    /// While the draft goes on each list scrolls by itself, so that the clock and
    /// the bidding are always seen.
    fn tab_content(&mut self, ui: &mut Ui, cx: &mut Cx, d: Option<&Draft>, tab: Tab) {
        if d.is_none() {
            return self.tab_list(ui, cx, d, tab);
        }
        if tab == Tab::Players {
            self.search_row(ui, true);
        }
        let bottom = ui.ctx().content_rect().bottom();
        let height = (bottom - ui.next_widget_position().y - 90.0).max(260.0);
        egui::ScrollArea::vertical()
            .id_salt(tab as u8)
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink([false, true])
            // The latest picks come last
            .stick_to_bottom(tab == Tab::Picks)
            .show(ui, |ui| {
                // Room for the scroll bar
                ui.set_width(ui.available_width() - 10.0);
                self.tab_list(ui, cx, d, tab);
            });
    }

    fn tab_list(&mut self, ui: &mut Ui, cx: &mut Cx, d: Option<&Draft>, tab: Tab) {
        match (tab, d) {
            (Tab::Players, _) => self.player_list(ui, cx, d),
            (Tab::Wishes, _) => self.wish_list(ui, cx, d),
            (Tab::Teams, Some(d)) => self.teams(ui, cx, d),
            (Tab::Picks, Some(d)) => picks(ui, cx, d, self.id),
            _ => {}
        }
    }

    /// Whether the user may pick or put up this player now.
    fn may_choose(&self, cx: &Cx, d: Option<&Draft>, player: i32, division: Division) -> bool {
        d.is_some_and(|d| {
            d.status == DraftStatus::Running
                && d.on_clock == Some(cx.me)
                && !d.open_rosters(cx.me, player, division).is_empty()
                && !self.submit.busy()
        })
    }

    /// Those of the rosters that the draft fills, or can fill.
    fn divisions(&self) -> Vec<Division> {
        let Some(page) = self.page.ok() else {
            return Vec::new();
        };
        let rosters = match self.current() {
            Some(d) if !self.again => &d.rosters,
            _ => &page.rosters,
        };
        Division::ALL
            .into_iter()
            .filter(|d| rosters.iter().any(|r| r.divisions.contains(d)))
            .collect()
    }

    fn search_row(&mut self, ui: &mut Ui, drafting: bool) {
        let divisions = self.divisions();
        ui.horizontal_wrapped(|ui| {
            ui.add(
                widgets::field(&mut self.search)
                    .hint_text("Search name or number")
                    .desired_width(200.0),
            );
            if divisions.len() > 1 {
                ui.selectable_value(&mut self.division, None, "All");
                for division in divisions {
                    ui.selectable_value(&mut self.division, Some(division), division.label());
                }
            }
            if drafting {
                ui.checkbox(&mut self.hide_taken, "Hide taken");
            }
        });
        if let Some(players) = self.players.ok() {
            self.order.show(ui, players);
        }
    }

    fn player_list(&mut self, ui: &mut Ui, cx: &mut Cx, d: Option<&Draft>) {
        if d.is_none() {
            self.search_row(ui, false);
        }
        let players = match self.players.get() {
            None => {
                ui.spinner();
                return;
            }
            Some(Err(e)) => {
                widgets::error(ui, e);
                return;
            }
            Some(Ok(players)) => players,
        };
        let divisions = self.divisions();
        let words: Vec<String> = self
            .search
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let gone = |p: &PoolPlayer| d.is_some_and(|d| d.is_gone(p.pdga_number, p.division));
        // Those who are taken stay in their places, and do not count
        let mut free = 0;
        let hits: Vec<PoolPlayer> = self
            .order
            .sorted(players)
            .into_iter()
            .filter(|p| divisions.contains(&p.division))
            .filter(|p| !self.hide_taken || !gone(p))
            .filter(|p| self.division.is_none_or(|d| d == p.division))
            .filter(|p| p.matches(&words))
            .take_while(|p| {
                free += usize::from(!gone(p));
                free <= LISTED
            })
            .cloned()
            .collect();
        if hits.is_empty() {
            widgets::muted(
                ui,
                if players.is_empty() {
                    "No players are known yet. They are read from PDGA's biggest events of the last year, \
                     which takes about ten minutes the first time."
                } else {
                    "Nobody matches."
                },
            );
        }
        let mut notes = std::mem::take(&mut self.notes);
        let path = self.path("/note");
        for p in &hits {
            let wished = self.wishes.contains(&p.pdga_number);
            let taken = d.and_then(|d| d.taken_by(p.pdga_number, cx.me));
            let who = self.who(cx, p, "pool");
            let note = |ui: &mut Ui| {
                if wished {
                    notes.show(ui, cx.api, &path, p.pdga_number);
                }
            };
            let about = self.order.about(p);
            player_row(ui, who, p, about, gone(p), taken, note, |ui| {
                if self.may_choose(cx, d, p.pdga_number, p.division) {
                    let text = if d.is_some_and(Draft::is_auction) {
                        "Put up"
                    } else {
                        "Pick"
                    };
                    if ui.add(widgets::primary_button(text)).clicked() {
                        self.submit.error = None;
                        self.first_bid = 1;
                        self.confirm = Some(Confirm::Choose(p.pdga_number, p.division));
                    }
                }
                let star = if wished { "★" } else { "☆" };
                if ui
                    .button(star)
                    .on_hover_text(if wished {
                        "Remove from my list"
                    } else {
                        "Add to my list"
                    })
                    .clicked()
                {
                    if wished {
                        self.wishes.retain(|w| *w != p.pdga_number);
                    } else {
                        self.wishes.push(p.pdga_number);
                    }
                    self.wishes_changed = true;
                }
            });
        }
        self.notes = notes;
        if free > LISTED {
            widgets::muted(
                ui,
                &format!("The first {LISTED} are shown. Search to find others."),
            );
        }
    }

    fn wish_list(&mut self, ui: &mut Ui, cx: &mut Cx, d: Option<&Draft>) {
        widgets::muted(
            ui,
            if self.practice.is_some() {
                "If you run out of time, the first one who is free is picked. This is a copy of your own \
                 list: changes here are not saved, but comments are."
            } else {
                "Only you see this list. If you run out of time, the first one who is free is picked."
            },
        );
        if let Some(e) = &self.save_wishes.error {
            widgets::error(ui, e);
        }
        if self.wishes.is_empty() {
            ui.label("Add players with ☆.");
            return;
        }
        let divisions = self.divisions();
        let (mut swap, mut remove) = (None, None);
        let count = self.wishes.len();
        let mut notes = std::mem::take(&mut self.notes);
        let path = self.path("/note");
        for (i, number) in self.wishes.clone().into_iter().enumerate() {
            let known = self.players.ok().and_then(|all| {
                // Whoever plays in several divisions is there once for each
                let mut same = all.iter().filter(|p| p.pdga_number == number);
                let open = same.clone().find(|p| self.may_choose(cx, d, number, p.division));
                open.or_else(|| same.find(|p| divisions.contains(&p.division)))
            });
            let Some(p) = known.cloned() else { continue };
            let gone = d.is_some_and(|d| d.is_gone(number, p.division));
            let taken = d.and_then(|d| d.taken_by(number, cx.me));
            let who = self.who(cx, &p, "wish");
            let note = |ui: &mut Ui| notes.show(ui, cx.api, &path, number);
            let about = self.order.about(&p);
            player_row(ui, who, &p, about, gone, taken, note, |ui| {
                if ui.button("✖").on_hover_text("Remove").clicked() {
                    remove = Some(i);
                }
                if ui.add_enabled(i + 1 < count, egui::Button::new("⏷")).clicked() {
                    swap = Some((i, i + 1));
                }
                if ui.add_enabled(i > 0, egui::Button::new("⏶")).clicked() {
                    swap = Some((i - 1, i));
                }
                if !gone && self.may_choose(cx, d, number, p.division) {
                    let text = if d.is_some_and(Draft::is_auction) {
                        "Put up"
                    } else {
                        "Pick"
                    };
                    if ui.add(widgets::primary_button(text)).clicked() {
                        self.submit.error = None;
                        self.first_bid = 1;
                        self.confirm = Some(Confirm::Choose(number, p.division));
                    }
                }
            });
        }
        self.notes = notes;
        if let Some((a, b)) = swap {
            self.wishes.swap(a, b);
            self.wishes_changed = true;
        }
        if let Some(i) = remove {
            self.wishes.remove(i);
            self.wishes_changed = true;
        }
    }

    /// Not a link away from here: the clock may be ticking, and leaving a practice
    /// ends it.
    fn who<'a>(&self, cx: &Cx<'a>, p: &PoolPlayer, list: &str) -> Who<'a> {
        Who {
            link: false,
            ..cx.who(self.id, p.pdga_number, (list, p.division))
        }
    }

    fn teams(&self, ui: &mut Ui, cx: &Cx, d: &Draft) {
        let mut teams: Vec<_> = d.teams.iter().collect();
        // One's own first
        teams.sort_by_key(|t| t.user_id != cx.me);
        for t in teams {
            egui::Frame::new()
                .fill(theme::card())
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let you = if t.user_id == cx.me { " (you)" } else { "" };
                    ui.label(RichText::new(format!("{}{you}", t.name)).strong());
                    let mut under = match t.empty {
                        0 => "Full".to_owned(),
                        1 => "1 empty slot".to_owned(),
                        n => format!("{n} empty slots"),
                    };
                    if let Some(money) = t.money {
                        under += &format!(" · {money} left");
                        if t.empty > 0 {
                            under += &format!(", bids up to {}", t.highest_bid.unwrap_or(0));
                        }
                    }
                    ui.label(RichText::new(under).small().color(theme::muted()));
                    for roster in 0..d.rosters.len() {
                        if let Some(name) = d.roster_name(roster) {
                            ui.label(RichText::new(name).size(14.0).color(theme::accent()));
                        }
                        for p in d
                            .picks
                            .iter()
                            .filter(|p| p.user_id == t.user_id && p.roster == roster)
                        {
                            let price = p.price.map_or(String::new(), |p| format!(" · {p}"));
                            let who = Who {
                                link: false,
                                ..cx.who(self.id, p.pdga_number, ("team", roster))
                            };
                            let mut right = 0.0;
                            let line = ui.horizontal(|ui| {
                                who.portrait(ui, 26.0);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    right = who.arrow(ui);
                                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        let text = format!("{} · {}{price}", p.division.label(), p.player);
                                        ui.add(egui::Label::new(RichText::new(text).size(14.0)).truncate());
                                    });
                                });
                            });
                            who.show(ui, line.response.rect, right);
                        }
                    }
                });
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some(confirm) = self.confirm else { return };
        let draft = self.current().cloned();
        let Some(d) = draft.filter(|d| d.status != DraftStatus::Done) else {
            self.confirm = None;
            return;
        };
        let busy = self.submit.busy();
        match confirm {
            Confirm::Cancel => {
                let ((send, no), close) = widgets::dialog(ctx, "Cancel the draft?", |ui| {
                    ui.label("All picks made in it are removed. This cannot be undone.");
                    if let Some(e) = &self.submit.error {
                        widgets::error(ui, e);
                    }
                    widgets::dialog_buttons(ui, "Remove the draft", true, busy)
                });
                if send {
                    self.act(cx, Act::Cancel);
                } else if (no || close) && !busy {
                    self.confirm = None;
                }
            }
            Confirm::Choose(number, division) => {
                // The time may have run out, or someone may have been faster
                let player = self.players.ok().and_then(|all| {
                    all.iter()
                        .find(|p| p.pdga_number == number && p.division == division)
                });
                let (Some(player), true) = (player, d.on_clock == Some(cx.me)) else {
                    self.confirm = None;
                    return;
                };
                let open = d.open_rosters(cx.me, number, player.division);
                if !open.contains(&self.roster) {
                    self.roster = open.first().copied().unwrap_or(0);
                }
                let roster = &mut self.roster;
                let auction = d.is_auction();
                let max = d
                    .teams
                    .iter()
                    .find(|t| t.user_id == cx.me)
                    .and_then(|t| t.highest_bid)
                    .unwrap_or(1)
                    .max(1);
                let first_bid = &mut self.first_bid;
                let error = &self.submit.error;
                let title = if auction { "Put up player" } else { "Pick player" };
                let ((send, no), close) = widgets::dialog(ctx, title, |ui| {
                    ui.horizontal(|ui| {
                        portrait(ui, cx.api, player.pdga_number, 56.0);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(&player.name).strong().size(18.0));
                            widgets::muted(ui, &player.about());
                        });
                    });
                    if d.rosters.len() > 1 {
                        ui.add_space(4.0);
                        ui.label("To which roster?");
                        for (i, r) in d.rosters.iter().enumerate() {
                            ui.add_enabled_ui(open.contains(&i), |ui| {
                                ui.radio_value(roster, i, &r.name);
                            });
                        }
                    }
                    if auction {
                        ui.horizontal(|ui| {
                            ui.label("Your first bid");
                            ui.add(egui::DragValue::new(first_bid).range(1..=max));
                        });
                    }
                    if let Some(e) = error {
                        widgets::error(ui, e);
                    }
                    let button = if auction { "Put up" } else { "Pick" };
                    widgets::dialog_buttons(ui, button, !open.is_empty(), busy)
                });
                if send {
                    let act = Act::Choose {
                        player: number,
                        division,
                        roster: self.roster,
                        bid: self.first_bid,
                    };
                    self.act(cx, act);
                } else if (no || close) && !busy {
                    self.confirm = None;
                }
            }
        }
    }
}

/// What the others have just picked, always in sight: the latest first.
fn latest(ui: &mut Ui, cx: &Cx, d: &Draft) {
    if d.picks.is_empty() {
        return;
    }
    egui::ScrollArea::horizontal()
        .id_salt("latest")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, p) in d.picks.iter().rev().take(12).enumerate() {
                    let line = if i == 0 {
                        theme::accent()
                    } else {
                        Color32::TRANSPARENT
                    };
                    egui::Frame::new()
                        .fill(theme::card())
                        .stroke(egui::Stroke::new(1.5, line))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            portrait(ui, cx.api, p.pdga_number, 36.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                let who = if p.user_id == cx.me {
                                    "You"
                                } else {
                                    d.name(p.user_id)
                                };
                                let verb = if p.price.is_some() { "bought" } else { "picked" };
                                let price = p.price.map_or(String::new(), |p| format!(" for {p}"));
                                let text = RichText::new(format!("{who} {verb}{price}")).small();
                                ui.add(egui::Label::new(text.color(theme::accent())).extend());
                                let name = RichText::new(&p.player).strong();
                                ui.add(egui::Label::new(name).extend());
                            });
                        });
                }
            });
        });
}

/// All of them in the order they were made.
fn picks(ui: &mut Ui, cx: &Cx, d: &Draft, tournament: i32) {
    let rows = d.picks.iter().enumerate().map(|(i, p)| {
        let mut about = p.division.label().to_owned();
        if let Some(roster) = d.roster_name(p.roster) {
            about += &format!(" · to {roster}");
        }
        if let Some(price) = p.price {
            about += &format!(" · for {price}");
        }
        let mine = p.user_id == cx.me;
        pick_order::Row {
            golfer: Who {
                link: false,
                ..cx.who(tournament, p.pdga_number, ("pick", i))
            },
            name: &p.player,
            about,
            who: if mine { "you" } else { d.name(p.user_id) }.to_owned(),
            mine,
        }
    });
    // Nobody has turns of their own in an auction
    let teams = (!d.is_auction()).then_some(d.teams.len());
    pick_order::show(ui, teams, rows);
}

/// `gone` when nobody can get the player any more; `taken` tells who has. `below`
/// draws what is under the name, in the same card.
fn player_row(
    ui: &mut Ui,
    who: Who,
    p: &PoolPlayer,
    about: String,
    gone: bool,
    taken: Option<String>,
    below: impl FnOnce(&mut Ui),
    buttons: impl FnOnce(&mut Ui),
) {
    egui::Frame::new()
        .fill(if gone { Color32::TRANSPARENT } else { theme::card() })
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut right = 0.0;
            let line = ui.horizontal(|ui| {
                ui.scope(|ui| {
                    if gone {
                        ui.multiply_opacity(0.4);
                    }
                    who.portrait(ui, 40.0);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.push_id((p.pdga_number, p.division), buttons);
                    right = who.arrow(ui);
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let mut name = RichText::new(&p.name).strong();
                        if gone {
                            name = name.strikethrough().color(theme::muted());
                        }
                        ui.add(egui::Label::new(name).truncate());
                        // Who has the player comes first, as the line can be cut
                        let (about, color) = match &taken {
                            Some(taken) => (format!("{taken} · {about}"), theme::accent()),
                            None => (about, theme::muted()),
                        };
                        ui.add(egui::Label::new(RichText::new(about).small().color(color)).truncate());
                    });
                });
            });
            ui.push_id(("below", p.pdga_number, p.division), below);
            who.show(ui, line.response.rect, right);
        });
}
