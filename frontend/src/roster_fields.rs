//! How many players a roster has, and whether the divisions share the slots.

use egui::Ui;

const MOST: i32 = 50;

/// The numbers are for each division, or for all together when `shared`.
pub fn show(ui: &mut Ui, picks: &mut i32, bench: &mut i32, shared: &mut bool, divisions: usize) {
    if divisions > 1 {
        let before = *shared;
        ui.radio_value(shared, false, "Own slots in each division");
        ui.radio_value(shared, true, "One total, and everyone chooses how many from each");
        if *shared != before {
            (*picks, *bench) = converted(*picks, *bench, *shared, divisions as i32);
        }
    }
    let label = match (divisions > 1, *shared) {
        (true, false) => "Picks per player, in each division",
        (true, true) => "Picks per player, in total",
        _ => "Picks per player",
    };
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(picks).range(1..=MOST));
    });
    *bench = (*bench).min(*picks - 1);
    ui.horizontal(|ui| {
        ui.label("Of them on the bench");
        ui.add(egui::DragValue::new(bench).range(0..=*picks - 1));
    });
}

/// Keeps the size of the whole roster, as far as it can be divided.
fn converted(picks: i32, bench: i32, shared: bool, divisions: i32) -> (i32, i32) {
    let (picks, bench) = if shared {
        ((picks * divisions).min(MOST), bench * divisions)
    } else {
        ((picks + divisions - 1) / divisions, bench / divisions)
    };
    (picks, bench.min(picks - 1))
}

/// For example "3 picks in each division, 1 on the bench".
pub fn describe(picks: i32, bench: i32, shared: bool, divisions: usize) -> String {
    let s = if picks == 1 { "" } else { "s" };
    let how = match (divisions > 1, shared) {
        (true, false) => " in each division",
        (true, true) => " in total",
        _ => "",
    };
    format!("{picks} pick{s}{how}, {bench} on the bench")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts() {
        assert_eq!(converted(3, 1, true, 2), (6, 2));
        assert_eq!(converted(6, 2, false, 2), (3, 1));
        assert_eq!(converted(5, 4, false, 2), (3, 2));
        assert_eq!(converted(1, 0, false, 2), (1, 0));
        assert_eq!(converted(40, 1, true, 2), (50, 2));
    }

    #[test]
    fn describes() {
        assert_eq!(
            describe(3, 1, false, 2),
            "3 picks in each division, 1 on the bench"
        );
        assert_eq!(describe(6, 2, true, 2), "6 picks in total, 2 on the bench");
        assert_eq!(describe(1, 0, true, 1), "1 pick, 0 on the bench");
    }
}
