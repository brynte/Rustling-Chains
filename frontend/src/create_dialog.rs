//! The form for a new tournament or sub-tournament.

use crate::api::Submit;
use crate::division_fields;
use crate::roster_fields;
use crate::types::{CreateTournament, Division, Places};
use crate::whole_roster;
use crate::widgets::{self, Cx};

pub struct CreateDialog {
    title: &'static str,
    path: String,
    name: String,
    max_picks: i32,
    bench: i32,
    shared: bool,
    divisions: Vec<Division>,
    /// How many count, when the roster is the main tournament's.
    places: Option<Vec<Places>>,
    submit: Submit,
}

pub enum Outcome {
    Open,
    Cancelled,
    Created,
}

impl CreateDialog {
    pub fn new(title: &'static str, path: String, in_main: bool) -> Self {
        Self {
            title,
            path,
            name: String::new(),
            max_picks: 3,
            bench: 1,
            shared: false,
            divisions: Division::OPEN.to_vec(),
            places: in_main.then(Vec::new),
            submit: Submit::default(),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, cx: &mut Cx) -> Outcome {
        if self.submit.poll(cx.api) {
            return Outcome::Created;
        }
        let ((send, cancel), close) = widgets::dialog(ctx, self.title, |ui| {
            ui.label("Name");
            let name = ui.add(widgets::field(&mut self.name).desired_width(f32::INFINITY));
            if self.name.is_empty() && !self.submit.busy() && ui.memory(|m| m.focused().is_none()) {
                name.request_focus();
            }
            division_fields::show(ui, &mut self.divisions);
            if let Some(places) = &mut self.places {
                whole_roster::follow(places, &self.divisions, 1);
                ui.label("How many count in each competition here");
                whole_roster::counts(ui, places);
                widgets::muted(ui, "The players come from the main tournament's roster.");
            } else {
                roster_fields::show(
                    ui,
                    &mut self.max_picks,
                    &mut self.bench,
                    &mut self.shared,
                    self.divisions.len(),
                );
            }
            if let Some(e) = &self.submit.error {
                widgets::error(ui, e);
            }
            let ready = !self.name.trim().is_empty() && !self.divisions.is_empty();
            let (ok, cancel) = widgets::dialog_buttons(ui, "Create", ready, self.submit.busy());
            (
                ok || (ready && !self.submit.busy() && widgets::entered(ui, &name)),
                cancel,
            )
        });
        if send {
            self.submit.start(cx.api.post(
                &self.path,
                Some(&CreateTournament {
                    name: self.name.trim().to_owned(),
                    max_picks_per_user: self.max_picks,
                    amount_in_bench: self.bench,
                    shared_slots: self.shared,
                    divisions: self.divisions.clone(),
                    places: self.places.clone().unwrap_or_default(),
                }),
            ));
        } else if (cancel || close) && !self.submit.busy() {
            return Outcome::Cancelled;
        }
        Outcome::Open
    }
}
