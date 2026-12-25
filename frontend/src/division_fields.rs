//! Which of PDGA's divisions a tournament has.

use crate::types::Division;
use crate::widgets;
use egui::Ui;

/// The first letters, and whether the number is an age.
const GROUPS: [(&str, &str, bool); 6] = [
    ("Pro, from the age of", "MP", true),
    ("Pro women, from the age of", "FP", true),
    ("Amateur, 1 is the best", "MA", false),
    ("Amateur women, 1 is the best", "FA", false),
    ("Amateur, from the age of", "MA", true),
    ("Amateur women, from the age of", "FA", true),
];

fn group(letters: &str, by_age: bool) -> impl Iterator<Item = Division> + '_ {
    Division::ALL.into_iter().filter(move |d| {
        let number = d
            .label()
            .strip_prefix(letters)
            .and_then(|n| n.parse::<u32>().ok());
        number.is_some_and(|n| (n >= 40) == by_age)
    })
}

/// They stay in a fixed order, so that off and on again is no change.
fn set(chosen: &mut Vec<Division>, division: Division, on: bool) {
    *chosen = Division::ALL
        .into_iter()
        .filter(|d| if *d == division { on } else { chosen.contains(d) })
        .collect();
}

fn boxes(ui: &mut Ui, chosen: &mut Vec<Division>, divisions: impl Iterator<Item = Division>) {
    ui.horizontal_wrapped(|ui| {
        for d in divisions {
            let mut on = chosen.contains(&d);
            if ui.checkbox(&mut on, d.label()).changed() {
                set(chosen, d, on);
            }
        }
    });
}

pub fn show(ui: &mut Ui, chosen: &mut Vec<Division>) {
    ui.label("Divisions");
    boxes(ui, chosen, Division::OPEN.into_iter());
    let others: Vec<Division> = chosen
        .iter()
        .copied()
        .filter(|d| !Division::OPEN.contains(d))
        .collect();
    let title = match others.len() {
        0 => "More divisions".to_owned(),
        n => format!("More divisions ({n} chosen)"),
    };
    egui::CollapsingHeader::new(title)
        .id_salt("more divisions")
        .show(ui, |ui| {
            for (name, letters, by_age) in GROUPS {
                widgets::muted(ui, name);
                boxes(ui, chosen, group(letters, by_age));
            }
        });
    if !others.is_empty() {
        let names = crate::types::division_names(chosen);
        widgets::muted(
            ui,
            &format!("{names}. A pick only gives points in competitions that have its division."),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_are_in_one_group() {
        let mut all: Vec<Division> = Division::OPEN.to_vec();
        for (_, letters, by_age) in GROUPS {
            all.extend(group(letters, by_age));
        }
        assert_eq!(all.len(), Division::ALL.len());
        all.sort_unstable();
        all.dedup();
        assert_eq!(all, Division::ALL);
    }

    #[test]
    fn keeps_the_order() {
        let mut chosen = Division::OPEN.to_vec();
        set(&mut chosen, Division::Ma1, true);
        set(&mut chosen, Division::Mp40, true);
        set(&mut chosen, Division::Mpo, false);
        assert_eq!(chosen, [Division::Fpo, Division::Mp40, Division::Ma1]);
        set(&mut chosen, Division::Mpo, true);
        assert_eq!(chosen[0], Division::Mpo);
    }
}
