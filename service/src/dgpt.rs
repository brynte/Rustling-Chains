//! The DGPT World Standings. StatMando, which counts them, has the current
//! season; how earlier ones ended stays in the database.

use crate::admin::{begin, commit, db_error};
use crate::calendar::client;
use crate::error::GenericError;
use chrono::{Datelike, Utc};
use entity::dgpt_standing::{ActiveModel, Column, Entity, Model};
use lazy_static::lazy_static;
use log::{error, info};
use regex::Regex;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect};
use serde::Serialize;
use std::collections::HashSet;
use std::time::Duration;

type Result<T> = std::result::Result<T, GenericError>;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY: Duration = Duration::from_secs(60 * 60);
const PAUSE: Duration = Duration::from_secs(5);
/// This one and the last
const SEASONS: usize = 2;

#[derive(Serialize, JsonSchema, Debug)]
pub struct Standing {
    season: i32,
    #[serde(skip)]
    division: Option<String>,
    /// None if the player is not in the standings
    place: Option<i32>,
    points: Option<f64>,
}

/// The latest seasons first. `page` is the name of the player's page at StatMando.
pub async fn of(db: &impl ConnectionTrait, player: i32, page: Option<&str>) -> Result<Vec<Standing>> {
    let mut seasons: Vec<i32> = Entity::find()
        .select_only()
        .column(Column::Season)
        .distinct()
        .filter(Column::Season.lte(Utc::now().year()))
        .into_tuple()
        .all(db)
        .await
        .map_err(db_error)?;
    seasons.sort_unstable_by_key(|s| std::cmp::Reverse(*s));
    seasons.truncate(SEASONS);
    let names = [Some(player.to_string()), page.map(str::to_owned)];
    let rows = Entity::find()
        .filter(Column::Player.is_in(names.into_iter().flatten()))
        .all(db)
        .await
        .map_err(db_error)?;
    Ok(seasons
        .into_iter()
        .map(|season| {
            // In both divisions only if one is a one-off
            let row = rows
                .iter()
                .filter(|r| r.season == season)
                .max_by(|a, b| a.points.total_cmp(&b.points));
            Standing {
                season,
                division: row.map(|r| r.division.clone()),
                place: row.map(|r| r.place),
                points: row.map(|r| r.points),
            }
        })
        .collect())
}

/// The player's page at the DGPT, for those who are in the standings.
pub fn page(player: i32, standings: &[Standing]) -> Option<String> {
    standings.iter().find_map(|s| {
        let division = s.division.as_ref()?;
        Some(format!(
            "https://www.dgpt.com/player/?player_id={player}&season={}&division={division}",
            s.season
        ))
    })
}

/// Never returns.
pub async fn keep_updated(db: DatabaseConnection) {
    loop {
        let mut wait = DAY;
        for division in ["mpo", "fpo"] {
            match update(&db, division).await {
                Ok(n) => info!("{n} players read from the DGPT standings in {division}"),
                Err(e) => {
                    error!("Unable to read the DGPT standings in {division}: {e}");
                    wait = RETRY;
                }
            }
            tokio::time::sleep(PAUSE).await;
        }
        tokio::time::sleep(wait).await;
    }
}

pub(crate) fn address(list: &str, division: &str) -> String {
    format!("https://statmando.com/rankings/{list}/{division}")
}

pub(crate) async fn fetch(list: &str, division: &str) -> std::result::Result<String, String> {
    client()?
        .get(address(list, division))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())
}

async fn update(db: &DatabaseConnection, division: &str) -> std::result::Result<usize, String> {
    let rows = read(&fetch("dgpt", division).await?, division);
    // Nothing is better than taking away what is there
    if rows.is_empty() {
        return Err("the page has no standings".into());
    }
    let count = rows.len();
    save(db, rows).await.map_err(|e| format!("{e:?}"))?;
    Ok(count)
}

async fn save(db: &DatabaseConnection, rows: Vec<Model>) -> Result<()> {
    let txn = begin(db).await?;
    Entity::delete_many()
        .filter(Column::Season.eq(rows[0].season))
        .filter(Column::Division.eq(rows[0].division.clone()))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    Entity::insert_many(rows.into_iter().map(|r| ActiveModel {
        season: Set(r.season),
        division: Set(r.division),
        player: Set(r.player),
        place: Set(r.place),
        points: Set(r.points),
    }))
    .exec_without_returning(&txn)
    .await
    .map_err(db_error)?;
    commit(txn).await
}

fn read(page: &str, division: &str) -> Vec<Model> {
    lazy_static! {
        static ref WEEK: Regex = Regex::new(r"Week:</b>\s*(\d{4})-\d+").unwrap();
    }
    let Some(season) = WEEK.captures(page).and_then(|c| c[1].parse().ok()) else {
        return Vec::new();
    };
    rows(page)
        .into_iter()
        .map(|r| Model {
            season,
            division: division.to_uppercase(),
            player: r.player,
            place: r.place,
            points: r.points,
        })
        .collect()
}

/// A player in any of the rankings at StatMando.
pub(crate) struct Row {
    /// The PDGA number, or the name of their page
    pub player: String,
    pub place: i32,
    pub points: f64,
}

/// The rankings start with the same columns: the place, how it has changed, the
/// player and the points.
pub(crate) fn rows(page: &str) -> Vec<Row> {
    lazy_static! {
        static ref CELL: Regex = Regex::new(r"(?s)<td[^>]*>(.*?)</td>").unwrap();
        // The page of the player, or of their history in the ranking
        static ref PLAYER: Regex = Regex::new(r#"/player/([^/"]+)"#).unwrap();
    }
    let mut seen = HashSet::new();
    page.split("<tr")
        .filter_map(|row| {
            let cells: Vec<&str> = CELL
                .captures_iter(row)
                .filter_map(|c| Some(c.get(1)?.as_str().trim()))
                .collect();
            Some(Row {
                player: PLAYER.captures(cells.get(2)?)?[1].to_owned(),
                place: cells[0].parse().ok()?,
                points: cells.get(3)?.replace(',', "").parse().ok()?,
            })
        })
        .filter(|r| seen.insert(r.player.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{read, rows};

    #[test]
    fn reads_a_ranking_that_links_to_the_history() {
        let page = "<tr><td>7</td><td>-1</td><td>\n<a href=\"/rankings/official/mpo/player/a-b\">A B</a>\
                    </td><td> 3829.58 </td><td>-50.17</td></tr>";
        let rows = rows(page);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (rows[0].player.as_str(), rows[0].place, rows[0].points),
            ("a-b", 7, 3829.58)
        );
    }

    #[test]
    fn reads_the_standings() {
        let row = |place: &str, page: &str, points: &str| {
            format!(
                "<tr>\n<td>\n {place}\n</td><td> 0 </td><td class=\"x\">\n\
                 <a href=\"/player/{page}/profile\">Name</a>*</td><td>\n{points} </td><td>1</td></tr>"
            )
        };
        let page = format!(
            "<b>Week:</b> 2026-40<br/><tr><th>Rank</th></tr>{}{}{}",
            row("1", "a-b", "2,466.67"),
            row("2", "c-d", "19"),
            row("", "e-f", "")
        );
        let rows = read(&page, "mpo");
        let short: Vec<_> = rows
            .iter()
            .map(|r| {
                (
                    r.season,
                    r.division.as_str(),
                    r.player.as_str(),
                    r.place,
                    r.points,
                )
            })
            .collect();
        assert_eq!(
            short,
            [(2026, "MPO", "a-b", 1, 2466.67), (2026, "MPO", "c-d", 2, 19.0)]
        );
        assert!(read("<html></html>", "mpo").is_empty());
    }
}
