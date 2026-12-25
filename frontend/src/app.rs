//! The frame around the pages: session, address, top bar.

use crate::account::{AccountPage, EmailForm};
use crate::admin::AdminPage;
use crate::admin_tournament::AdminTournamentPage;
use crate::api::{Api, Load, Submit};
use crate::login_form::{self, Mode, Sent};
use crate::picks::PicksPage;
use crate::points_page::PointsPage;
use crate::route::{reset_token, Route};
use crate::scores::ScoresPage;
use crate::theme;
use crate::tournament::TournamentPage;
use crate::tournaments::TournamentsPage;
use crate::types::Me;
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
    Scores(ScoresPage),
    Account(AccountPage),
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
    route: Route,
    page: Option<Page>,
    toasts: Toasts,
}

impl App {
    pub fn new(cc: &eframe::CreationContext) -> Self {
        theme::apply(&cc.egui_ctx);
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
            route: Route::parse(&current_hash()),
            page: None,
            toasts: Toasts::default(),
        }
    }

    fn check_session(&mut self) {
        self.session = Session::Checking(Load::new(self.api.get("/me")));
    }

    /// Everything before login. Returns the user once known.
    fn logged_in(&mut self, ui: &mut egui::Ui) -> Option<Rc<Me>> {
        if let Session::Checking(load) = &mut self.session {
            if load.poll(&self.api) {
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
            .fill(theme::CARD)
            .inner_margin(egui::Margin::symmetric(14, 8));
        egui::Panel::top("top").frame(frame).show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(parent) = self.route.parent() {
                    if ui.button("⏴ Back").clicked() {
                        *go = Some(parent);
                    }
                }
                // A phone has no room for the name beside all the buttons.
                if ui.available_width() > 320.0 {
                    ui.label(
                        RichText::new("Rustling Chains")
                            .size(18.0)
                            .strong()
                            .color(theme::ACCENT),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Account").clicked() {
                        *go = Some(Route::Account);
                    }
                    if me.admin && ui.button("Admin").clicked() {
                        *go = Some(Route::Admin);
                    }
                });
            });
            if let Some(e) = &self.logout.error {
                crate::widgets::error(ui, e);
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // The address changed: a link, or the browser's back button.
        let route = Route::parse(&current_hash());
        if route != self.route {
            self.route = route;
            self.page = None;
        }
        let Some(me) = self.logged_in(ui) else { return };
        if self.logout.poll(&self.api) {
            self.session = Session::LoggedOut;
            self.page = None;
            self.login.error = None;
            set_hash(Route::Tournaments);
            ui.ctx().request_repaint();
            return;
        }

        let mut go = None;
        let mut ask = None;
        self.top_bar(ui, &me, &mut go);
        let mut cx = Cx {
            api: &self.api,
            me: me.id,
            user: &me,
            ask: &mut ask,
            go: &mut go,
            toasts: &mut self.toasts,
        };
        let route = self.route;
        let email = &mut self.email;
        let page = self.page.get_or_insert_with(|| match route {
            Route::Account => Page::Account(AccountPage::default()),
            Route::Admin => Page::Admin(AdminPage::new(&cx)),
            Route::AdminTournament(id) => Page::AdminTournament(AdminTournamentPage::new(&cx, id)),
            Route::Tournaments => Page::Tournaments(TournamentsPage::new(&cx)),
            Route::Points(id) => Page::Points(PointsPage::new(&cx, id)),
            Route::Tournament(id) => Page::Tournament(TournamentPage::new(&cx, id)),
            Route::Picks { tournament, user } => Page::Picks(PicksPage::new(&cx, tournament, user)),
            Route::Scores {
                tournament,
                competition,
            } => Page::Scores(ScoresPage::new(&cx, tournament, competition)),
        });
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(route.hash())
                .auto_shrink(false)
                .show(ui, |ui| {
                    // Only the three columns of a tournament need a wide page.
                    let max = match route {
                        Route::Tournament(_) => 1200.0,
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
                                    Page::Account(p) => p.show(ui, &mut cx),
                                    Page::Admin(p) => p.show(ui, &mut cx),
                                    Page::AdminTournament(p) => p.show(ui, &mut cx),
                                    Page::Tournaments(p) => p.show(ui, &mut cx),
                                    Page::Tournament(p) => p.show(ui, &mut cx),
                                    Page::Picks(p) => p.show(ui, &mut cx),
                                    Page::Points(p) => p.show(ui, &mut cx),
                                    Page::Scores(p) => p.show(ui, &mut cx),
                                }
                                ui.add_space(60.0);
                            },
                        );
                    });
                });
        });
        self.toasts.show(ui.ctx());
        match ask {
            Some(Ask::LogOut) if !self.logout.busy() => {
                self.logout.start(self.api.post("/logout", None::<&()>));
            }
            Some(Ask::ReloadMe) => self.check_session(),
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
