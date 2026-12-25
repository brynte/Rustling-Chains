//! What the placements are worth in a tournament. Everyone can look; the owner
//! can choose another system and adjust it.

use crate::api::{Load, Submit};
use crate::types::{HolePoints, Level, Scoring, Tournament, TournamentScoring};
use crate::widgets::{self, Cx};
use egui::{DragValue, Ui};

const MAX_PLACES: usize = 200;

pub struct PointsPage {
    id: i32,
    tournament: Load<Tournament>,
    saved: Load<TournamentScoring>,
    /// As it is being edited.
    draft: Option<Scoring>,
    submit: Submit,
}

impl PointsPage {
    pub fn new(cx: &Cx, id: i32) -> Self {
        Self {
            id,
            tournament: Load::new(cx.api.get(&format!("/fantasy-tournament/{id}"))),
            saved: Load::new(cx.api.get(&path(id))),
            draft: None,
            submit: Submit::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.tournament.poll(cx.api);
        if self.saved.poll(cx.api) {
            self.draft = self.saved.ok().map(|s| s.current.clone());
        }
        if self.submit.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Points saved");
            self.saved.reload(cx.api.get(&path(self.id)));
        }
        let editable = self.tournament.ok().is_some_and(|t| cx.controls(t.owner_id));
        widgets::loaded(ui, &self.tournament, |ui, t| {
            ui.heading(format!("Points in {}", t.name));
        });
        let (Some(draft), Some(saved)) = (&mut self.draft, self.saved.ok()) else {
            return widgets::loaded(ui, &self.saved, |_, _| {});
        };
        let changed = *draft != saved.current;

        widgets::section(ui, "System");
        let preset = saved.presets.iter().find(|p| p.scoring.same_places(draft));
        ui.add_enabled_ui(editable && !self.submit.busy(), |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut chosen = None;
                for p in &saved.presets {
                    let current = preset.is_some_and(|c| c.name == p.name);
                    if ui.selectable_label(current, &p.name).clicked() {
                        chosen = Some(p.scoring.clone());
                    }
                }
                // Not a button: it is what a changed system is called.
                if preset.is_none() {
                    let _ = ui.selectable_label(true, "Custom");
                }
                if let Some(mut scoring) = chosen {
                    // They are chosen on their own below
                    scoring.holes = draft.holes.take();
                    *draft = scoring;
                }
            });
        });
        widgets::muted(
            ui,
            preset.map_or("Your own points and percentages.", |p| p.about.as_str()),
        );
        if editable {
            save_bar(ui, cx, self.id, draft, saved, changed, &mut self.submit);
        }

        ui.add_enabled_ui(editable && !self.submit.busy(), |ui| {
            widgets::section(ui, "Tiers");
            widgets::muted(ui, "How much of the points each tier gives.");
            tiers(ui, draft);
            widgets::section(ui, "Places");
            widgets::muted(
                ui,
                "Players who share a place get the average of the places they fill.",
            );
            places(ui, draft, editable);
            widgets::section(ui, "Holes");
            holes(ui, &mut draft.holes);
        });
    }
}

fn path(id: i32) -> String {
    format!("/fantasy-tournament/{id}/scoring")
}

fn save_bar(
    ui: &mut Ui,
    cx: &Cx,
    id: i32,
    draft: &mut Scoring,
    saved: &TournamentScoring,
    changed: bool,
    submit: &mut Submit,
) {
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        let can = changed && !submit.busy();
        if ui.add_enabled(can, widgets::primary_button("Save")).clicked() {
            submit.start(cx.api.post(&path(id), Some(&*draft)));
        }
        if ui.add_enabled(can, egui::Button::new("Undo changes")).clicked() {
            *draft = saved.current.clone();
        }
        if submit.busy() {
            ui.spinner();
        }
    });
    // Always there, so that nothing moves when something is changed.
    widgets::muted(
        ui,
        "Results that are in already are counted again when you save. Points set by an admin stay.",
    );
    if let Some(e) = &submit.error {
        widgets::error(ui, e);
    }
}

fn tiers(ui: &mut Ui, draft: &mut Scoring) {
    let win = draft.places.first().copied().unwrap_or(0);
    egui::Grid::new("tiers")
        .num_columns(3)
        .spacing([16.0, 8.0])
        .show(ui, |ui| {
            for level in Level::ALL {
                let percent = draft.levels.entry(level).or_insert(0);
                ui.label(level.label());
                ui.add(DragValue::new(percent).range(0..=1000).speed(1.0).suffix(" %"));
                let points = (f64::from(win) * f64::from(*percent) / 100.0).round();
                widgets::muted(ui, &format!("{points} for the win"));
                ui.end_row();
            }
        });
}

fn holes(ui: &mut Ui, holes: &mut Option<HolePoints>) {
    let mut on = holes.is_some();
    if ui
        .checkbox(&mut on, "Birdies, eagles and so on give points too")
        .changed()
    {
        *holes = on.then(HolePoints::default);
    }
    widgets::muted(
        ui,
        "Added to the points for the place before the tier's percentage. They can make a score negative.",
    );
    let Some(h) = holes else { return };
    egui::Grid::new("holes").spacing([16.0, 8.0]).show(ui, |ui| {
        for (name, points) in [
            ("Ace", &mut h.ace),
            ("Albatross", &mut h.albatross),
            ("Eagle", &mut h.eagle),
            ("Birdie", &mut h.birdie),
            ("Par", &mut h.par),
            ("Bogey", &mut h.bogey),
            ("Double bogey", &mut h.double_bogey),
            ("Worse", &mut h.worse),
            ("A round without a bogey", &mut h.clean_round),
            ("Three birdies in a row", &mut h.streak),
        ] {
            ui.label(name);
            ui.add(DragValue::new(points).range(-1000..=1000).speed(0.1));
            ui.end_row();
        }
    });
}

fn places(ui: &mut Ui, draft: &mut Scoring, editable: bool) {
    let columns = ((ui.available_width() / 125.0) as usize).clamp(2, 6);
    egui::Grid::new("places")
        .num_columns(columns * 2)
        .spacing([10.0, 8.0])
        .show(ui, |ui| {
            for (i, points) in draft.places.iter_mut().enumerate() {
                ui.label(format!("{}.", i + 1));
                ui.add(DragValue::new(points).range(0..=10_000).speed(0.5));
                if (i + 1) % columns == 0 {
                    ui.end_row();
                }
            }
        });
    if !editable {
        return;
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let more = draft.places.len() < MAX_PLACES;
        if ui.add_enabled(more, egui::Button::new("Add a place")).clicked() {
            draft.places.push(draft.places.last().copied().unwrap_or(0));
        }
        let fewer = draft.places.len() > 1;
        if ui
            .add_enabled(fewer, egui::Button::new("Remove the last place"))
            .clicked()
        {
            draft.places.pop();
        }
    });
}
