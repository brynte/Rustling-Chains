//! The form for a new tournament or sub-tournament.

use crate::api::Submit;
use crate::types::{CreateTournament, Division};
use crate::widgets::{self, Cx};

pub struct CreateDialog {
    title: &'static str,
    path: String,
    name: String,
    max_picks: i32,
    bench: i32,
    divisions: [bool; 2],
    submit: Submit,
}

pub enum Outcome {
    Open,
    Cancelled,
    Created,
}

impl CreateDialog {
    pub fn new(title: &'static str, path: String) -> Self {
        Self {
            title,
            path,
            name: String::new(),
            max_picks: 3,
            bench: 1,
            divisions: [true, true],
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
            ui.horizontal(|ui| {
                ui.label("Picks per player");
                ui.add(egui::DragValue::new(&mut self.max_picks).range(1..=50));
            });
            self.bench = self.bench.min(self.max_picks - 1);
            ui.horizontal(|ui| {
                ui.label("Of them on the bench");
                ui.add(egui::DragValue::new(&mut self.bench).range(0..=self.max_picks - 1));
            });
            ui.horizontal(|ui| {
                ui.label("Divisions");
                for (on, division) in self.divisions.iter_mut().zip(Division::ALL) {
                    ui.checkbox(on, division.label());
                }
            });
            if let Some(e) = &self.submit.error {
                widgets::error(ui, e);
            }
            let ready = !self.name.trim().is_empty() && self.divisions.contains(&true);
            let (ok, cancel) = widgets::dialog_buttons(ui, "Create", ready, self.submit.busy());
            (
                ok || (ready && !self.submit.busy() && widgets::entered(ui, &name)),
                cancel,
            )
        });
        if send {
            self.submit.start(
                cx.api.post(
                    &self.path,
                    Some(&CreateTournament {
                        name: self.name.trim().to_owned(),
                        max_picks_per_user: self.max_picks,
                        amount_in_bench: self.bench,
                        divisions: Division::ALL
                            .into_iter()
                            .zip(self.divisions)
                            .filter_map(|(d, on)| on.then_some(d))
                            .collect(),
                    }),
                ),
            );
        } else if (cancel || close) && !self.submit.busy() {
            return Outcome::Cancelled;
        }
        Outcome::Open
    }
}
