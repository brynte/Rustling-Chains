//! Who is registered for the coming competitions, read from their pages at PDGA.

use crate::admin::{begin, commit, db_error};
use crate::calendar::{client, polite};
use crate::divisions::of_tournaments;
use crate::dto::Division;
use crate::error::GenericError;
use crate::pool::PoolPlayer;
use crate::whole;
use chrono::{DateTime, Days, Duration, NaiveDate, Utc};
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::{
    competition, competition_in_fantasy_tournament, player_in_competition, registration, registration_read,
};
use lazy_static::lazy_static;
use log::error;
use regex::Regex;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::OnConflict;
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};

type Result<T> = std::result::Result<T, GenericError>;

/// How long before a competition its list is read. A draft can be long before.
const DAYS_BEFORE: u64 = 365;
/// When most have registered, so that it means something not to be on the list.
const DAYS_FILLED: u64 = 60;
const EVERY: std::time::Duration = std::time::Duration::from_secs(10 * 60);

lazy_static! {
    static ref DIVISION: Regex = Regex::new(r#"<h3 class="division" id="([^"]*)""#).unwrap();
    static ref PLAYER: Regex = Regex::new(r#"id="player-details-(\d+)""#).unwrap();
    static ref NAME: Regex = Regex::new(r#"<a href="/player/(\d+)"[^>]*>([^<]*)</a>"#).unwrap();
    static ref RATING: Regex =
        Regex::new(r#"<td class="pdga-number">(\d+)</td><td[^>]*class="player-rating[^>]*>(\d+)<"#).unwrap();
}

#[derive(Debug, PartialEq)]
struct Entry {
    division: Division,
    name: Option<String>,
    rating: Option<i32>,
}

/// By PDGA number, those in divisions that can be used.
fn registered(page: &str) -> BTreeMap<i32, Entry> {
    let starts: Vec<(usize, &str)> = DIVISION
        .captures_iter(page)
        .filter_map(|c| Some((c.get(0)?.start(), c.get(1)?.as_str())))
        .collect();
    let mut all = BTreeMap::new();
    for (i, (from, name)) in starts.iter().enumerate() {
        let division = Division::from(*name);
        if division == Division::Unknown {
            continue;
        }
        let part = &page[*from..starts.get(i + 1).map_or(page.len(), |s| s.0)];
        let number = |c: &regex::Captures| c[1].parse::<i32>().ok();
        let names: HashMap<i32, String> = NAME
            .captures_iter(part)
            .filter_map(|c| Some((number(&c)?, crate::calendar::text(&c[2]))))
            .collect();
        let ratings: HashMap<i32, i32> = RATING
            .captures_iter(part)
            .filter_map(|c| Some((number(&c)?, c[2].parse().ok()?)))
            .collect();
        for n in PLAYER.captures_iter(part).filter_map(|c| number(&c)) {
            all.entry(n).or_insert(Entry {
                division,
                name: names.get(&n).cloned(),
                rating: ratings.get(&n).copied(),
            });
        }
    }
    all
}

/// More often as the competition comes closer.
fn due(read: Option<DateTime<Utc>>, start: NaiveDate, now: DateTime<Utc>) -> bool {
    let within = |days| start <= now.date_naive() + Days::new(days);
    let hours = if within(7) {
        4
    } else if within(DAYS_FILLED) {
        24
    } else {
        24 * 4
    };
    read.map_or(true, |r| now - r >= Duration::hours(hours))
}

/// Never returns.
pub async fn keep_updated(db: DatabaseConnection) {
    let mut interval = tokio::time::interval(EVERY);
    loop {
        interval.tick().await;
        if let Err(e) = update(&db).await {
            error!("Unable to update who is registered: {e:?}");
        }
    }
}

async fn update(db: &DatabaseConnection) -> Result<()> {
    let now = Utc::now();
    let coming = competition::Entity::find()
        .filter(competition::Column::Status.eq(CompetitionStatus::NotStarted))
        // Not the placeholders
        .filter(competition::Column::Id.gt(0))
        .filter(
            competition::Column::StartDate
                .between(now.date_naive(), now.date_naive() + Days::new(DAYS_BEFORE)),
        )
        .order_by_asc(competition::Column::StartDate)
        .all(db)
        .await
        .map_err(db_error)?;
    for c in coming {
        let read = registration_read::Entity::find_by_id(c.id)
            .one(db)
            .await
            .map_err(db_error)?
            .map(|r| r.at.with_timezone(&Utc));
        if !due(read, c.start_date, now) {
            continue;
        }
        polite().await;
        match fetch(c.id).await {
            Ok(players) => save(db, c.id, players).await?,
            Err(e) => error!("Unable to read who is registered for {}: {e}", c.id),
        }
    }
    Ok(())
}

async fn fetch(id: i32) -> std::result::Result<BTreeMap<i32, Entry>, String> {
    let page = client()?
        .get(format!("https://www.pdga.com/tour/event/{id}"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    Ok(registered(&page))
}

async fn save(db: &DatabaseConnection, id: i32, players: BTreeMap<i32, Entry>) -> Result<()> {
    let txn = begin(db).await?;
    // They can be picked, also those who are not in the big events
    crate::pool::add_registered(
        &txn,
        players
            .iter()
            .filter_map(|(n, e)| Some((*n, e.division, e.name.as_deref()?, e.rating)))
            .collect(),
    )
    .await?;
    registration::Entity::delete_many()
        .filter(registration::Column::CompetitionId.eq(id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    if !players.is_empty() {
        registration::Entity::insert_many(players.into_iter().map(|(n, e)| registration::ActiveModel {
            competition_id: Set(id),
            pdga_number: Set(n),
            division: Set(e.division.into()),
        }))
        .exec_without_returning(&txn)
        .await
        .map_err(db_error)?;
    }
    registration_read::Entity::insert(registration_read::ActiveModel {
        competition_id: Set(id),
        at: Set(Utc::now().fixed_offset()),
    })
    .on_conflict(
        OnConflict::column(registration_read::Column::CompetitionId)
            .update_column(registration_read::Column::At)
            .to_owned(),
    )
    .exec_without_returning(&txn)
    .await
    .map_err(db_error)?;
    commit(txn).await
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Registered {
    pub competition_id: i32,
    pub competition: String,
    pub start_date: NaiveDate,
    /// False when PDGA has no list of players yet, so that nothing can be said
    pub known: bool,
    /// Those in the tournament's divisions
    pub players: Vec<InDivision>,
}

#[derive(Serialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InDivision {
    pub pdga_number: i32,
    pub division: Division,
}

impl Registered {
    pub fn has(&self, pdga_number: i32, division: Division) -> bool {
        self.players.contains(&InDivision {
            pdga_number,
            division,
        })
    }
}

/// Those on PDGA's lists and start lists, by competition.
async fn lists(
    db: &impl ConnectionTrait,
    competitions: Vec<i32>,
) -> Result<HashMap<i32, HashSet<InDivision>>> {
    let mut lists: HashMap<i32, HashSet<InDivision>> = HashMap::new();
    for r in registration::Entity::find()
        .filter(registration::Column::CompetitionId.is_in(competitions.clone()))
        .all(db)
        .await
        .map_err(db_error)?
    {
        lists.entry(r.competition_id).or_default().insert(InDivision {
            pdga_number: r.pdga_number,
            division: r.division.into(),
        });
    }
    for p in player_in_competition::Entity::find()
        .filter(player_in_competition::Column::CompetitionId.is_in(competitions))
        .all(db)
        .await
        .map_err(db_error)?
    {
        lists.entry(p.competition_id).or_default().insert(InDivision {
            pdga_number: p.pdga_number,
            division: p.division.into(),
        });
    }
    Ok(lists)
}

/// How likely a player is to be in a competition, given how often they play. The
/// list is None when there is none yet.
fn likely(on_list: Option<bool>, filled: bool, usually: f32) -> f32 {
    match on_list {
        Some(true) => 1.0,
        Some(false) if filled => 0.0,
        // Many register later
        Some(false) => usually * 0.4,
        None => usually,
    }
}

/// Tells for all of the players how likely they are to be in the tournament's
/// coming competitions.
pub async fn fill_in(db: &impl ConnectionTrait, tournament_id: i32, pool: &mut [PoolPlayer]) -> Result<()> {
    let today = Utc::now().date_naive();
    let ids: Vec<i32> = competition_in_fantasy_tournament::Entity::find()
        .filter(
            competition_in_fantasy_tournament::Column::FantasyTournamentId
                .is_in(whole::ids(db, tournament_id).await?),
        )
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|c| c.competition_id)
        .collect();
    let coming = competition::Entity::find()
        .filter(competition::Column::Id.is_in(ids))
        .filter(competition::Column::Status.eq(CompetitionStatus::NotStarted))
        .filter(competition::Column::StartDate.gte(today))
        .all(db)
        .await
        .map_err(db_error)?;
    if coming.is_empty() {
        return Ok(());
    }
    let lists = lists(db, coming.iter().map(|c| c.id).collect()).await?;
    // Whether each of them says something about a division, and is about full
    let mut about: HashMap<Division, Vec<(Option<&HashSet<InDivision>>, bool)>> = HashMap::new();
    for p in pool {
        let about = about.entry(p.division).or_insert_with(|| {
            coming
                .iter()
                .map(|c| {
                    let filled = c.start_date <= today + Days::new(DAYS_FILLED);
                    // Long before, nobody may have registered in the division yet
                    let list = lists
                        .get(&c.id)
                        .filter(|l| filled || l.iter().any(|r| r.division == p.division));
                    (list, filled)
                })
                .collect()
        });
        let who = InDivision {
            pdga_number: p.pdga_number,
            division: p.division,
        };
        let sum: f32 = about
            .iter()
            .map(|(list, filled)| likely(list.map(|l| l.contains(&who)), *filled, p.plays))
            .sum();
        p.plays = sum / coming.len() as f32;
        p.lists = about.iter().filter(|(list, _)| list.is_some()).count();
        p.registered = about
            .iter()
            .filter(|(list, _)| list.is_some_and(|l| l.contains(&who)))
            .count();
    }
    Ok(())
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Coming {
    competition_id: i32,
    name: String,
    start_date: NaiveDate,
    /// None when PDGA has no list yet for the divisions of the tournament
    registered: Option<bool>,
}

/// All of a tournament's coming competitions, for one player.
pub async fn coming(db: &impl ConnectionTrait, tournament_id: i32, pdga_number: i32) -> Result<Vec<Coming>> {
    let ids: Vec<i32> = competition_in_fantasy_tournament::Entity::find()
        .filter(
            competition_in_fantasy_tournament::Column::FantasyTournamentId
                .is_in(whole::ids(db, tournament_id).await?),
        )
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|c| c.competition_id)
        .collect();
    let coming = competition::Entity::find()
        .filter(competition::Column::Id.is_in(ids))
        .filter(competition::Column::Status.eq(CompetitionStatus::NotStarted))
        .filter(competition::Column::StartDate.gte(Utc::now().date_naive()))
        .order_by_asc(competition::Column::StartDate)
        .order_by_asc(competition::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?;
    let divisions = of_tournaments(db, whole::ids(db, tournament_id).await?).await?;
    let lists = lists(db, coming.iter().map(|c| c.id).collect()).await?;
    Ok(coming
        .into_iter()
        .map(|c| {
            let mut list = lists
                .get(&c.id)
                .into_iter()
                .flatten()
                .filter(|p| divisions.contains(&p.division))
                .peekable();
            let known = list.peek().is_some();
            Coming {
                competition_id: c.id,
                name: c.name.trim().to_owned(),
                start_date: c.start_date,
                registered: known.then(|| list.any(|p| p.pdga_number == pdga_number)),
            }
        })
        .collect())
}

/// For the next competition of a tournament.
pub async fn for_next(db: &impl ConnectionTrait, tournament_id: i32) -> Result<Option<Registered>> {
    let ids: Vec<i32> = competition_in_fantasy_tournament::Entity::find()
        .filter(
            competition_in_fantasy_tournament::Column::FantasyTournamentId
                .is_in(whole::ids(db, tournament_id).await?),
        )
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|c| c.competition_id)
        .collect();
    let Some(next) = competition::Entity::find()
        .filter(competition::Column::Id.is_in(ids))
        .filter(competition::Column::Status.eq(CompetitionStatus::NotStarted))
        .filter(competition::Column::StartDate.gte(Utc::now().date_naive()))
        .order_by_asc(competition::Column::StartDate)
        .order_by_asc(competition::Column::Id)
        .one(db)
        .await
        .map_err(db_error)?
    else {
        return Ok(None);
    };
    let divisions = of_tournaments(db, whole::ids(db, tournament_id).await?).await?;
    let mut players: Vec<InDivision> = lists(db, vec![next.id])
        .await?
        .remove(&next.id)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| divisions.contains(&p.division))
        .collect();
    players.sort_unstable();
    Ok(Some(Registered {
        competition_id: next.id,
        competition: next.name.trim().to_owned(),
        start_date: next.start_date,
        known: !players.is_empty() && next.start_date <= Utc::now().date_naive() + Days::new(DAYS_FILLED),
        players,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_page() {
        let page = r##"<h3 class="division" id="MPO">MPO</h3><span id="player-details-27171"> A </span>
            <span id="player-details-44512"> B </span><h3 class="division" id="MP40">MP40</h3>
            <span id="player-details-5"> C </span><h3 class="division" id="MJ18">MJ18</h3>
            <span id="player-details-6"> D </span><tr class="odd"><td class="player"><a href="/player/5"
            class="tooltip">Not here</a></td></tr>
            <h3 class="division" id="FPO">FPO</h3><span id="player-details-81351"> E </span>
            <tr class="odd"><td class="player"><a href="/player/81351" class="tooltip"
            data-tooltip-content="#player-details-81351">Eva O&#039;Ek</a></td><td class="pdga-number">81351</td><td
            title="propagator" class="player-rating propagator">963</td></tr>"##;
        let found = registered(page);
        assert_eq!(
            found.iter().map(|(n, e)| (*n, e.division)).collect::<Vec<_>>(),
            [
                (5, Division::MP40),
                (27171, Division::MPO),
                (44512, Division::MPO),
                (81351, Division::FPO)
            ]
        );
        assert_eq!(found[&5].name, None);
        assert_eq!(found[&81351].name.as_deref(), Some("Eva O'Ek"));
        assert_eq!(found[&81351].rating, Some(963));
        assert!(registered("<div class=\"leaderboard singles mode-reg\"></div>").is_empty());
    }

    #[test]
    fn who_is_likely_to_play() {
        assert_eq!(likely(Some(true), false, 0.1), 1.0);
        assert_eq!(likely(Some(false), true, 1.0), 0.0);
        assert_eq!(likely(Some(false), false, 0.5), 0.2);
        assert_eq!(likely(None, true, 0.5), 0.5);
    }

    #[test]
    fn looks_more_often_at_the_end() {
        let now: DateTime<Utc> = "2027-04-01T12:00:00Z".parse().unwrap();
        let day = |d| NaiveDate::from_ymd_opt(2027, 4, d).unwrap();
        let read = Some(now - Duration::hours(5));
        assert!(due(None, day(30), now));
        assert!(!due(read, day(30), now));
        assert!(due(read, day(4), now));
    }
}
