//! The frame around the pages: session, address, top bar.

use crate::api::{Api, Load, Submit};
use crate::login_form;
use crate::picks::PicksPage;
use crate::route::Route;
use crate::scores::ScoresPage;
use crate::theme;
use crate::tournament::TournamentPage;
use crate::tournaments::TournamentsPage;
use crate::widgets::{Cx, Toasts};
use egui::RichText;
use serde::Serialize;

enum Session {
    /// Asking the server who the cookie belongs to.
    Checking(Load<i32>),
    LoggedOut,
    LoggedIn(i32),
}

enum Page {
    Tournaments(TournamentsPage),
    Tournament(TournamentPage),
    Picks(PicksPage),
    Scores(ScoresPage),
}

#[derive(Serialize)]
struct Credentials {
    username: String,
    password: String,
}

pub struct App {
    api: Api,
    session: Session,
    login: Submit,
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
            session: Session::Checking(Load::new(api.get("/my-id"))),
            api,
            login: Submit::default(),
            logout: Submit::default(),
            route: Route::parse(&current_hash()),
            page: None,
            toasts: Toasts::default(),
        }
    }

    fn check_session(&mut self) {
        self.session = Session::Checking(Load::new(self.api.get("/my-id")));
    }

    /// Everything before login. Returns the user's id once known.
    fn logged_in(&mut self, ui: &mut egui::Ui) -> Option<i32> {
        if let Session::Checking(load) = &mut self.session {
            if load.poll(&self.api) {
                self.session = match load.get() {
                    Some(Ok(id)) => Session::LoggedIn(*id),
                    Some(Err(_)) | None => Session::LoggedOut,
                };
                self.api.take_unauthorized();
            }
        }
        if self.api.take_unauthorized() && matches!(self.session, Session::LoggedIn(_)) {
            self.session = Session::LoggedOut;
            self.page = None;
            self.login.error = Some("Your session has ended. Log in again.".into());
        }
        match &self.session {
            Session::LoggedIn(id) => {
                login_form::hide();
                return Some(*id);
            }
            Session::Checking(_) => {
                egui::CentralPanel::default().show(ui, |ui| ui.centered_and_justified(|ui| ui.spinner()));
            }
            Session::LoggedOut => {
                egui::CentralPanel::default().show(ui, |_| {});
                if let Some(sent) = login_form::take().filter(|_| !self.login.busy()) {
                    let path = if sent.register { "/create-user" } else { "/login" };
                    let body = Credentials {
                        username: sent.username.trim().to_owned(),
                        password: sent.password,
                    };
                    self.login.start(self.api.post(path, Some(&body)));
                }
                if self.login.poll(&self.api) {
                    self.check_session();
                }
                login_form::show(self.login.busy(), self.login.error.as_deref().unwrap_or(""));
            }
        }
        None
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, go: &mut Option<Route>) {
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
                ui.label(
                    RichText::new("Rustling Chains")
                        .size(18.0)
                        .strong()
                        .color(theme::ACCENT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(!self.logout.busy(), egui::Button::new("Log out"))
                        .clicked()
                    {
                        self.logout.start(self.api.post("/logout", None::<&()>));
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
        self.top_bar(ui, &mut go);
        let mut cx = Cx {
            api: &self.api,
            me,
            go: &mut go,
            toasts: &mut self.toasts,
        };
        let route = self.route;
        let page = self.page.get_or_insert_with(|| match route {
            Route::Tournaments => Page::Tournaments(TournamentsPage::new(&cx)),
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
                    let max = if matches!(route, Route::Tournament(_)) {
                        1200.0
                    } else {
                        700.0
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
                                    Page::Tournaments(p) => p.show(ui, &mut cx),
                                    Page::Tournament(p) => p.show(ui, &mut cx),
                                    Page::Picks(p) => p.show(ui, &mut cx),
                                    Page::Scores(p) => p.show(ui, &mut cx),
                                }
                                ui.add_space(60.0);
                            },
                        );
                    });
                });
        });
        self.toasts.show(ui.ctx());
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
