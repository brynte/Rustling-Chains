//! Where all players are in the DGPT standings and StatMando's rankings, to sort
//! them by.
//!
//! The rankings have the names of the players' pages instead of their numbers.
//! Asking for each player's page would be hundreds of questions, so the names
//! are worked out here, unless the page is known from when someone looked at
//! the player.

use crate::admin::db_error;
use crate::error::GenericError;
use crate::pool::PoolPlayer;
use chrono::{Datelike, Utc};
use entity::{career, dgpt_standing, player, ranking};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use std::collections::{BTreeMap, HashMap};

type Result<T> = std::result::Result<T, GenericError>;

/// By the list: "dgpt-" and a year, or StatMando's name for it.
pub type Places = BTreeMap<String, i32>;

/// What StatMando makes of a name: other letters than a to z are left out, and
/// so are spaces inside the first and the last name.
fn page_name(first: &str, last: &str) -> String {
    let clean = |s: &str| -> String {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect()
    };
    format!("{}-{}", clean(first), clean(last))
}

/// The name without what tells people with the same name apart.
fn base(page: &str) -> &str {
    match page.rsplit_once('-') {
        Some((base, end)) if !end.is_empty() && end.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => page,
    }
}

#[derive(Default)]
struct Lists {
    /// By division and page, or number
    places: HashMap<(String, String), Places>,
    /// The pages of those with the same name, by division and name
    same: HashMap<(String, String), Vec<String>>,
}

impl Lists {
    fn add(&mut self, list: String, division: String, player: String, place: i32) {
        let named = (division.clone(), base(&player).to_owned());
        let pages = self.same.entry(named).or_default();
        if !pages.contains(&player) {
            pages.push(player.clone());
        }
        self.places
            .entry((division, player))
            .or_default()
            .insert(list, place);
    }

    /// `names` are the ways in which the player's page can be called.
    fn page(&self, division: &str, number: i32, names: &[String]) -> Option<&str> {
        let pages: Vec<&String> = names
            .iter()
            .filter_map(|n| self.same.get(&(division.to_owned(), n.clone())))
            .flatten()
            .collect();
        let exact = format!("-{number}");
        if let Some(page) = pages.iter().find(|p| p.ends_with(&exact)) {
            return Some(page);
        }
        // Those who can be picked play in the biggest events, so among people
        // with the same name it is the best one
        let best = |page: &str| {
            let places = &self.places[&(division.to_owned(), page.to_owned())];
            let official = places.get("official").copied().unwrap_or(i32::MAX);
            (official, places.values().min().copied())
        };
        pages.into_iter().map(String::as_str).min_by_key(|p| best(p))
    }
}

pub async fn fill_in(db: &impl ConnectionTrait, pool: &mut [PoolPlayer]) -> Result<()> {
    let mut lists = Lists::default();
    for r in ranking::Entity::find().all(db).await.map_err(db_error)? {
        lists.add(r.list, r.division, r.player, r.place);
    }
    let year = Utc::now().year();
    for s in dgpt_standing::Entity::find()
        .filter(dgpt_standing::Column::Season.between(year - 1, year))
        .all(db)
        .await
        .map_err(db_error)?
    {
        lists.add(format!("dgpt-{}", s.season), s.division, s.player, s.place);
    }
    let known: HashMap<i32, String> = career::Entity::find()
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .filter_map(|c| Some((c.pdga_number, c.page?)))
        .collect();
    let mut names: HashMap<i32, Vec<String>> = HashMap::new();
    for p in player::Entity::find().all(db).await.map_err(db_error)? {
        let (first, last) = (p.first_name.trim(), p.last_name.trim());
        let mut all = vec![page_name(first, last)];
        // Start lists do not tell where the first name ends
        let full = format!("{first} {last}");
        for (i, _) in full.match_indices(' ') {
            all.push(page_name(&full[..i], &full[i..]));
        }
        all.dedup();
        names.insert(p.pdga_number, all);
    }
    for p in pool {
        let division = p.division.to_string();
        let page = match known.get(&p.pdga_number) {
            Some(page) => Some(page.as_str()),
            None => names
                .get(&p.pdga_number)
                .and_then(|n| lists.page(&division, p.pdga_number, n)),
        };
        // Earlier seasons have the numbers
        let number = p.pdga_number.to_string();
        for key in page.into_iter().chain([number.as_str()]) {
            if let Some(places) = lists.places.get(&(division.clone(), key.to_owned())) {
                p.places.extend(places.clone());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_pages() {
        for (first, last, page) in [
            ("Gannon", "Buhr", "gannon-buhr"),
            ("Kristin", "Lätt", "kristin-ltt"),
            ("Anneli", "Tõugjas-Männiste", "anneli-tugjas-mnniste"),
            ("Anniken Kristiansen", "Steen", "annikenkristiansen-steen"),
            ("Dani K.", "Hart", "danik-hart"),
        ] {
            assert_eq!(page_name(first, last), page);
        }
        assert_eq!(base("nick-robertson-1"), "nick-robertson");
        assert_eq!(base("anneli-tugjas-mnniste"), "anneli-tugjas-mnniste");
    }

    #[test]
    fn people_with_the_same_name() {
        let mut lists = Lists::default();
        for (page, place) in [
            ("a-b-1", 900),
            ("a-b", 7),
            ("c-d-1", 50),
            ("e-f", 3),
            ("e-f-1234", 80),
        ] {
            lists.add("official".into(), "MPO".into(), page.into(), place);
        }
        let page = |n: &str, number| lists.page("MPO", number, &[n.to_owned()]);
        assert_eq!(page("a-b", 5), Some("a-b"));
        assert_eq!(page("c-d", 5), Some("c-d-1"));
        // The number says who it is
        assert_eq!(page("e-f", 1234), Some("e-f-1234"));
        assert_eq!(page("g-h", 5), None);
        assert_eq!(lists.page("FPO", 5, &["a-b".to_owned()]), None);
    }
}
