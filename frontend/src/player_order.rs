//! What players are sorted by, and where they are from: for the lists that one
//! picks players from.

use crate::countries::{named, Area};
use crate::types::PoolPlayer;
use egui::{ComboBox, Ui};
use std::cmp::Ordering;

/// StatMando's names for them, and what they are called here. The DGPT standings
/// are "dgpt-" and the season.
const LISTS: [(&str, &str); 8] = [
    ("official", "StatMando Official"),
    ("official-power", "StatMando Power"),
    ("official-poy", "StatMando Player of the Year"),
    ("official-international", "StatMando International"),
    ("dgr", "Steve Dodge's Rankings"),
    ("dgpt-europe", "DGPT Europe"),
    ("dgpt-q", "DGPT Q-Series"),
    ("dgpt-rookies", "DGPT Rookies"),
];

#[derive(Clone, Debug, Default, PartialEq)]
enum By {
    #[default]
    Rating,
    Name,
    /// The lowest first: those who have been members the longest
    Number,
    /// The place in a list
    List(String),
}

fn season(list: &str) -> Option<i32> {
    list.strip_prefix("dgpt-")?.parse().ok()
}

impl By {
    fn label(&self) -> String {
        match self {
            Self::Rating => "Rating".to_owned(),
            Self::Name => "Name".to_owned(),
            Self::Number => "PDGA number".to_owned(),
            Self::List(list) => match season(list) {
                Some(year) => format!("DGPT standings {year}"),
                None => LISTS
                    .iter()
                    .find(|(l, _)| l == list)
                    .map_or(list.as_str(), |(_, name)| name)
                    .to_owned(),
            },
        }
    }
}

#[derive(Default)]
pub struct PlayerOrder {
    by: By,
    area: Area,
}

impl PlayerOrder {
    /// The two choices. `players` are all that can be shown.
    pub fn show(&mut self, ui: &mut Ui, players: &[PoolPlayer]) {
        // Columns, as a long name would otherwise push the page wider than a phone
        let size = egui::vec2(ui.available_width().min(520.0), 0.0);
        ui.allocate_ui(size, |ui| {
            ui.columns(2, |columns| {
                let ui = &mut columns[0];
                ComboBox::from_id_salt("sort")
                    .width(ui.available_width() - 10.0)
                    .height(400.0)
                    .truncate()
                    .selected_text(format!("Sort: {}", self.by.label()))
                    .show_ui(ui, |ui| {
                        let mut choice = |ui: &mut Ui, by: By| {
                            let label = by.label();
                            ui.selectable_value(&mut self.by, by, label);
                        };
                        choice(ui, By::Rating);
                        choice(ui, By::Name);
                        choice(ui, By::Number);
                        for list in lists(players) {
                            choice(ui, By::List(list));
                        }
                    });
                let ui = &mut columns[1];
                ComboBox::from_id_salt("from")
                    .width(ui.available_width() - 10.0)
                    .height(400.0)
                    .truncate()
                    .selected_text(match &self.area {
                        Area::Anywhere => "From: Anywhere".to_owned(),
                        area => format!("From: {}", area.label()),
                    })
                    .show_ui(ui, |ui| {
                        let countries = players.iter().map(|p| p.country.as_deref().map(named));
                        self.area.choices(ui, countries);
                    });
            })
        });
    }

    /// Those from the chosen area, in order. They come with the best rating first.
    pub fn sorted<'a>(&self, players: &'a [PoolPlayer]) -> Vec<&'a PoolPlayer> {
        let mut players: Vec<&PoolPlayer> = players
            .iter()
            .filter(|p| match (&self.area, p.country.as_deref()) {
                (Area::Anywhere, _) => true,
                (area, Some(country)) => area.has(named(country)),
                (_, None) => false,
            })
            .collect();
        match &self.by {
            By::Rating => {}
            By::Name => players.sort_by_cached_key(|p| p.name.to_lowercase()),
            By::Number => players.sort_by_key(|p| p.pdga_number),
            // Whoever is not in the list comes last, still by rating
            By::List(list) => players.sort_by(|a, b| match (a.places.get(list), b.places.get(list)) {
                (Some(a), Some(b)) => a.cmp(b),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            }),
        }
        players
    }

    /// What is said about a player, with the place that the list is sorted by first.
    pub fn about(&self, p: &PoolPlayer) -> String {
        match &self.by {
            By::List(list) => match p.places.get(list) {
                Some(place) => format!("#{place} · {}", p.about()),
                None => format!("Not ranked · {}", p.about()),
            },
            // First, as the line can be cut
            By::Number => format!("PDGA {} · {}", p.pdga_number, p.about_without_number()),
            _ => p.about(),
        }
    }
}

/// Those that any of the players is in: the DGPT standings first, latest first.
fn lists(players: &[PoolPlayer]) -> Vec<String> {
    let there = |list: &str| players.iter().any(|p| p.places.contains_key(list));
    let mut seasons: Vec<i32> = players
        .iter()
        .flat_map(|p| p.places.keys().filter_map(|l| season(l)))
        .collect();
    seasons.sort_unstable_by(|a, b| b.cmp(a));
    seasons.dedup();
    let seasons = seasons.into_iter().map(|s| format!("dgpt-{s}"));
    let others = LISTS.iter().map(|(l, _)| (*l).to_owned());
    seasons.chain(others.filter(|l| there(l))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Division;

    fn player(name: &str, country: Option<&str>, places: &[(&str, i32)]) -> PoolPlayer {
        PoolPlayer {
            pdga_number: 1,
            name: name.to_owned(),
            division: Division::OPEN[0],
            rating: None,
            plays: 1.0,
            registered: 0,
            lists: 0,
            country: country.map(str::to_owned),
            places: places.iter().map(|(l, p)| ((*l).to_owned(), *p)).collect(),
        }
    }

    #[test]
    fn order_and_area() {
        let all = [
            player("C", Some("US"), &[("dgr", 2), ("dgpt-2026", 9)]),
            player("b", None, &[]),
            player(
                "A",
                Some("SE"),
                &[("dgr", 1), ("dgpt-2025", 3), ("dgpt-europe", 1)],
            ),
            player("D", Some("FI"), &[]),
        ];
        let names = |o: &PlayerOrder| o.sorted(&all).iter().map(|p| p.name.as_str()).collect::<String>();
        let mut order = PlayerOrder::default();
        assert_eq!(names(&order), "CbAD");
        order.by = By::Name;
        assert_eq!(names(&order), "AbCD");
        order.by = By::Number;
        let mut numbered = all.clone();
        for (p, number) in numbered.iter_mut().zip([400, 30, 2000, 1]) {
            p.pdga_number = number;
        }
        let numbers: Vec<_> = order.sorted(&numbered).iter().map(|p| p.pdga_number).collect();
        assert_eq!(numbers, [1, 30, 400, 2000]);
        assert_eq!(order.about(&numbered[0]), "PDGA 400 · MPO · US");
        order.by = By::List("dgr".into());
        assert_eq!(names(&order), "ACbD");
        assert!(order.about(&all[0]).starts_with("#2 · "));
        assert!(order.about(&all[1]).starts_with("Not ranked · "));
        order.area = Area::Country("Sweden".into());
        assert_eq!(names(&order), "A");
        assert_eq!(lists(&all), ["dgpt-2026", "dgpt-2025", "dgr", "dgpt-europe"]);
    }

    #[test]
    fn names_of_lists() {
        assert_eq!(By::List("dgpt-2026".into()).label(), "DGPT standings 2026");
        assert_eq!(By::List("dgpt-europe".into()).label(), "DGPT Europe");
    }
}
