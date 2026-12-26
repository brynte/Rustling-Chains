//! One roster for the main tournament and its sub-tournaments, in order of
//! priority, and how many from it that count in their competitions.

use crate::types::{Division, Group, Places, TournamentSettings, TournamentStatus};
use crate::widgets;
use egui::Ui;

const MOST: i32 = 50;

/// Whether to have it. The counts begin as the slots that each tournament has.
pub fn choice(ui: &mut Ui, draft: &mut TournamentSettings, saved: &TournamentSettings) {
    ui.label("Rosters");
    let before = draft.whole_roster;
    ui.radio_value(
        &mut draft.whole_roster,
        false,
        "Own roster in each sub-tournament",
    );
    ui.radio_value(&mut draft.whole_roster, true, "One roster for all competitions");
    if draft.whole_roster == before {
        return;
    }
    if !draft.whole_roster {
        // Back to how it was, or something that can be saved
        (draft.shared_slots, draft.bench_size) = (saved.shared_slots, saved.bench_size);
        draft.max_picks_per_user = saved.max_picks_per_user;
        return;
    }
    if !draft.shared_slots {
        draft.max_picks_per_user = (draft.max_picks_per_user * draft.divisions.len() as i32).min(MOST);
    }
    (draft.shared_slots, draft.bench_size) = (true, 0);
}

pub fn fields(ui: &mut Ui, draft: &mut TournamentSettings) {
    ui.indent("whole roster", |ui| {
        widgets::muted(
            ui,
            "Everyone puts their players in order of priority. In each competition the first ones who play there count. The others are the bench.",
        );
    });
    ui.horizontal(|ui| {
        ui.label("Players in the roster");
        ui.add(egui::DragValue::new(&mut draft.max_picks_per_user).range(1..=MOST));
    });
    ui.label("How many count in each competition");
    let divisions = draft.divisions.clone();
    for (i, group) in draft.groups.iter_mut().enumerate() {
        if i == 0 {
            // The main tournament's divisions can be changed in the same form
            group.name.clone_from(&draft.name);
            follow(&mut group.places, &divisions, 1);
        }
        ui.push_id(i, |ui| {
            ui.strong(&group.name);
            counts(ui, &mut group.places);
        });
    }
    widgets::muted(ui, "Points already given stay as they are.");
}

pub fn counts(ui: &mut Ui, places: &mut [Places]) {
    ui.horizontal_wrapped(|ui| {
        for p in places {
            ui.label(p.division.label());
            ui.add(egui::DragValue::new(&mut p.count).range(0..=MOST));
            ui.add_space(8.0);
        }
    });
}

/// One for each of the divisions; new ones begin with `count`.
pub fn follow(places: &mut Vec<Places>, divisions: &[Division], count: i32) {
    if places.iter().map(|p| p.division).eq(divisions.iter().copied()) {
        return;
    }
    *places = divisions
        .iter()
        .map(|&division| Places {
            division,
            count: places
                .iter()
                .find(|p| p.division == division)
                .map_or(count, |p| p.count),
        })
        .collect();
}

/// Whether a sub-tournament has the division.
pub fn in_part(draft: &TournamentSettings, division: Division) -> bool {
    let parts = draft.groups.iter().skip(1);
    parts.flat_map(|g| &g.places).any(|p| p.division == division)
}

/// The sub-tournaments' own picks go when there is one roster for all.
pub fn may_remove(draft: &TournamentSettings, saved: &TournamentSettings) -> bool {
    draft.whole_roster && !saved.whole_roster && draft.groups.len() > 1
}

/// For example "3 MPO and 2 FPO".
fn list(places: &[Places]) -> String {
    let all: Vec<String> = places
        .iter()
        .filter(|p| p.count > 0)
        .map(|p| format!("{} {}", p.count, p.division.label()))
        .collect();
    match all.split_last() {
        None => "nobody".to_owned(),
        Some((last, [])) => last.clone(),
        Some((last, others)) => format!("{} and {last}", others.join(", ")),
    }
}

fn line(group: &Group) -> String {
    format!("{}: {}", group.name, list(&group.places))
}

pub fn explain(ui: &mut Ui, status: &TournamentStatus) {
    widgets::muted(
        ui,
        "This is the roster for all competitions, in order of priority. In each competition the first ones who play there count:",
    );
    for group in &status.groups {
        widgets::muted(ui, &line(group));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_and_describes() {
        let mut places = vec![Places {
            division: Division::Fpo,
            count: 3,
        }];
        follow(&mut places, &Division::OPEN, 1);
        assert_eq!(list(&places), "1 MPO and 3 FPO");
        places[0].count = 0;
        assert_eq!(list(&places), "3 FPO");
        follow(&mut places, &[Division::Mpo], 1);
        assert_eq!(list(&places), "nobody");
    }
}
