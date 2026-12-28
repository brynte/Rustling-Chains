//! The user's own account: e-mail address, password and logging out.

use crate::api::{Load, Submit};
use crate::theme::{self, Theme};
use crate::types::MailSettings;
use crate::widgets::{self, Ask, Cx};
use egui::Ui;
use serde_json::json;

#[derive(Default)]
pub struct EmailForm {
    email: String,
    password: String,
    submit: Submit,
}

impl EmailForm {
    /// The page shown instead of all others until the account has an address.
    pub fn first(&mut self, ui: &mut Ui, cx: &mut Cx) {
        ui.heading("Add your e-mail address");
        ui.label("Every account needs one. A link is sent to it if you forget your password.");
        self.fields(ui, cx, false);
        ui.add_space(12.0);
        if ui.button("Log out").clicked() {
            *cx.ask = Some(Ask::LogOut);
        }
    }

    fn fields(&mut self, ui: &mut Ui, cx: &mut Cx, with_password: bool) {
        if self.submit.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "E-mail address saved");
            *cx.ask = Some(Ask::ReloadMe);
            *self = Self::default();
        }
        let mut entered = false;
        ui.label(if with_password {
            "New e-mail address"
        } else {
            "E-mail address"
        });
        let field = ui.add(widgets::field(&mut self.email).desired_width(340.0));
        entered |= widgets::entered(ui, &field);
        if with_password {
            ui.label("Current password");
            let field = ui.add(widgets::secret(&mut self.password));
            entered |= widgets::entered(ui, &field);
        }
        if let Some(e) = &self.submit.error {
            widgets::error(ui, e);
        }
        let ready = !self.submit.busy()
            && !self.email.trim().is_empty()
            && !(with_password && self.password.is_empty());
        let save = ui.add_enabled(ready, widgets::primary_button("Save address"));
        if ready && (save.clicked() || entered) {
            let password = with_password.then_some(&self.password);
            self.submit.start(cx.api.post(
                "/me/email",
                Some(&json!({"email": self.email.trim(), "password": password})),
            ));
        }
    }
}

#[derive(Default)]
pub struct AccountPage {
    email: EmailForm,
    current: String,
    new: String,
    repeat: String,
    submit: Submit,
    mails: Option<Load<MailSettings>>,
    /// As the boxes are ticked.
    ticked: Option<MailSettings>,
    save_mails: Submit,
    /// The secret address of the user's calendar.
    calendar: Option<Load<String>>,
    new_calendar: Submit,
    save_theme: Submit,
    save_results: Submit,
    /// What is being saved.
    from_start: bool,
}

impl AccountPage {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        ui.heading(&cx.user.username);
        widgets::muted(ui, cx.user.email.as_deref().unwrap_or_default());
        if ui.button("Log out").clicked() {
            *cx.ask = Some(Ask::LogOut);
        }

        self.appearance(ui, cx);
        self.results(ui, cx);
        crate::push::section(ui);
        self.mail_settings(ui, cx);
        self.calendar(ui, cx);

        widgets::section(ui, "Change password");
        if self.submit.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Password changed");
            (self.current, self.new, self.repeat) = Default::default();
        }
        let mut entered = false;
        for (label, text) in [
            ("Current password", &mut self.current),
            ("New password (at least 8 characters)", &mut self.new),
            ("New password again", &mut self.repeat),
        ] {
            ui.label(label);
            let field = ui.add(widgets::secret(text));
            entered |= widgets::entered(ui, &field);
        }
        let same = self.new == self.repeat;
        if !same && !self.repeat.is_empty() {
            widgets::error(ui, "The new passwords are not the same");
        }
        if let Some(e) = &self.submit.error {
            widgets::error(ui, e);
        }
        widgets::muted(ui, "Other browsers where you are logged in will be logged out.");
        let ready = !self.submit.busy() && same && !self.current.is_empty() && self.new.chars().count() >= 8;
        let save = ui.add_enabled(ready, widgets::primary_button("Change password"));
        if ready && (save.clicked() || entered) {
            self.submit.start(cx.api.post(
                "/me/password",
                Some(&json!({"current": self.current, "new": self.new})),
            ));
        }

        widgets::section(ui, "Change e-mail address");
        self.email.fields(ui, cx, true);
    }

    /// Seen at once, and saved for the user's other browsers.
    fn appearance(&mut self, ui: &mut Ui, cx: &mut Cx) {
        widgets::section(ui, "Appearance");
        self.save_theme.poll(cx.api);
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            for t in Theme::ALL {
                if sample(ui, t).clicked() {
                    chosen = Some(t);
                }
            }
        });
        if let Some(t) = chosen.filter(|t| *t != theme::current() && !self.save_theme.busy()) {
            theme::change(ui.ctx(), t);
            self.save_theme
                .start(cx.api.post("/me/theme", Some(&json!({"theme": t.id()}))));
        }
        if let Some(e) = &self.save_theme.error {
            widgets::error(ui, e);
        }
    }

    /// How the results of a competition open.
    fn results(&mut self, ui: &mut Ui, cx: &mut Cx) {
        widgets::section(ui, "Results");
        if self.save_results.poll(cx.api) {
            *cx.ask = Some(Ask::ResultsFromStart(self.from_start));
            cx.toasts.add(ui.ctx(), "Saved");
        }
        let now = cx.user.results_from_start;
        let mut chosen = now;
        ui.add_enabled_ui(!self.save_results.busy(), |ui| {
            ui.radio_value(&mut chosen, false, "Live: show results as they come");
            ui.radio_value(
                &mut chosen,
                true,
                "From the start: open after 0 holes, and I step forward",
            );
        });
        if chosen != now {
            self.from_start = chosen;
            self.save_results.start(
                cx.api
                    .post("/me/results/from-start", Some(&json!({"from_start": chosen}))),
            );
        }
        if let Some(e) = &self.save_results.error {
            widgets::error(ui, e);
        }
        widgets::muted(
            ui,
            "This is how a competition opens. You can pause the results of whole weeks on the start page.",
        );
    }

    fn calendar(&mut self, ui: &mut Ui, cx: &mut Cx) {
        const PATH: &str = "/my-calendar";
        widgets::section(ui, "Calendar");
        widgets::muted(
            ui,
            "Drafts, trading windows, bids and competitions in your own calendar app. Add this address as a \
             calendar subscription. Keep it to yourself: anyone who has it can see the calendar.",
        );
        let load = self.calendar.get_or_insert_with(|| Load::new(cx.api.get(PATH)));
        load.poll(cx.api);
        if self.new_calendar.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "The old address has stopped working");
            load.reload(cx.api.get(PATH));
        }
        widgets::loaded(ui, load, |ui, address| {
            ui.add(egui::Label::new(egui::RichText::new(address).small()).wrap());
            ui.horizontal(|ui| {
                if ui.button("Copy the address").clicked() {
                    ui.ctx().copy_text(address.clone());
                    cx.toasts.add(ui.ctx(), "Copied");
                }
                if ui
                    .add_enabled(!self.new_calendar.busy(), egui::Button::new("New address"))
                    .on_hover_text("The old one stops working")
                    .clicked()
                {
                    self.new_calendar.start(cx.api.post(PATH, None::<&()>));
                }
            });
        });
        if let Some(e) = &self.new_calendar.error {
            widgets::error(ui, e);
        }
    }

    /// Saved as soon as a box is ticked.
    fn mail_settings(&mut self, ui: &mut Ui, cx: &mut Cx) {
        const PATH: &str = "/me/mail-settings";
        let load = self.mails.get_or_insert_with(|| Load::new(cx.api.get(PATH)));
        if load.poll(cx.api) {
            self.ticked = load.ok().copied();
        }
        if self.save_mails.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Saved");
        }
        widgets::section(ui, "Notifications by e-mail");
        widgets::loaded(ui, load, |_, _| {});
        if let Some(ticked) = &mut self.ticked {
            let before = *ticked;
            ui.add_enabled_ui(!self.save_mails.busy(), |ui| {
                ui.checkbox(&mut ticked.window, "When my trading window opens");
                ui.checkbox(
                    &mut ticked.roster,
                    "When my roster is not full before a competition",
                );
                ui.checkbox(
                    &mut ticked.draft,
                    "When a draft starts, and when it is my turn in a slow one",
                );
                ui.checkbox(
                    &mut ticked.deals,
                    "When I am offered a trade, and how bids and trades went",
                );
                ui.checkbox(&mut ticked.report, "A report after each competition");
            });
            if *ticked != before {
                self.save_mails.start(cx.api.post(PATH, Some(&*ticked)));
            }
        }
        if let Some(e) = &self.save_mails.error {
            widgets::error(ui, e);
        }
        widgets::muted(ui, "On the site you always get them.");
    }
}

/// A small picture of a theme, with its name.
fn sample(ui: &mut Ui, theme: Theme) -> egui::Response {
    let (rect, click) = ui.allocate_exact_size(egui::vec2(150.0, 74.0), egui::Sense::click());
    let c = theme.palette();
    let chosen = theme == theme::current();
    let line = if chosen || click.hovered() || click.has_focus() {
        theme::accent()
    } else {
        theme::line()
    };
    let p = ui.painter();
    p.rect(
        rect,
        8.0,
        c.page,
        egui::Stroke::new(if chosen { 3.0 } else { 1.0 }, line),
        egui::StrokeKind::Inside,
    );
    let card = egui::Rect::from_min_max(
        rect.min + egui::vec2(10.0, 38.0),
        rect.max - egui::vec2(10.0, 10.0),
    );
    p.rect_filled(card, 5.0, c.card);
    p.circle_filled(card.left_center() + egui::vec2(14.0, 0.0), 7.0, c.accent);
    let bar = egui::Rect::from_min_size(card.left_center() + egui::vec2(28.0, -2.0), egui::vec2(66.0, 4.0));
    p.rect_filled(bar, 2.0, c.text);
    let name = if chosen {
        format!("✔ {}", theme.label())
    } else {
        theme.label().to_owned()
    };
    p.text(
        rect.min + egui::vec2(12.0, 11.0),
        egui::Align2::LEFT_TOP,
        name,
        egui::FontId::proportional(15.0),
        c.text,
    );
    click.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, chosen, theme.label())
    });
    click.on_hover_cursor(egui::CursorIcon::PointingHand)
}
