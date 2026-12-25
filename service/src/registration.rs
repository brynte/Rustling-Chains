//! Who is registered for the coming competitions, read from their pages at PDGA.

use crate::admin::{begin, commit, db_error};
use crate::calendar::{client, polite};
use crate::error::GenericError;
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
use std::collections::BTreeSet;

type Result<T> = std::result::Result<T, GenericError>;

/// How long before a competition it is worth looking.
const DAYS_BEFORE: u64 = 60;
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
    let near = start <= now.date_naive() + Days::new(7);
    read.map_or(true, |r| now - r >= Duration::hours(if near { 4 } else { 24 }))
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
        known: !players.is_empty(),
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
    fn looks_more_often_at_the_end() {
        let now: DateTime<Utc> = "2027-04-01T12:00:00Z".parse().unwrap();
        let day = |d| NaiveDate::from_ymd_opt(2027, 4, d).unwrap();
        let read = Some(now - Duration::hours(5));
        assert!(due(None, day(30), now));
        assert!(!due(read, day(30), now));
        assert!(due(read, day(4), now));
    }
}
