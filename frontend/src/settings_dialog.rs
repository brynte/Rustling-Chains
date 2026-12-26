//! Changes a tournament that exists already.

use crate::api::{Load, Submit};
use crate::roster_fields;
use crate::types::{Division, Participant, TournamentSettings};
use crate::whole_roster;
use crate::widgets::{self, Cx};
use egui::Ui;

pub struct SettingsDialog {
    path: String,
    /// The owner of a sub-tournament follows the main one.
    sub: bool,
    saved: Load<TournamentSettings>,
    draft: Option<TournamentSettings>,
    submit: Submit,
}

pub enum Outcome {
    Open,
    Cancelled,
    Saved,
}

impl SettingsDialog {
    pub fn new(cx: &Cx, tournament: i32, sub: bool) -> Self {
        let path = format!("/fantasy-tournament/{tournament}/settings");
        Self {
            saved: Load::new(cx.api.get(&path)),
            path,
            sub,
            draft: None,
            submit: Submit::default(),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, cx: &mut Cx, participants: &[Participant]) -> Outcome {
        if self.saved.poll(cx.api) {
            self.draft = self.saved.ok().cloned();
        }
        if self.submit.poll(cx.api) {
            return Outcome::Saved;
        }
        let busy = self.submit.busy();
        let ((send, cancel), close) = widgets::dialog(ctx, "Settings", |ui| {
            let ready = match (&mut self.draft, self.saved.ok()) {
                (Some(draft), Some(saved)) => {
                    ui.add_enabled_ui(!busy, |ui| fields(ui, draft, saved, self.sub, participants));
                    draft != saved && !draft.name.trim().is_empty() && !draft.divisions.is_empty()
                }
                _ => {
                    widgets::loaded(ui, &self.saved, |_, _| {});
                    false
                }
            };
            if let Some(e) = &self.submit.error {
                widgets::error(ui, e);
            }
            widgets::dialog_buttons(ui, "Save", ready, busy)
        });
        if let (true, Some(draft)) = (send, &self.draft) {
            self.submit.start(cx.api.post(&self.path, Some(draft)));
        } else if (cancel || close) && !busy {
            return Outcome::Cancelled;
        }
        Outcome::Open
    }
}

/// Whether there may be picks without a place after the change.
fn shrinks(draft: &TournamentSettings, saved: &TournamentSettings) -> bool {
    // What everyone could have in a division, or in all, before
    let most = if draft.shared_slots && !saved.shared_slots {
        saved.max_picks_per_user * saved.divisions.len() as i32
    } else {
        saved.max_picks_per_user
    };
    let has = |d: &Division| {
        draft.divisions.contains(d) || (draft.whole_roster && whole_roster::in_part(draft, *d))
    };
    draft.max_picks_per_user < most || saved.divisions.iter().any(|d| !has(d))
}

fn fields(
    ui: &mut Ui,
    draft: &mut TournamentSettings,
    saved: &TournamentSettings,
    sub: bool,
    participants: &[Participant],
) {
    ui.label("Name");
    ui.add(widgets::field(&mut draft.name).desired_width(f32::INFINITY));
    crate::division_fields::show(ui, &mut draft.divisions);
    if draft.in_main {
        widgets::muted(
            ui,
            "There is one roster for all competitions. Its size and how many count are in the main tournament's settings.",
        );
        return;
    }
    if !sub {
        whole_roster::choice(ui, draft, saved);
    }
    if draft.whole_roster {
        whole_roster::fields(ui, draft);
    } else {
        separate(ui, draft, saved);
    }
    if shrinks(draft, saved) || whole_roster::may_remove(draft, saved) {
        ui.checkbox(&mut draft.remove_picks, "Remove picks that no longer fit");
        widgets::muted(
            ui,
            "Otherwise nothing is saved if someone has such a pick. Removed picks do not come back.",
        );
    } else {
        draft.remove_picks = false;
    }
    if !sub {
        owner(ui, draft, saved, participants);
    }
}

/// The slots when each tournament has a roster of its own.
fn separate(ui: &mut Ui, draft: &mut TournamentSettings, saved: &TournamentSettings) {
    roster_fields::show(
        ui,
        &mut draft.max_picks_per_user,
        &mut draft.bench_size,
        &mut draft.shared_slots,
        draft.divisions.len(),
    );
    if draft.shared_slots != saved.shared_slots {
        widgets::muted(
            ui,
            "The picks get new slot numbers. Those on the bench stay there if there is room.",
        );
    }
    if draft.max_picks_per_user != saved.max_picks_per_user || draft.bench_size != saved.bench_size {
        widgets::muted(
            ui,
            "The last slots are the bench. Points already given stay as they are.",
        );
    }
}

fn owner(
    ui: &mut Ui,
    draft: &mut TournamentSettings,
    saved: &TournamentSettings,
    participants: &[Participant],
) {
    ui.label("Owner");
    let name = |id: i32| {
        participants
            .iter()
            .find(|p| p.user.id == id)
            .map_or("Unknown", |p| p.user.username.as_str())
    };
    egui::ComboBox::from_id_salt("owner")
        .width(ui.available_width() - 10.0)
        .selected_text(name(draft.owner_id))
        .show_ui(ui, |ui| {
            for p in participants {
                ui.selectable_value(&mut draft.owner_id, p.user.id, &p.user.username);
            }
        });
    if draft.owner_id != saved.owner_id {
        widgets::muted(
            ui,
            "Only the new owner and admins can then change the tournament.",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking() {
        let saved = TournamentSettings {
            name: "A".into(),
            owner_id: 1,
            max_picks_per_user: 3,
            bench_size: 1,
            shared_slots: false,
            divisions: Division::OPEN.to_vec(),
            whole_roster: false,
            groups: Vec::new(),
            in_main: false,
            remove_picks: false,
        };
        let with = |f: fn(&mut TournamentSettings)| {
            let mut s = saved.clone();
            f(&mut s);
            shrinks(&s, &saved)
        };
        assert!(!with(|s| s.max_picks_per_user = 5));
        assert!(!with(|s| s.bench_size = 0));
        assert!(with(|s| s.max_picks_per_user = 2));
        assert!(with(|s| s.divisions = vec![Division::Mpo]));
        assert!(with(|s| (s.shared_slots, s.max_picks_per_user) = (true, 5)));
        assert!(!with(|s| (s.shared_slots, s.max_picks_per_user) = (true, 6)));
    }
}
