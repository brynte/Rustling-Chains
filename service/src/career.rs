//! How disc golfers have done, from StatMando. A page is only read when someone
//! wants to see that player, one at a time, and is then kept for a week.

use crate::admin::db_error;
use crate::calendar::client;
use crate::dgpt::{self, Standing};
use crate::divisions::{of_tournaments, Division};
use crate::error::GenericError;
use crate::pause;
use crate::rankings::{self, Ranking};
use chrono::{Datelike, NaiveDate, Utc};
use entity::{career, player};
use lazy_static::lazy_static;
use log::error;
use regex::Regex;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::OnConflict;
use sea_orm::ActiveValue::Set;
use sea_orm::{ConnectionTrait, EntityTrait};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

type Result<T> = std::result::Result<T, GenericError>;

const SITE: &str = "https://statmando.com";
/// Between two players
const PAUSE: Duration = Duration::from_secs(3);
const KEPT_DAYS: i64 = 7;
const YEARS: i32 = 3;
const LATEST: usize = 5;

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct Event {
    /// At the PDGA. Missing in what was saved before it was read
    #[serde(default)]
    id: Option<i32>,
    name: String,
    date: NaiveDate,
    /// None if they did not finish
    place: Option<i32>,
    division: String,
    tier: String,
    /// In dollars
    cash: f64,
}

#[derive(Serialize, JsonSchema, Debug, PartialEq, Default)]
pub struct Summary {
    /// None for the whole career
    year: Option<i32>,
    events: usize,
    wins: usize,
    podiums: usize,
    top_ten: usize,
    average_place: Option<f64>,
    cash: f64,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Career {
    /// Where to read more; none when StatMando does not have the player
    url: Option<String>,
    /// The page about the player at the DGPT
    dgpt: Option<String>,
    /// The name of the account
    instagram: Option<String>,
    /// The only ones that are counted; empty for all
    divisions: Vec<Division>,
    /// This year and the ones before, and last the whole career
    summaries: Vec<Summary>,
    latest: Vec<Event>,
    /// In the DGPT World Standings, this season and the last
    standings: Vec<Standing>,
    /// The other rankings the player is in, as they are now
    rankings: Vec<Ranking>,
}

#[derive(Deserialize)]
struct Found {
    #[serde(rename = "p")]
    pdga_number: i32,
    #[serde(rename = "u")]
    page: String,
}

/// Leagues and events with other formats say little of how good someone is, and
/// StatMando leaves them out of its own sums.
fn counts(tier: &str) -> bool {
    ["M", "NT", "ES", "A", "B", "C"]
        .iter()
        .any(|t| tier == *t || tier.split('/').next() == Some(*t))
}

/// Accounts that a trustworthy page ties to the player, with that page.
fn instagram(player: i32) -> Option<String> {
    include_str!("../data/instagram.csv")
        .lines()
        .filter_map(|l| l.split_once(','))
        .find(|(number, _)| number.parse() == Ok(player))
        .and_then(|(_, rest)| rest.split(',').next())
        .map(str::to_owned)
}

fn plain(text: &str) -> String {
    text.replace("&#039;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .trim()
        .to_owned()
}

/// None if this is not a player's page.
fn read(page: &str) -> Option<Vec<Event>> {
    lazy_static! {
        static ref CELL: Regex = Regex::new(r#"(?s)<td class="([a-z_-]+)[^"]*"[^>]*>(.*?)</td>"#).unwrap();
        static ref ID: Regex = Regex::new(r"/tour/event/(\d+)").unwrap();
        static ref TITLE: Regex = Regex::new(r#"title="([^"]*)""#).unwrap();
        static ref DATE: Regex = Regex::new(r"\d{4}-\d\d-\d\d").unwrap();
    }
    let (_, table) = page.split_once("id=\"history\"")?;
    let table = table.split("</table>").next()?;
    let events = table.split("<tr").filter_map(|row| {
        let cell = |name: &str| {
            CELL.captures_iter(row)
                .find(|c| &c[1] == name)
                .map(|c| plain(&c[2]))
        };
        let number = |name: &str| cell(name).unwrap_or_default().replace([',', '$'], "");
        Some(Event {
            id: ID.captures(row).and_then(|c| c[1].parse().ok()),
            name: plain(&TITLE.captures(row)?[1]),
            date: DATE.find_iter(row).last().and_then(|d| d.as_str().parse().ok())?,
            place: number("place").parse().ok().filter(|p| (1..900).contains(p)),
            division: cell("division")?,
            tier: cell("tier")?,
            cash: number("success").parse().unwrap_or(0.0),
        })
    });
    Some(events.filter(|e| counts(&e.tier)).collect())
}

fn sum<'a>(year: Option<i32>, events: impl Iterator<Item = &'a Event>) -> Summary {
    let mut s = Summary {
        year,
        ..Default::default()
    };
    let (mut places, mut placed) = (0, 0);
    for e in events.filter(|e| year.map_or(true, |y| e.date.year() == y)) {
        s.events += 1;
        s.cash += e.cash;
        if let Some(place) = e.place {
            s.wins += usize::from(place == 1);
            s.podiums += usize::from(place <= 3);
            s.top_ten += usize::from(place <= 10);
            places += place;
            placed += 1;
        }
    }
    if placed > 0 {
        s.average_place = Some(f64::from(places) / f64::from(placed));
    }
    s
}

/// With no divisions, everything is counted.
fn career(row: &career::Model, this_year: i32, standings: Vec<Standing>, divisions: Vec<Division>) -> Career {
    let mut events: Vec<Event> = serde_json::from_str(&row.events).unwrap_or_default();
    events.retain(|e| divisions.is_empty() || divisions.iter().any(|d| d.to_string() == e.division));
    if let Some(until) = pause::until() {
        events.retain(|e| e.date <= until);
    }
    events.sort_by_key(|e| std::cmp::Reverse(e.date));
    let years = (0..YEARS).map(|n| Some(this_year - n));
    Career {
        dgpt: None,
        instagram: None,
        divisions,
        url: row.page.as_ref().map(|p| format!("{SITE}/player/{p}/profile")),
        summaries: years.chain([None]).map(|year| sum(year, events.iter())).collect(),
        latest: events.into_iter().take(LATEST).collect(),
        standings,
        rankings: Vec::new(),
    }
}

async fn saved(db: &impl ConnectionTrait, player: i32) -> Result<Option<career::Model>> {
    career::Entity::find_by_id(player).one(db).await.map_err(db_error)
}

fn fresh(row: &career::Model) -> bool {
    Utc::now().signed_duration_since(row.fetched_at) < chrono::Duration::days(KEPT_DAYS)
        // From before the numbers of the events were saved
        && (row.events == "[]" || row.events.contains("\"id\":"))
}

/// In the divisions of the tournament, if one is given.
pub async fn of(db: &impl ConnectionTrait, player: i32, tournament: Option<i32>) -> Result<Career> {
    let divisions = match tournament {
        Some(id) => of_tournaments(db, vec![id]).await?,
        None => Vec::new(),
    };
    let row = up_to_date(db, player).await?;
    let mut standings = dgpt::of(db, player, row.page.as_deref()).await?;
    let dgpt = dgpt::page(player, &standings);
    let mut rankings = rankings::of(db, row.page.as_deref()).await?;
    if pause::until().is_some() {
        // They are only known as they are now
        standings.clear();
        rankings.clear();
    }
    Ok(Career {
        dgpt,
        instagram: instagram(player),
        rankings,
        ..career(&row, Utc::now().year(), standings, divisions)
    })
}

async fn up_to_date(db: &impl ConnectionTrait, player: i32) -> Result<career::Model> {
    if let Some(row) = saved(db, player).await?.filter(fresh) {
        return Ok(row);
    }
    let known = player::Entity::find_by_id(player)
        .one(db)
        .await
        .map_err(db_error)?;
    if known.is_none() {
        return Err(GenericError::Conflict("No such player"));
    }
    static LAST: Mutex<Option<Instant>> = Mutex::const_new(None);
    let mut last = LAST.lock().await;
    // Someone else may have asked for the same player while this one waited
    let old = saved(db, player).await?;
    if let Some(row) = old.as_ref().filter(|r| fresh(r)) {
        return Ok(row.clone());
    }
    if let Some(last) = *last {
        tokio::time::sleep_until(last + PAUSE).await;
    }
    let answer = fetch(player, old.as_ref().and_then(|r| r.page.clone())).await;
    *last = Some(Instant::now());
    drop(last);
    let (page, events) = match (answer, old) {
        (Ok(new), _) => new,
        (Err(e), old) => {
            error!("Unable to read {player} at StatMando: {e}");
            // Rather old numbers than none
            return match old {
                Some(row) => Ok(row),
                None => Err(GenericError::Conflict("StatMando does not answer right now")),
            };
        }
    };
    let row = career::Model {
        pdga_number: player,
        page,
        events: serde_json::to_string(&events)
            .map_err(|_| GenericError::UnknownError("Unable to save the player's events"))?,
        fetched_at: Utc::now().fixed_offset(),
    };
    career::Entity::insert(career::ActiveModel {
        pdga_number: Set(row.pdga_number),
        page: Set(row.page.clone()),
        events: Set(row.events.clone()),
        fetched_at: Set(row.fetched_at),
    })
    .on_conflict(
        OnConflict::column(career::Column::PdgaNumber)
            .update_columns([
                career::Column::Page,
                career::Column::Events,
                career::Column::FetchedAt,
            ])
            .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    Ok(row)
}

/// The name of the player's page, if there is one, and the events on it.
async fn fetch(
    player: i32,
    page: Option<String>,
) -> std::result::Result<(Option<String>, Vec<Event>), String> {
    let client = client()?;
    let get = |url: String| client.get(url).timeout(Duration::from_secs(25));
    let page = match page {
        Some(page) => page,
        None => {
            // Two players can have the same name, but not the same number
            let found: Vec<Found> = get(format!("{SITE}/players/search?s={player}"))
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .map_err(|e| e.to_string())?
                .json()
                .await
                .map_err(|e| e.to_string())?;
            match found.into_iter().find(|f| f.pdga_number == player) {
                Some(f) => f.page,
                None => return Ok((None, Vec::new())),
            }
        }
    };
    let text = get(format!("{SITE}/player/{page}/profile"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    let events = read(&text).ok_or("the page has no table of events")?;
    Ok((Some(page), events))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, place: &str, cash: &str, tier: &str, date: &str) -> String {
        format!(
            r#"<tr class="border-b"><td class="name text-left"><i class="px-2"></i>
               <a href="https://www.pdga.com/tour/event/1" title="{name}">{name}</a></td>
               <td class="evt_rating text-sm"> 1057 </td>
               <td class="place text-center text-sm">
                    {place}
               </td>
               <td class="success text-sm"> {cash} </td>
               <td class="division text-sm"> MPO </td><td class="tier text-sm"> {tier} </td>
               <td class="tour text-sm"> </td>
               <td class="text-left text-sm" style="visibility: hidden;"> {date} </td></tr>"#
        )
    }

    fn page() -> String {
        let rows = [
            row("Players&#039; Cup &amp; Co", "2", "1380", "A", "2026-11-12"),
            row("Putting", "1", "90", "XC", "2026-08-23"),
            row("Worlds", "1", "20000", "M", "2025-07-30"),
            row("Open", "", "0", "NT", "2025-05-01"),
            row("Old", "12", "10", "C", "2019-05-01"),
        ];
        format!(
            "<table id=\"history\"><thead><tr><th>Name</th></tr></thead>{}</table><table id=\"other\">{}</table>",
            rows.concat(),
            row("Not this", "1", "1", "A", "2026-01-01")
        )
    }

    #[test]
    fn accounts() {
        assert_eq!(instagram(27523).as_deref(), Some("paul_mcbeth"));
        assert_eq!(instagram(1), None);
        let mut players = std::collections::HashSet::new();
        for l in include_str!("../data/instagram.csv").lines().skip(1) {
            let cells: Vec<_> = l.split(',').collect();
            assert_eq!(cells.len(), 4, "{l}");
            assert!(players.insert(cells[0].parse::<i32>().unwrap()), "{l}");
            let ok = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '_';
            assert!(!cells[1].is_empty() && cells[1].chars().all(ok), "{l}");
        }
    }

    #[test]
    fn reads_the_events() {
        let events = read(&page()).unwrap();
        assert_eq!(events.len(), 4);
        assert_eq!(events[0].name, "Players' Cup & Co");
        assert_eq!((events[0].place, events[0].cash), (Some(2), 1380.0));
        assert_eq!(events[0].id, Some(1));
        assert_eq!((events[2].place, events[2].division.as_str()), (None, "MPO"));
        assert!(read("<html>Front page</html>").is_none());
    }

    #[test]
    fn sums_by_year() {
        let row = career::Model {
            pdga_number: 1,
            page: Some("a-b".into()),
            events: serde_json::to_string(&read(&page()).unwrap()).unwrap(),
            fetched_at: Utc::now().fixed_offset(),
        };
        let only = |d| career(&row, 2026, Vec::new(), vec![d]);
        let amateur = only(Division::MA1);
        assert!(amateur.latest.is_empty() && amateur.summaries.iter().all(|s| s.events == 0));
        assert_eq!(only(Division::MPO).summaries[3].events, 4);
        let c = career(&row, 2026, Vec::new(), Vec::new());
        let short: Vec<_> = c
            .summaries
            .iter()
            .map(|s| (s.year, s.events, s.wins, s.podiums, s.top_ten, s.average_place))
            .collect();
        assert_eq!(
            short,
            [
                (Some(2026), 1, 0, 1, 1, Some(2.0)),
                (Some(2025), 2, 1, 1, 1, Some(1.0)),
                (Some(2024), 0, 0, 0, 0, None),
                (None, 4, 1, 2, 2, Some(5.0)),
            ]
        );
        assert_eq!(c.latest.len(), 4);
        assert_eq!(c.url.as_deref(), Some("https://statmando.com/player/a-b/profile"));
    }
}
