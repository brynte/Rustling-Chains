//! The frame around the pages: session, address, top bar.

use crate::account::{AccountPage, EmailForm};
use crate::admin::AdminPage;
use crate::admin_tournament::AdminTournamentPage;
use crate::api::{segment, Api, Load, Submit};
use crate::background::Background;
use crate::bids_page::BidsPage;
use crate::board_page::BoardPage;
use crate::broadcast::Popup;
use crate::charts_page::ChartsPage;
use crate::chat_page::ChatPage;
use crate::computers_page::ComputersPage;
use crate::details::Details;
use crate::draft_page::DraftPage;
use crate::formats_page::FormatPage;
use crate::forum::ForumPage;
use crate::forum_post::ForumPostPage;
use crate::links;
use crate::login_form::{self, Mode, Sent};
use crate::notifications::{NotificationsPage, INBOX};
use crate::picks::PicksPage;
use crate::player_page::PlayerPage;
use crate::points_page::PointsPage;
use crate::report_page::ReportPage;
use crate::route::{invite_token, reset_token, Route};
use crate::rules_page::RulesPage;
use crate::scores::ScoresPage;
use crate::season_page::SeasonPage;
use crate::sides_page::SidesPage;
use crate::theme::{self, Theme};
use crate::tournament::TournamentPage;
use crate::tournaments::TournamentsPage;
use crate::trades_page::TradesPage;
use crate::types::{Inbox, Me};
use crate::version::Version;
use crate::widgets::{Ask, Cx, Toasts};
use egui::RichText;
use serde_json::json;
use std::rc::Rc;

enum Session {
    /// Asking the server who the cookie belongs to.
    Checking(Load<Me>),
    LoggedOut,
    LoggedIn(Rc<Me>),
}

enum Page {
    Tournaments(TournamentsPage),
    Tournament(TournamentPage),
    Picks(PicksPage),
    Points(PointsPage),
    Draft(DraftPage),
    Scores(ScoresPage),
    Board(BoardPage),
    Rules(RulesPage),
    Season(SeasonPage),
    Bids(BidsPage),
    Trades(TradesPage),
    Chat(ChatPage),
    Format(FormatPage),
    Charts(ChartsPage),
    Sides(SidesPage),
    Computers(ComputersPage),
    Report(ReportPage),
    Player(PlayerPage),
    Forum(ForumPage),
    ForumPost(ForumPostPage),
    Account(AccountPage),
    Notifications(NotificationsPage),
    Admin(AdminPage),
    AdminTournament(AdminTournamentPage),
}

pub struct App {
    api: Api,
    session: Session,
    mode: Mode,
    login: Submit,
    /// Good news above the login form.
    info: &'static str,
    /// Shown to accounts without an e-mail address, which must give one first.
    email: EmailForm,
    logout: Submit,
    /// Using a mailed invitation, whose token is in the address until login.
    claim: Submit,
    invited: bool,
    route: Route,
    page: Option<Page>,
    popup: Popup,
    /// The pages of a tournament are shown as other participants see them.
    plain: bool,
    toasts: Toasts,
    background: Background,
    details: Details,
    version: Version,
    /// None while nobody is logged in.
    inbox: Option<Load<Inbox>>,
    inbox_fetched: f64,
    /// The latest notification that has been announced.
    announced: Option<i32>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        theme::start(&cc.egui_ctx);
        egui_extras::install_image_loaders(&cc.egui_ctx);
        login_form::install(&cc.egui_ctx);
        let api = Api::new(&origin(), cc.egui_ctx.clone());
        Self {
            session: Session::Checking(Load::new(api.get("/me"))),
            api,
            mode: Mode::Login,
            login: Submit::default(),
            info: "",
            email: EmailForm::default(),
            logout: Submit::default(),
            claim: Submit::default(),
            invited: false,
            route: Route::parse(&current_hash()),
            page: None,
            popup: Popup::default(),
            plain: false,
            toasts: Toasts::default(),
            background: Background::default(),
            details: Details::default(),
            version: Version::default(),
            inbox: None,
            inbox_fetched: 0.0,
            announced: None,
        }
    }

    fn check_session(&mut self) {
        self.session = Session::Checking(Load::new(self.api.get("/me")));
    }

    /// Looks for new notifications once a minute.
    fn poll_inbox(&mut self, ctx: &egui::Context) {
        const EVERY: f64 = 60.0;
        let now = ctx.input(|i| i.time);
        let Some(inbox) = &mut self.inbox else {
            self.inbox = Some(Load::new(self.api.get(INBOX)));
            self.inbox_fetched = now;
            self.announced = None;
            return;
        };
        if now - self.inbox_fetched > EVERY {
            inbox.reload(self.api.get(INBOX));
            self.inbox_fetched = now;
        }
        if inbox.poll(&self.api) {
            if let Some(i) = inbox.ok() {
                let latest = i.items.first();
                let id = latest.map_or(0, |n| n.id);
                // Not those that were there when the page was opened.
                if let (Some(before), Some(n)) = (self.announced, latest) {
                    if id > before && !n.read {
                        // The start page never tells a result
                        let quiet = n.result && self.route == Route::Tournaments;
                        self.toasts.add(
                            ctx,
                            if quiet {
                                "There is news in one of your tournaments"
                            } else {
                                &n.title
                            },
                        );
                        match &mut self.page {
                            Some(Page::Tournaments(p)) => p.refresh(&self.api),
                            Some(Page::Tournament(p)) => p.refresh(&self.api),
                            Some(Page::Picks(p)) => p.refresh(&self.api),
                            _ => {}
                        }
                    }
                }
                self.announced = Some(id);
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(EVERY as u64));
    }

    /// Everything before login. Returns the user once known.
    fn logged_in(&mut self, ui: &mut egui::Ui) -> Option<Rc<Me>> {
        if let Session::Checking(load) = &mut self.session {
            if load.poll(&self.api) {
                if let Some(me) = load.ok() {
                    let theme = me.theme.as_deref().and_then(Theme::from_id);
                    theme::change(ui.ctx(), theme.unwrap_or_default());
                }
                self.session = match load.ok() {
                    Some(me) => Session::LoggedIn(Rc::new(me.clone())),
                    None => Session::LoggedOut,
                };
                self.api.take_unauthorized();
            }
        }
        if self.api.take_unauthorized() && matches!(self.session, Session::LoggedIn(_)) {
            self.session = Session::LoggedOut;
            self.page = None;
            self.login.error = Some("Your session has ended. Log in again.".into());
        }
        // A mailed link works whoever is logged in.
        let hash = current_hash();
        let token = reset_token(&hash);
        if token.is_some() != (self.mode == Mode::Reset) {
            self.switch(if token.is_some() { Mode::Reset } else { Mode::Login });
        }
        if matches!(self.session, Session::LoggedOut) {
            let invited = invite_token(&hash).is_some();
            if invited && !self.invited {
                self.switch(Mode::Register);
                self.info = "You are invited to a tournament! Create an account to join, or go back and \
                             log in if you have one.";
            }
            self.invited = invited;
        }
        match &self.session {
            Session::LoggedIn(me) if token.is_none() => {
                login_form::hide();
                return Some(me.clone());
            }
            Session::Checking(_) if token.is_none() => {
                egui::CentralPanel::default().show(ui, |ui| ui.centered_and_justified(|ui| ui.spinner()));
            }
            _ => {
                egui::CentralPanel::default().show(ui, |_| {});
                self.login_form(token.unwrap_or_default());
            }
        }
        None
    }

    fn switch(&mut self, mode: Mode) {
        self.mode = mode;
        self.info = "";
        self.login.error = None;
    }

    fn login_form(&mut self, token: &str) {
        match login_form::take().filter(|_| !self.login.busy()) {
            Some(Sent::Switch(mode)) => {
                if self.mode == Mode::Reset {
                    set_hash(Route::Tournaments);
                }
                self.switch(mode);
            }
            Some(Sent::Fields {
                username,
                email,
                password,
            }) => {
                let username = username.trim();
                let (path, body) = match self.mode {
                    Mode::Login => ("/login", json!({"username": username, "password": password})),
                    Mode::Register => (
                        "/create-user",
                        json!({"username": username, "email": email, "password": password}),
                    ),
                    Mode::Forgot => ("/password-reset", json!({"login": username})),
                    Mode::Reset => (
                        "/password-reset/confirm",
                        json!({"token": token, "password": password}),
                    ),
                };
                self.info = "";
                self.login.start(self.api.post(path, Some(&body)));
            }
            None => {}
        }
        if self.login.poll(&self.api) {
            match self.mode {
                Mode::Login | Mode::Register => {
                    self.mode = Mode::Login;
                    self.check_session();
                    return;
                }
                Mode::Forgot => {
                    self.switch(Mode::Login);
                    self.info = "If there is such an account, a link is on its way to its e-mail address.";
                }
                Mode::Reset => {
                    // Every session of the account has ended.
                    self.session = Session::LoggedOut;
                    self.page = None;
                    set_hash(Route::Tournaments);
                    self.switch(Mode::Login);
                    self.info = "Your password is changed. Log in with the new one.";
                }
            }
        }
        login_form::show(login_form::State {
            mode: self.mode,
            busy: self.login.busy(),
            info: self.info,
            error: self.login.error.as_deref().unwrap_or(""),
        });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, me: &Me, go: &mut Option<Route>) {
        let frame = egui::Frame::new()
            .fill(theme::card())
            .inner_margin(egui::Margin::symmetric(14, 8));
        egui::Panel::top("top").frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(parent) = self.route.parent() {
                    if ui.button("⏴ Back").clicked() {
                        *go = Some(parent);
                    }
                }
                // A phone has no room for all of it beside the buttons.
                // There the board is found on the start page.
                let board = ui.ctx().content_rect().width() > 600.0;
                let buttons = if me.admin && !self.plain { 245.0 } else { 165.0 };
                let buttons = if board { buttons + 95.0 } else { buttons };
                let room = ui.available_width() - buttons;
                if room > 40.0 {
                    let logo = egui::Image::new(egui::include_image!("../favicon.png"))
                        .fit_to_exact_size(egui::Vec2::splat(32.0))
                        .sense(egui::Sense::click());
                    let logo = ui.add(logo).on_hover_cursor(egui::CursorIcon::PointingHand);
                    if logo.on_hover_text("All tournaments").clicked() {
                        *go = Some(Route::Tournaments);
                    }
                }
                if room > 190.0 {
                    ui.label(
                        RichText::new("Rustling Chains")
                            .size(18.0)
                            .strong()
                            .color(theme::accent()),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Account").clicked() {
                        *go = Some(Route::Account);
                    }
                    if me.admin && !self.plain && ui.button("Admin").clicked() {
                        *go = Some(Route::Admin);
                    }
                    let unread = self.inbox.as_ref().and_then(|i| i.ok()).map_or(0, |i| i.unread);
                    let bell = if unread > 0 {
                        crate::widgets::primary_button(&format!("🔔 {unread}"))
                    } else {
                        egui::Button::new("🔔")
                    };
                    if ui.add(bell).on_hover_text("Notifications").clicked() {
                        *go = Some(Route::Notifications);
                    }
                    if board {
                        let new = self.inbox.as_ref().and_then(|i| i.ok()).map_or(0, |i| i.forum);
                        let button = if new > 0 {
                            crate::widgets::primary_button(&format!("Board {new}"))
                        } else {
                            egui::Button::new("Board")
                        };
                        if ui.add(button).on_hover_text("Bulletin board").clicked() {
                            *go = Some(Route::Forum);
                        }
                    }
                });
            });
            if let Some(e) = &self.logout.error {
                crate::widgets::error(ui, e);
            }
        });
    }
}

/// Something to know on every page, with a button. True when it is clicked.
fn info_bar(ui: &mut egui::Ui, id: &'static str, text: &str, button: &str, enabled: bool) -> bool {
    let frame = egui::Frame::new()
        .fill(theme::info())
        .inner_margin(egui::Margin::symmetric(14, 8));
    egui::Panel::top(id)
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(text).color(egui::Color32::WHITE));
                ui.add_enabled(enabled, egui::Button::new(button)).clicked()
            })
            .inner
        })
        .inner
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // The address changed: a link, or the browser's back button.
        let route = Route::parse(&current_hash());
        if route != self.route {
            self.route = route;
            self.page = None;
            self.plain &= route.in_tournament();
        }
        let Some(me) = self.logged_in(ui) else {
            self.inbox = None;
            self.popup = Popup::default();
            if matches!(self.session, Session::LoggedOut) {
                self.background = Background::default();
            }
            return;
        };
        self.poll_inbox(ui.ctx());
        if self.logout.poll(&self.api) {
            self.session = Session::LoggedOut;
            self.page = None;
            self.login.error = None;
            set_hash(Route::Tournaments);
            ui.ctx().request_repaint();
            return;
        }

        if let Some(token) = invite_token(&current_hash()).filter(|_| !self.claim.busy()) {
            let path = format!("/invitation/{}", segment(token));
            self.claim.start(self.api.post(&path, None::<&()>));
            set_hash(Route::Tournaments);
        }
        if self.claim.poll(&self.api) {
            self.toasts
                .add(ui.ctx(), "You are invited. The tournament is in the list");
            self.page = None;
        }
        if let Some(e) = self.claim.error.take() {
            self.toasts.add(ui.ctx(), e);
        }

        let mut go = None;
        let mut ask = None;
        if let Some(work) = self.background.poll(&self.api) {
            self.toasts.add(ui.ctx(), format!("{} is added", work.name));
            match &mut self.page {
                Some(Page::Tournament(p)) => p.competition_added(&self.api),
                Some(Page::AdminTournament(p)) => p.reload(&self.api),
                _ => {}
            }
        }
        self.top_bar(ui, &me, &mut go);
        if self.version.newer(ui.ctx(), &self.api) {
            let text = match self.route {
                Route::Practice(_) => {
                    "There is a new version of Rustling Chains. Reloading ends your practice draft."
                }
                _ => "There is a new version of Rustling Chains.",
            };
            // What waits to be added would be lost.
            if info_bar(ui, "version", text, "Reload", !self.background.busy()) {
                reload();
            }
        }
        if self.plain
            && info_bar(
                ui,
                "plain",
                "You see this as a participant does.",
                "Back to my view",
                true,
            )
        {
            self.plain = false;
            self.page = None;
        }
        if let Some(until) = me.results_until.filter(|_| self.route.in_tournament()) {
            let text = format!("Results are paused after {}.", until.format("%-d %B %Y"));
            if info_bar(ui, "results", &text, "Change", true) {
                go = Some(Route::Tournaments);
            }
        }
        let strip = self.background.show(ui, &self.api);
        self.details.at(self.route);
        let mut cx = Cx {
            api: &self.api,
            me: me.id,
            user: &me,
            plain: self.plain,
            ask: &mut ask,
            go: &mut go,
            toasts: &mut self.toasts,
            background: &mut self.background,
            details: &self.details,
            forum: self.inbox.as_ref().and_then(|i| i.ok()).map_or(0, |i| i.forum),
        };
        let route = self.route;
        let email = &mut self.email;
        let page = self.page.get_or_insert_with(|| match route {
            Route::Forum => Page::Forum(ForumPage::new(ui, &cx)),
            Route::ForumPost(id) => Page::ForumPost(ForumPostPage::new(ui, &cx, id)),
            Route::Account => Page::Account(AccountPage::default()),
            Route::Notifications => Page::Notifications(NotificationsPage::new(&cx)),
            Route::Admin => Page::Admin(AdminPage::new(&cx)),
            Route::AdminTournament(id) => Page::AdminTournament(AdminTournamentPage::new(&cx, id)),
            Route::Tournaments => Page::Tournaments(TournamentsPage::new(&cx)),
            Route::Draft(id) => Page::Draft(DraftPage::new(&cx, id)),
            Route::Points(id) => Page::Points(PointsPage::new(&cx, id)),
            Route::Rules(id) => Page::Rules(RulesPage::new(&cx, id)),
            Route::Season(id) => Page::Season(SeasonPage::new(&cx, id)),
            Route::Bids(id) => Page::Bids(BidsPage::new(&cx, id)),
            Route::Trades(id) => Page::Trades(TradesPage::new(&cx, id)),
            Route::Chat(id) => Page::Chat(ChatPage::new(&cx, id)),
            Route::Total(id) => Page::Format(FormatPage::total(&cx, id)),
            Route::Charts(id) => Page::Charts(ChartsPage::new(&cx, id)),
            Route::Matches(id) => Page::Format(FormatPage::matches(&cx, id)),
            Route::Guillotine(id) => Page::Format(FormatPage::guillotine(&cx, id)),
            Route::Sides(id) => Page::Sides(SidesPage::new(&cx, id)),
            Route::Computers(id) => Page::Computers(ComputersPage::new(&cx, id)),
            Route::Practice(id) => Page::Draft(DraftPage::practice(&cx, id)),
            Route::Report {
                tournament,
                competition,
            } => Page::Report(ReportPage::new(&cx, tournament, competition)),
            Route::Player { tournament, player } => Page::Player(PlayerPage::new(&cx, tournament, player)),
            Route::Tournament(id) => Page::Tournament(TournamentPage::new(&cx, id)),
            Route::Picks { tournament, user } => Page::Picks(PicksPage::new(&cx, tournament, user)),
            Route::Scores {
                tournament,
                competition,
            } => Page::Scores(ScoresPage::new(&cx, tournament, competition)),
            Route::Board {
                tournament,
                competition,
            } => Page::Board(BoardPage::new(&cx, tournament, competition)),
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(route.hash())
                .auto_shrink(false)
                .show(ui, |ui| {
                    // Only the three columns of a tournament need a wide page.
                    let max = match route {
                        Route::Tournament(_) | Route::Draft(_) | Route::Practice(_) | Route::Board { .. } => {
                            1200.0
                        }
                        Route::Admin | Route::AdminTournament(_) => 900.0,
                        _ => 700.0,
                    };
                    let width = ui.available_width().min(max);
                    let side = (ui.available_width() - width) / 2.0;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(side);
                        ui.allocate_ui_with_layout(
                            egui::vec2(width, 0.0),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.set_width(width);
                                ui.add_space(6.0);
                                match page {
                                    _ if me.email.is_none() => email.first(ui, &mut cx),
                                    Page::Forum(p) => p.show(ui, &mut cx),
                                    Page::ForumPost(p) => p.show(ui, &mut cx),
                                    Page::Account(p) => p.show(ui, &mut cx),
                                    Page::Notifications(p) => p.show(ui, &mut cx),
                                    Page::Admin(p) => p.show(ui, &mut cx),
                                    Page::AdminTournament(p) => p.show(ui, &mut cx),
                                    Page::Tournaments(p) => p.show(ui, &mut cx),
                                    Page::Tournament(p) => p.show(ui, &mut cx),
                                    Page::Picks(p) => p.show(ui, &mut cx),
                                    Page::Draft(p) => p.show(ui, &mut cx),
                                    Page::Points(p) => p.show(ui, &mut cx),
                                    Page::Scores(p) => p.show(ui, &mut cx),
                                    Page::Board(p) => p.show(ui, &mut cx),
                                    Page::Rules(p) => p.show(ui, &mut cx),
                                    Page::Season(p) => p.show(ui, &mut cx),
                                    Page::Bids(p) => p.show(ui, &mut cx),
                                    Page::Trades(p) => p.show(ui, &mut cx),
                                    Page::Chat(p) => p.show(ui, &mut cx),
                                    Page::Format(p) => p.show(ui, &mut cx),
                                    Page::Charts(p) => p.show(ui, &mut cx),
                                    Page::Sides(p) => p.show(ui, &mut cx),
                                    Page::Computers(p) => p.show(ui, &mut cx),
                                    Page::Report(p) => p.show(ui, &mut cx),
                                    Page::Player(p) => p.show(ui, &mut cx),
                                }
                                ui.add_space(60.0);
                            },
                        );
                    });
                });
        });
        let message = self
            .inbox
            .as_ref()
            .and_then(|i| i.ok())
            .and_then(|i| i.message.as_ref());
        if self.popup.show(ui.ctx(), &self.api, message) {
            ask = ask.or(Some(Ask::ReloadInbox));
        }
        self.toasts.show(ui.ctx(), strip);
        links::finish();
        match ask {
            Some(Ask::LogOut) if !self.logout.busy() => {
                crate::push::stop();
                self.logout.start(self.api.post("/logout", None::<&()>));
            }
            Some(Ask::ReloadMe) => self.check_session(),
            Some(Ask::ViewAsParticipant) => {
                self.plain = true;
                self.page = None;
                ui.ctx().request_repaint();
            }
            Some(Ask::ResultsUntil(results_until)) => {
                self.session = Session::LoggedIn(Rc::new(Me {
                    results_until,
                    ..(*me).clone()
                }));
                // It holds results
                self.details = Details::default();
                self.inbox_fetched = f64::MIN;
                ui.ctx().request_repaint();
            }
            Some(Ask::ResultsFromStart(results_from_start)) => {
                self.session = Session::LoggedIn(Rc::new(Me {
                    results_from_start,
                    ..(*me).clone()
                }));
                ui.ctx().request_repaint();
            }
            Some(Ask::ReloadInbox) => {
                if let Some(inbox) = &mut self.inbox {
                    inbox.reload(self.api.get(INBOX));
                }
            }
            _ => {}
        }
        if let Some(route) = go {
            set_hash(route);
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn location() -> Option<web_sys::Location> {
    web_sys::window().map(|w| w.location())
}

#[cfg(target_arch = "wasm32")]
fn origin() -> String {
    location().and_then(|l| l.origin().ok()).unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
fn current_hash() -> String {
    location().and_then(|l| l.hash().ok()).unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
fn set_hash(route: Route) {
    if let Some(l) = location() {
        l.set_hash(&route.hash()).ok();
    }
}

#[cfg(target_arch = "wasm32")]
fn reload() {
    if let Some(l) = location() {
        l.reload().ok();
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn reload() {}

#[cfg(not(target_arch = "wasm32"))]
fn origin() -> String {
    String::new()
}

#[cfg(not(target_arch = "wasm32"))]
fn current_hash() -> String {
    String::new()
}

#[cfg(not(target_arch = "wasm32"))]
fn set_hash(_: Route) {}
