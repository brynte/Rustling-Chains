//! Who is registered for the coming competitions, read from their pages at PDGA.

use crate::admin::{begin, commit, db_error};
use crate::calendar::{client, polite};
use crate::error::GenericError;
use crate::pool::PoolPlayer;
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
use std::collections::{BTreeSet, HashMap, HashSet};

type Result<T> = std::result::Result<T, GenericError>;

/// How long before a competition its list is read. A draft can be long before.
const DAYS_BEFORE: u64 = 365;
/// When most have registered, so that it means something not to be on the list.
const DAYS_FILLED: u64 = 60;
const EVERY: std::time::Duration = std::time::Duration::from_secs(10 * 60);

lazy_static! {
    static ref DIVISION: Regex = Regex::new(r#"<h3 class="division" id="([^"]*)""#).unwrap();
    static ref PLAYER: Regex = Regex::new(r#"id="player-details-(\d+)""#).unwrap();
}

/// The PDGA numbers under MPO and FPO.
fn registered(page: &str) -> BTreeSet<i32> {
    let starts: Vec<(usize, &str)> = DIVISION
        .captures_iter(page)
        .filter_map(|c| Some((c.get(0)?.start(), c.get(1)?.as_str())))
        .collect();
    let mut all = BTreeSet::new();
    for (i, (from, name)) in starts.iter().enumerate() {
        if !["MPO", "FPO"].contains(name) {
            continue;
        }
        let to = starts.get(i + 1).map_or(page.len(), |s| s.0);
        all.extend(
            PLAYER
                .captures_iter(&page[*from..to])
                .filter_map(|c| c[1].parse::<i32>().ok()),
        );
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

async fn fetch(id: i32) -> std::result::Result<BTreeSet<i32>, String> {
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

async fn save(db: &DatabaseConnection, id: i32, players: BTreeSet<i32>) -> Result<()> {
    let txn = begin(db).await?;
    registration::Entity::delete_many()
        .filter(registration::Column::CompetitionId.eq(id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    if !players.is_empty() {
        registration::Entity::insert_many(players.into_iter().map(|p| registration::ActiveModel {
            competition_id: Set(id),
            pdga_number: Set(p),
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
    /// PDGA numbers
    pub players: Vec<i32>,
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
        .filter(competition_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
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
    let mut lists: HashMap<i32, HashSet<i32>> = HashMap::new();
    let coming_ids: Vec<i32> = coming.iter().map(|c| c.id).collect();
    for r in registration::Entity::find()
        .filter(registration::Column::CompetitionId.is_in(coming_ids.clone()))
        .all(db)
        .await
        .map_err(db_error)?
    {
        lists.entry(r.competition_id).or_default().insert(r.pdga_number);
    }
    for p in player_in_competition::Entity::find()
        .filter(player_in_competition::Column::CompetitionId.is_in(coming_ids))
        .all(db)
        .await
        .map_err(db_error)?
    {
        lists.entry(p.competition_id).or_default().insert(p.pdga_number);
    }
    for p in pool {
        let sum: f32 = coming
            .iter()
            .map(|c| {
                let on_list = lists.get(&c.id).map(|l| l.contains(&p.pdga_number));
                likely(on_list, c.start_date <= today + Days::new(DAYS_FILLED), p.plays)
            })
            .sum();
        p.plays = sum / coming.len() as f32;
        p.lists = lists.len();
        p.registered = lists.values().filter(|l| l.contains(&p.pdga_number)).count();
    }
    Ok(())
}

/// For the next competition of a tournament.
pub async fn for_next(db: &impl ConnectionTrait, tournament_id: i32) -> Result<Option<Registered>> {
    let ids: Vec<i32> = competition_in_fantasy_tournament::Entity::find()
        .filter(competition_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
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
    let mut players: BTreeSet<i32> = registration::Entity::find()
        .filter(registration::Column::CompetitionId.eq(next.id))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| r.pdga_number)
        .collect();
    // The start list, which comes shortly before
    players.extend(
        player_in_competition::Entity::find()
            .filter(player_in_competition::Column::CompetitionId.eq(next.id))
            .all(db)
            .await
            .map_err(db_error)?
            .into_iter()
            .map(|p| p.pdga_number),
    );
    Ok(Some(Registered {
        competition_id: next.id,
        competition: next.name.trim().to_owned(),
        start_date: next.start_date,
        known: !players.is_empty() && next.start_date <= Utc::now().date_naive() + Days::new(DAYS_FILLED),
        players: players.into_iter().collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_page() {
        let page = r#"<h3 class="division" id="MPO">MPO</h3><span id="player-details-27171"> A </span>
            <span id="player-details-44512"> B </span><h3 class="division" id="MP40">MP40</h3>
            <span id="player-details-5"> C </span><h3 class="division" id="FPO">FPO</h3>
            <span id="player-details-81351"> D </span>"#;
        assert_eq!(registered(page), BTreeSet::from([27171, 44512, 81351]));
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
