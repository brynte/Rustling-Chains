//! What folds out under a disc golfer in a list: where they will play, how they
//! have done and where they are in the DGPT standings.

use crate::api::{Api, Load};
use crate::league::{Coming, Profile};
use crate::links;
use crate::portrait::portrait;
use crate::route::Route;
use crate::theme;
use crate::types::Division;
use crate::widgets;
use chrono::{Datelike, NaiveDate, Utc};
use egui::{Id, Rect, RichText, Ui};
use serde::Deserialize;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

/// How large the picture is when the box is open.
pub const LARGE: f32 = 96.0;
const COMING: usize = 8;

#[derive(Clone, Debug, Deserialize)]
pub struct Career {
    pub url: Option<String>,
    pub dgpt: Option<String>,
    pub instagram: Option<String>,
    /// The tournament's, and the only ones that are counted.
    pub divisions: Vec<Division>,
    pub summaries: Vec<Summary>,
    pub latest: Vec<Event>,
    pub standings: Vec<Standing>,
    pub rankings: Vec<Ranking>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Ranking {
    pub name: String,
    pub url: String,
    pub place: i32,
    pub points: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Summary {
    /// None for the whole career
    pub year: Option<i32>,
    pub events: usize,
    pub wins: usize,
    pub podiums: usize,
    pub top_ten: usize,
    pub average_place: Option<f64>,
    pub cash: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Event {
    /// At the PDGA
    pub id: Option<i32>,
    pub name: String,
    pub date: NaiveDate,
    pub place: Option<i32>,
    pub division: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Standing {
    pub season: i32,
    pub place: Option<i32>,
    pub points: Option<f64>,
}

/// What has been fetched, and which boxes are open.
#[derive(Default)]
pub struct Details {
    careers: RefCell<HashMap<(i32, i32), Load<Career>>>,
    profiles: RefCell<HashMap<(i32, i32), Load<Profile>>>,
    open: RefCell<HashSet<Id>>,
    route: Cell<Option<Route>>,
}

impl Details {
    /// The boxes of another page are closed.
    pub fn at(&self, route: Route) {
        if self.route.replace(Some(route)) != Some(route) {
            self.open.borrow_mut().clear();
        }
    }

    fn is_open(&self, key: Id) -> bool {
        self.open.borrow().contains(&key)
    }

    fn toggle(&self, key: Id, tournament: i32, player: i32) {
        let mut open = self.open.borrow_mut();
        if open.remove(&key) {
            return;
        }
        open.insert(key);
        // Someone may have got the player since, and what failed is tried again
        self.profiles.borrow_mut().remove(&(tournament, player));
        let mut careers = self.careers.borrow_mut();
        if matches!(
            careers.get(&(tournament, player)).and_then(|c| c.get()),
            Some(Err(_))
        ) {
            careers.remove(&(tournament, player));
        }
    }

    /// How the player has done, in the divisions of the tournament.
    pub fn career(&self, ui: &mut Ui, api: &Api, tournament: i32, player: i32) {
        let mut careers = self.careers.borrow_mut();
        let load = careers.entry((tournament, player)).or_insert_with(|| {
            let path = format!("/player/{player}/career?tournament={tournament}");
            Load::new(api.get(&path))
        });
        load.poll(api);
        match load.get() {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    widgets::muted(ui, "Fetching statistics…");
                });
            }
            Some(Err(_)) => widgets::muted(ui, "The statistics could not be fetched just now."),
            Some(Ok(c)) => career(ui, c, player),
        }
    }
}

/// A disc golfer in a list. `key` tells the rows of a page apart.
#[derive(Clone, Copy)]
pub struct Who<'a> {
    pub api: &'a Api,
    pub details: &'a Details,
    pub tournament: i32,
    pub player: i32,
    pub key: Id,
    /// Whether to link to the player's page. Not where leaving loses something.
    pub link: bool,
    /// The size of the picture when the box is open.
    pub large: f32,
}

impl Who<'_> {
    /// The picture, which grows when the box is open.
    pub fn portrait(&self, ui: &mut Ui, size: f32) {
        let open = ui.ctx().animate_bool(self.key, self.details.is_open(self.key));
        portrait(
            ui,
            self.api,
            self.player,
            egui::lerp(size..=self.large.max(size), open),
        );
    }

    /// Shows that there is more. Returns where the row stops being clickable.
    pub fn arrow(&self, ui: &mut Ui) -> f32 {
        let arrow = if self.details.is_open(self.key) {
            "⏷"
        } else {
            "⏵"
        };
        ui.label(RichText::new(arrow).color(theme::muted())).rect.right()
    }

    /// After the row has been drawn: a click on it, up to `right`, opens the box.
    pub fn show(&self, ui: &mut Ui, row: Rect, right: f32) {
        let area = row.with_max_x(right);
        let click = ui
            .interact(area, self.key.with("row"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if click.clicked() {
            self.details.toggle(self.key, self.tournament, self.player);
        }
        if self.details.is_open(self.key) {
            ui.push_id(self.key, |ui| {
                ui.separator();
                compact(ui);
                self.contents(ui);
            });
        }
    }

    fn contents(&self, ui: &mut Ui) {
        {
            let mut profiles = self.details.profiles.borrow_mut();
            let load = profiles.entry((self.tournament, self.player)).or_insert_with(|| {
                let path = format!("/fantasy-tournament/{}/player/{}", self.tournament, self.player);
                Load::new(self.api.get(&path))
            });
            load.poll(self.api);
            widgets::loaded(ui, load, |ui, p| {
                // It may be cut short in a narrow row
                if self.large < LARGE {
                    ui.label(RichText::new(&p.player.name).strong());
                }
                if let Some(o) = &p.owner {
                    widgets::muted(ui, &format!("In the roster of {}", o.name));
                }
                coming(ui, &p.coming);
            });
        }
        self.details.career(ui, self.api, self.tournament, self.player);
        if self.link {
            let route = Route::Player {
                tournament: self.tournament,
                player: self.player,
            };
            if links::page(ui, "More about the player", route) {
                ui.ctx().open_url(egui::OpenUrl::same_tab(route.hash()));
            }
        }
    }
}

/// Whether the player is registered for the tournament's coming competitions.
pub fn coming(ui: &mut Ui, all: &[Coming]) {
    title(ui, "Coming competitions");
    if all.is_empty() {
        widgets::muted(ui, "None have been added to the tournament.");
    }
    for c in all.iter().take(COMING) {
        let (text, color) = match c.registered {
            Some(true) => ("✔ Registered", theme::up()),
            Some(false) => ("✖ Not registered", theme::accent()),
            None => ("No list of players yet", theme::muted()),
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new(&c.name).size(14.0));
            small(ui, &c.start_date.format("%-d %b %Y").to_string());
            ui.label(RichText::new(text).size(14.0).color(color));
        });
    }
    if all.len() > COMING {
        widgets::muted(ui, &format!("and {} more", all.len() - COMING));
    }
}

/// Lines close to each other: there is much to tell.
pub fn compact(ui: &mut Ui) {
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.spacing_mut().interact_size.y = 18.0;
}

fn small(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(14.0).color(theme::muted()));
}

fn title(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(text).strong().size(15.0));
}

fn career(ui: &mut Ui, c: &Career, player: i32) {
    let last_year = Utc::now().year() - 1;
    if let Some(s) = c.summaries.iter().find(|s| s.year == Some(last_year)) {
        title(ui, &played(s.events, last_year));
    }
    if let Some(text) = counted(&c.divisions) {
        small(ui, &text);
    }
    if c.summaries.iter().any(|s| s.events > 0) {
        egui::Grid::new("summaries")
            .spacing([12.0, 3.0])
            .striped(true)
            .show(ui, |ui| {
                for head in ["", "Events", "Wins", "Top 3", "Top 10", "Avg"] {
                    ui.label(RichText::new(head).small().color(theme::muted()));
                }
                ui.end_row();
                for s in &c.summaries {
                    let year = s.year.map_or("Career".to_owned(), |y| y.to_string());
                    let average = s.average_place.map_or("–".to_owned(), |a| format!("{a:.1}"));
                    for cell in [
                        year,
                        s.events.to_string(),
                        s.wins.to_string(),
                        s.podiums.to_string(),
                        s.top_ten.to_string(),
                        average,
                    ] {
                        ui.label(RichText::new(cell).size(14.0));
                    }
                    ui.end_row();
                }
            });
        if let Some(all) = c.summaries.iter().find(|s| s.year.is_none() && s.cash >= 1.0) {
            widgets::muted(ui, &format!("Career winnings ${}", thousands(all.cash)));
        }
    } else {
        widgets::muted(ui, "StatMando has no such results for this player.");
    }
    if !c.standings.is_empty() {
        title(ui, "DGPT World Standings");
        for s in &c.standings {
            ui.label(RichText::new(standing(s)).size(14.0));
        }
    }
    if !c.rankings.is_empty() {
        title(ui, "Other rankings");
        for r in &c.rankings {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    RichText::new(format!("#{}", r.place))
                        .size(14.0)
                        .strong()
                        .color(theme::accent()),
                );
                links::web(ui, RichText::new(&r.name).size(14.0), &r.url);
                small(ui, &format!("{} points", thousands(r.points)));
            });
        }
    }
    if !c.latest.is_empty() {
        title(ui, "Latest results");
        for e in &c.latest {
            let place = e.place.map_or("DNF".to_owned(), |p| format!("#{p}"));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(place).size(14.0).strong().color(theme::accent()));
                let name = RichText::new(&e.name).size(14.0);
                match e.id {
                    Some(id) => links::web(ui, name, &format!("https://www.pdga.com/tour/event/{id}")),
                    None => {
                        ui.label(name);
                    }
                }
                let about = format!("{} · {}", e.date.format("%-d %b %Y"), e.division);
                small(ui, &about);
            });
        }
    }
    ui.horizontal_wrapped(|ui| {
        let mut link = |text: &str, url: &str| links::web(ui, text, url);
        link("PDGA profile", &format!("https://www.pdga.com/player/{player}"));
        if let Some(name) = &c.instagram {
            link("Instagram", &format!("https://www.instagram.com/{name}/"));
        }
        if let Some(url) = &c.dgpt {
            link("DGPT profile", url);
        }
        if let Some(url) = &c.url {
            link("Statistics from StatMando", url);
        }
    });
}

fn played(events: usize, year: i32) -> String {
    match events {
        0 => format!("Did not play in {year}"),
        1 => format!("Played 1 tournament in {year}"),
        n => format!("Played {n} tournaments in {year}"),
    }
}

/// "Only events in MPO and FPO are counted."
fn counted(divisions: &[Division]) -> Option<String> {
    let names: Vec<&str> = divisions.iter().map(|d| d.label()).collect();
    let (last, others) = names.split_last()?;
    let all = if others.is_empty() {
        (*last).to_owned()
    } else {
        format!("{} and {last}", others.join(", "))
    };
    Some(format!("Only events in {all} are counted."))
}

fn standing(s: &Standing) -> String {
    match (s.place, s.points) {
        (Some(place), Some(points)) => format!("{}: #{place}, {} points", s.season, thousands(points)),
        _ => format!("{}: not on the list", s.season),
    }
}

/// 224453.2 is "224 453".
fn thousands(n: f64) -> String {
    let digits = format!("{:.0}", n.max(0.0));
    let mut text = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('\u{a0}');
        }
        text.push(c);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        assert_eq!(thousands(224_453.2), "224\u{a0}453");
        assert_eq!(
            (thousands(999.6), thousands(0.0)),
            ("1\u{a0}000".into(), "0".into())
        );
        assert_eq!(played(31, 2026), "Played 31 tournaments in 2026");
        assert_eq!(played(1, 2026), "Played 1 tournament in 2026");
        let counted = |names: &str| counted(&serde_json::from_str::<Vec<Division>>(names).unwrap());
        assert_eq!(counted("[]"), None);
        assert_eq!(counted(r#"["MPO"]"#).unwrap(), "Only events in MPO are counted.");
        assert_eq!(
            counted(r#"["MPO","FPO","MA1"]"#).unwrap(),
            "Only events in MPO, FPO and MA1 are counted."
        );
        let s = |place, points| Standing {
            season: 2025,
            place,
            points,
        };
        assert_eq!(
            standing(&s(Some(1), Some(2543.17))),
            "2025: #1, 2\u{a0}543 points"
        );
        assert_eq!(standing(&s(None, None)), "2025: not on the list");
    }
}
