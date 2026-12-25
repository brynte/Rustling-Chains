//! The draft: the owner's settings before it, the players and the clock while
//! it goes on, and the teams.

use crate::api::{Api, Load, Submit};
use crate::draft_plan;
use crate::draft_setup::Setup;
use crate::portrait::portrait;
use crate::route::Route;
use crate::status::countdown;
use crate::theme;
use crate::types::{
    Division, Draft, DraftModel, DraftPageData, DraftStatus, Participant, PlannedDraft, PoolPlayer,
    Tournament,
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
    (Tab::Picks, "Picks"),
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
    setup: Setup,
    /// Shows the settings though there is a finished draft.
    again: bool,
    tab: Tab,
    /// The other column on a wide page.
    side: Tab,
    search: String,
    hide_taken: bool,
    division: Option<Division>,
    first_bid: i32,
    bid: i32,
    /// The player and bid that `bid` was suggested for.
    bid_for: (i32, i32),
    confirm: Option<Confirm>,
    /// Where the player in the dialog is to go.
    roster: usize,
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
            setup: Setup::default(),
            again: false,
            tab: Tab::Players,
            side: Tab::Teams,
            search: String::new(),
            hide_taken: false,
            division: None,
            first_bid: 1,
            bid: 1,
            bid_for: (0, 0),
            confirm: None,
            roster: 0,
        }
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
        self.tournament.poll(cx.api);
        self.participants.poll(cx.api);
        self.players.poll(cx.api);
        if self.page.poll(cx.api) {
            self.arrived = now;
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
        if self.wishes_changed && !self.save_wishes.busy() {
            self.wishes_changed = false;
            let path = self.path("/wishes");
            self.save_wishes.start(cx.api.post(&path, Some(&self.wishes)));
        }
        if self.setup.players_added(cx) {
            self.players.reload(cx.api.get(&self.path("/players")));
        }

        ui.horizontal_wrapped(|ui| {
            ui.heading("Draft");
            if let Some(t) = self.tournament.ok() {
                widgets::muted(ui, &t.name);
            }
            if ui.link("Practice against the computer").clicked() {
                *cx.go = Some(Route::Practice(self.id));
            }
        });
        let control = self.tournament.ok().is_some_and(|t| cx.controls(t.owner_id));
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
                if let Some(main) = page.going_on_in {
                    *cx.go = Some(Route::Draft(main));
                    return;
                }
                let page = page.clone();
                if let Some(plan) = &page.planned {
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
        let participants = self.participants.ok().map_or(&[][..], |p| p.as_slice());
        let pool = self.players.ok().map(|p| p.as_slice());
        let start = self
            .setup
            .show(ui, cx, self.id, page, participants, pool, self.submit.busy());
        if let Some(e) = &self.submit.error {
            widgets::error(ui, e);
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
            self.teams(ui, cx, d);
            widgets::section(ui, "All picks");
            picks(ui, cx.api, d);
            return;
        }
        self.lists(ui, cx, Some(d));
    }

    /// Whose turn it is and how long there is, or the bidding.
    fn clock(&mut self, ui: &mut Ui, cx: &mut Cx, d: &Draft, left: Option<f64>) {
        let mine = d.on_clock == Some(cx.me);
        let name = |id: i32| d.name(id).to_owned();
        let (color, title) = match (&d.status, &d.lot, d.on_clock) {
            (DraftStatus::Done, ..) => (theme::GOOD, "The draft is done".to_owned()),
            (DraftStatus::Paused, ..) => (theme::INFO, "The draft is paused".to_owned()),
            (_, Some(lot), _) if lot.bidder == cx.me => {
                (theme::GOOD, format!("Bidding for {} – you lead", lot.player))
            }
            (_, Some(lot), _) => (theme::INFO, format!("Bidding for {}", lot.player)),
            (_, _, Some(_)) if mine && d.is_auction() => {
                (theme::WARN, "Your turn to put up a player".to_owned())
            }
            (_, _, Some(_)) if mine => (theme::WARN, "Your turn to pick".to_owned()),
            (_, _, Some(id)) => (theme::INFO, format!("{} is picking", name(id))),
            _ => (theme::INFO, "Waiting".to_owned()),
        };
        egui::Frame::new()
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
                        "The players are in everyone's picks. Trading follows the windows from now on."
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
            let body = json!({"pdga_number": lot.pdga_number, "amount": amount});
            let path = self.path("/bid");
            self.submit.start(cx.api.post(&path, Some(&body)));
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
                            action = Some("pause");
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
                            action = Some("hurry");
                        }
                    }
                    DraftStatus::Paused => {
                        if ui.add(widgets::primary_button("Go on")).clicked() {
                            action = Some("resume");
                        }
                    }
                }
                let undo = !d.picks.is_empty() || d.lot.is_some();
                if ui.add_enabled(undo, egui::Button::new("Undo")).clicked() {
                    action = Some("undo");
                }
                if ui.button("Cancel draft").clicked() {
                    self.submit.error = None;
                    self.confirm = Some(Confirm::Cancel);
                }
            });
        });
        if let Some(action) = action {
            let path = self.path(&format!("/control/{action}"));
            self.submit.start(cx.api.post(&path, None::<&()>));
        }
    }

    fn lists(&mut self, ui: &mut Ui, cx: &mut Cx, d: Option<&Draft>) {
        let usable = |tab: Tab| d.is_some() || matches!(tab, Tab::Players | Tab::Wishes);
        if ui.available_width() >= 860.0 {
            ui.columns(2, |columns| {
                columns[0].with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.label(RichText::new("Players").strong().color(theme::ACCENT));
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
            (Tab::Picks, Some(d)) => picks(ui, cx.api, d),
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
        let rosters = match &page.draft {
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
        let hits: Vec<PoolPlayer> = players
            .iter()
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
        for p in &hits {
            let wished = self.wishes.contains(&p.pdga_number);
            let taken = d.and_then(|d| d.taken_by(p.pdga_number, cx.me));
            player_row(ui, cx.api, p, gone(p), taken, |ui| {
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
        if free > LISTED {
            widgets::muted(
                ui,
                &format!("The {LISTED} best are shown. Search to find others."),
            );
        }
    }

    fn wish_list(&mut self, ui: &mut Ui, cx: &mut Cx, d: Option<&Draft>) {
        widgets::muted(
            ui,
            "Only you see this list. If you run out of time, the first one who is free is picked.",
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
            player_row(ui, cx.api, &p, gone, taken, |ui| {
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
        if let Some((a, b)) = swap {
            self.wishes.swap(a, b);
            self.wishes_changed = true;
        }
        if let Some(i) = remove {
            self.wishes.remove(i);
            self.wishes_changed = true;
        }
    }

    fn teams(&self, ui: &mut Ui, cx: &Cx, d: &Draft) {
        let mut teams: Vec<_> = d.teams.iter().collect();
        // One's own first
        teams.sort_by_key(|t| t.user_id != cx.me);
        for t in teams {
            egui::Frame::new()
                .fill(theme::CARD)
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
                    ui.label(RichText::new(under).small().color(theme::MUTED));
                    for roster in 0..d.rosters.len() {
                        if let Some(name) = d.roster_name(roster) {
                            ui.label(RichText::new(name).size(14.0).color(theme::ACCENT));
                        }
                        for p in d
                            .picks
                            .iter()
                            .filter(|p| p.user_id == t.user_id && p.roster == roster)
                        {
                            let price = p.price.map_or(String::new(), |p| format!(" · {p}"));
                            ui.horizontal(|ui| {
                                portrait(ui, cx.api, p.pdga_number, 26.0);
                                let text = format!("{} · {}{price}", p.division.label(), p.player);
                                ui.add(egui::Label::new(RichText::new(text).size(14.0)).truncate());
                            });
                        }
                    }
                });
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some(confirm) = self.confirm else { return };
        let draft = self.page.ok().and_then(|p| p.draft.clone());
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
                    let path = self.path("/control/cancel");
                    self.submit.start(cx.api.post(&path, None::<&()>));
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
                    let body = json!({
                        "pdga_number": number,
                        "division": division,
                        "roster": self.roster,
                        "bid": auction.then_some(self.first_bid),
                    });
                    let path = self.path("/pick");
                    self.submit.start(cx.api.post(&path, Some(&body)));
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
                        theme::ACCENT
                    } else {
                        Color32::TRANSPARENT
                    };
                    egui::Frame::new()
                        .fill(theme::CARD)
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
                                ui.add(egui::Label::new(text.color(theme::ACCENT)).extend());
                                let name = RichText::new(&p.player).strong();
                                ui.add(egui::Label::new(name).extend());
                            });
                        });
                }
            });
        });
}

/// The latest first.
fn picks(ui: &mut Ui, api: &Api, d: &Draft) {
    if d.picks.is_empty() {
        widgets::muted(ui, "No picks yet.");
    }
    let round = d.teams.len().max(1);
    for (i, p) in d.picks.iter().enumerate().rev() {
        let price = p.price.map_or(String::new(), |p| format!(" for {p}"));
        let to = d
            .roster_name(p.roster)
            .map_or(String::new(), |r| format!(" to {r}"));
        // Nobody has turns of their own in an auction
        let number = if d.settings.model == DraftModel::Auction {
            format!("{}", i + 1)
        } else {
            format!("{}.{}", i / round + 1, i % round + 1)
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(number).color(theme::MUTED).monospace());
            portrait(ui, api, p.pdga_number, 28.0);
            ui.add(
                egui::Label::new(format!(
                    "{}: {} ({}){to}{price}",
                    d.name(p.user_id),
                    p.player,
                    p.division.label()
                ))
                .wrap(),
            );
        });
    }
}

/// `gone` when nobody can get the player any more; `taken` tells who has.
fn player_row(
    ui: &mut Ui,
    api: &Api,
    p: &PoolPlayer,
    gone: bool,
    taken: Option<String>,
    buttons: impl FnOnce(&mut Ui),
) {
    egui::Frame::new()
        .fill(if gone { Color32::TRANSPARENT } else { theme::CARD })
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.scope(|ui| {
                    if gone {
                        ui.multiply_opacity(0.4);
                    }
                    portrait(ui, api, p.pdga_number, 40.0);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.push_id((p.pdga_number, p.division), buttons);
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        let mut name = RichText::new(&p.name).strong();
                        if gone {
                            name = name.strikethrough().color(theme::MUTED);
                        }
                        ui.add(egui::Label::new(name).truncate());
                        // Who has the player comes first, as the line can be cut
                        let (about, color) = match &taken {
                            Some(taken) => (format!("{taken} · {}", p.about()), theme::ACCENT),
                            None => (p.about(), theme::MUTED),
                        };
                        ui.add(egui::Label::new(RichText::new(about).small().color(color)).truncate());
                    });
                });
            });
        });
}
