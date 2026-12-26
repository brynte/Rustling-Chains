//! The rankings at StatMando other than the DGPT World Standings (`dgpt`), as
//! they are right now. Read once a day.

use crate::admin::{begin, commit, db_error};
use crate::dgpt::{self, Row};
use crate::error::GenericError;
use entity::ranking::{ActiveModel, Column, Entity};
use log::{error, info};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter};
use serde::Serialize;
use std::time::Duration;

type Result<T> = std::result::Result<T, GenericError>;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY: Duration = Duration::from_secs(60 * 60);
const PAUSE: Duration = Duration::from_secs(5);

/// In the address of the page, and what it is called here; shown in this order.
/// Not there: MultiView, which only puts others together, and The People's.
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

#[derive(Serialize, JsonSchema, Debug, PartialEq)]
pub struct Ranking {
    name: String,
    /// Where to see all of it
    url: String,
    place: i32,
    points: f64,
}

/// The ones that the player is in. `page` is the name of their page at StatMando.
pub async fn of(db: &impl ConnectionTrait, page: Option<&str>) -> Result<Vec<Ranking>> {
    let Some(page) = page else {
        return Ok(Vec::new());
    };
    let rows = Entity::find()
        .filter(Column::Player.eq(page))
        .all(db)
        .await
        .map_err(db_error)?;
    Ok(LISTS
        .iter()
        .filter_map(|(list, name)| {
            // In both divisions only if one is a one-off
            let row = rows
                .iter()
                .filter(|r| r.list == *list)
                .max_by(|a, b| a.points.total_cmp(&b.points))?;
            Some(Ranking {
                name: (*name).to_owned(),
                url: dgpt::address(list, &row.division.to_lowercase()),
                place: row.place,
                points: row.points,
            })
        })
        .collect())
}

/// Never returns.
pub async fn keep_updated(db: DatabaseConnection) {
    loop {
        let mut wait = DAY;
        for (list, _) in LISTS {
            for division in ["mpo", "fpo"] {
                match update(&db, list, division).await {
                    Ok(n) => info!("{n} players read from the ranking {list} in {division}"),
                    Err(e) => {
                        error!("Unable to read the ranking {list} in {division}: {e}");
                        wait = RETRY;
                    }
                }
                tokio::time::sleep(PAUSE).await;
            }
        }
        tokio::time::sleep(wait).await;
    }
}

async fn update(db: &DatabaseConnection, list: &str, division: &str) -> std::result::Result<usize, String> {
    let rows = dgpt::rows(&dgpt::fetch(list, division).await?);
    // Nothing is better than taking away what is there
    if rows.is_empty() {
        return Err("the page has no ranking".into());
    }
    let count = rows.len();
    save(db, list, &division.to_uppercase(), rows)
        .await
        .map_err(|e| format!("{e:?}"))?;
    Ok(count)
}

async fn save(db: &DatabaseConnection, list: &str, division: &str, rows: Vec<Row>) -> Result<()> {
    let txn = begin(db).await?;
    Entity::delete_many()
        .filter(Column::List.eq(list))
        .filter(Column::Division.eq(division))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    // A question to the database has room for 65 535 values
    for some in rows.chunks(5000) {
        Entity::insert_many(some.iter().map(|r| ActiveModel {
            list: Set(list.to_owned()),
            division: Set(division.to_owned()),
            player: Set(r.player.clone()),
            place: Set(r.place),
            points: Set(r.points),
        }))
        .exec_without_returning(&txn)
        .await
        .map_err(db_error)?;
    }
    commit(txn).await
}
