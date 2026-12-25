//! The players that can be picked. They are read from the start lists of the
//! last year's biggest events, with the ratings that PDGA gives there.

use crate::admin::{begin, commit, db_error};
use crate::calendar::{client, past_big_events, polite};
use crate::dto::Division;
use crate::error::GenericError;
use chrono::{DateTime, Datelike, Days, TimeZone, Utc, Weekday};
use chrono_tz::Europe::Stockholm;
use entity::{known_player, known_players_read, player, player_division_in_fantasy_tournament};
use log::{error, info};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::OnConflict;
use sea_orm::sea_query::Expr;
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, GenericError>;

const ROUND: &str = "https://www.pdga.com/apps/tournament/live-api/live_results_fetch_round.php";
const RETRY: std::time::Duration = std::time::Duration::from_secs(60 * 60);

#[derive(Serialize, JsonSchema, Clone, Debug)]
pub struct PoolPlayer {
    pub pdga_number: i32,
    pub name: String,
    pub division: Division,
    pub rating: Option<i32>,
    /// In the last year's big events
    pub starts: i32,
    /// How likely the player is to be in the tournament's coming competitions, from
    /// 0 to 1
    pub plays: f32,
    /// How many of the coming competitions that have a list the player is on
    pub registered: usize,
    /// How many of them have a list
    pub lists: usize,
}

#[derive(Deserialize)]
struct Listed {
    #[serde(rename = "PDGANum")]
    pdga_number: Option<i32>,
    #[serde(rename = "FirstName")]
    first_name: Option<String>,
    #[serde(rename = "LastName")]
    last_name: Option<String>,
    #[serde(rename = "AvatarURL")]
    avatar: Option<String>,
    #[serde(rename = "Rating")]
    rating: Option<i32>,
}

/// The scores are in one pool or in a list of pools.
fn listed(answer: &Value) -> Vec<Listed> {
    let data = &answer["data"];
    let pools: Vec<&Value> = match data {
        Value::Array(pools) => pools.iter().collect(),
        one => vec![one],
    };
    pools
        .into_iter()
        .filter_map(|p| p["scores"].as_array())
        .flatten()
        .filter_map(|s| serde_json::from_value(s.clone()).ok())
        .filter(|p: &Listed| p.pdga_number.is_some_and(|n| n > 0))
        .collect()
}

async fn fetch(event: u32, division: Division) -> std::result::Result<Vec<Listed>, String> {
    let query = [
        ("TournID", event.to_string()),
        ("Round", "1".into()),
        ("Division", division.to_string()),
    ];
    let answer: Value = client()?
        .get(ROUND)
        .query(&query)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    Ok(listed(&answer))
}

async fn save(db: &DatabaseConnection, players: Vec<Listed>, division: Division) -> Result<()> {
    let mut seen = HashSet::new();
    let players: Vec<(i32, Listed)> = players
        .into_iter()
        .filter_map(|p| p.pdga_number.map(|n| (n, p)))
        .filter(|(n, _)| seen.insert(*n))
        .collect();
    if players.is_empty() {
        return Ok(());
    }
    let txn = begin(db).await?;
    player::Entity::insert_many(players.iter().map(|(n, p)| player::ActiveModel {
        pdga_number: Set(*n),
        first_name: Set(p.first_name.clone().unwrap_or_default()),
        last_name: Set(p.last_name.clone().unwrap_or_default()),
        avatar: Set(p.avatar.as_ref().map(|a| format!("https://www.pdga.com{a}"))),
    }))
    .on_conflict(
        OnConflict::column(player::Column::PdgaNumber)
            .do_nothing()
            .to_owned(),
    )
    .exec_without_returning(&txn)
    .await
    .map_err(db_error)?;
    let now = Utc::now().fixed_offset();
    known_player::Entity::insert_many(players.iter().map(|(n, p)| known_player::ActiveModel {
        pdga_number: Set(*n),
        division: Set(division.into()),
        rating: Set(p.rating.filter(|r| *r > 0)),
        updated_at: Set(now),
        starts: NotSet,
    }))
    .on_conflict(
        OnConflict::column(known_player::Column::PdgaNumber)
            .update_columns([
                known_player::Column::Division,
                known_player::Column::Rating,
                known_player::Column::UpdatedAt,
            ])
            .to_owned(),
    )
    .exec_without_returning(&txn)
    .await
    .map_err(db_error)?;
    commit(txn).await
}

/// The first Tuesday at 12:00 in Sweden after a time. PDGA has the start lists of
/// the weekend by then.
fn next_tuesday(after: DateTime<Utc>) -> DateTime<Utc> {
    let today = after.with_timezone(&Stockholm).date_naive();
    (0..=7)
        .map(|n| today + Days::new(n))
        .filter(|d| d.weekday() == Weekday::Tue)
        .filter_map(|d| d.and_hms_opt(12, 0, 0))
        // Summer time never starts or ends at noon
        .filter_map(|t| Stockholm.from_local_datetime(&t).single())
        .map(|t| t.with_timezone(&Utc))
        .find(|t| *t > after)
        .unwrap_or(after + Days::new(7))
}

/// Never returns.
pub async fn keep_updated(db: DatabaseConnection) {
    loop {
        // A restart in the middle does not count as done, and a Tuesday that
        // was missed is made up for at once
        let latest = known_players_read::Entity::find()
            .order_by_desc(known_players_read::Column::At)
            .one(&db)
            .await
            .ok()
            .flatten()
            .map(|p| p.at.with_timezone(&Utc));
        let due = latest.map_or_else(Utc::now, next_tuesday);
        if let Ok(wait) = (due - Utc::now()).to_std() {
            tokio::time::sleep(wait).await;
        }
        if let Err(e) = update(&db).await {
            error!("Unable to fetch the players of PDGA's biggest events: {e}");
            tokio::time::sleep(RETRY).await;
        }
    }
}

async fn update(db: &DatabaseConnection) -> std::result::Result<(), String> {
    let mut events = past_big_events().await?;
    // The oldest first, so that the latest rating is the one that stays
    events.sort_unstable();
    let mut count = 0;
    let mut starts: HashMap<i32, i32> = HashMap::new();
    let mut problem = None;
    for event in events {
        for division in [Division::MPO, Division::FPO] {
            polite().await;
            match fetch(event, division).await {
                Ok(players) => {
                    count += players.len();
                    let numbers: HashSet<i32> = players.iter().filter_map(|p| p.pdga_number).collect();
                    for number in numbers {
                        *starts.entry(number).or_default() += 1;
                    }
                    save(db, players, division).await.map_err(|e| format!("{e:?}"))?;
                }
                // Not all of them have both divisions
                Err(e) => problem = Some(e),
            }
        }
    }
    info!("{count} starts read from PDGA's biggest events");
    match problem {
        Some(e) if count == 0 => Err(e),
        _ => {
            save_starts(db, starts).await.map_err(|e| format!("{e:?}"))?;
            let now = known_players_read::ActiveModel {
                at: Set(Utc::now().fixed_offset()),
            };
            known_players_read::Entity::insert(now)
                .exec_without_returning(db)
                .await
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
    }
}

async fn save_starts(db: &DatabaseConnection, starts: HashMap<i32, i32>) -> Result<()> {
    let mut by_count: HashMap<i32, Vec<i32>> = HashMap::new();
    for (player, count) in starts {
        by_count.entry(count).or_default().push(player);
    }
    let txn = begin(db).await?;
    let set = |count: i32| {
        known_player::Entity::update_many().col_expr(known_player::Column::Starts, Expr::value(count))
    };
    set(0).exec(&txn).await.map_err(db_error)?;
    for (count, players) in by_count {
        set(count)
            .filter(known_player::Column::PdgaNumber.is_in(players))
            .exec(&txn)
            .await
            .map_err(db_error)?;
    }
    commit(txn).await
}

/// How likely someone is to be in a big event that has no list yet: those who
/// play more than about half of them are counted on.
fn usually_plays(starts: i32, most: i32) -> f32 {
    if most == 0 {
        // Not read yet
        return 1.0;
    }
    (starts as f32 / (most as f32 * 0.6)).clamp(0.05, 1.0)
}

/// Also those who play in smaller events. Returns how many there were.
pub async fn add_from_event(db: &DatabaseConnection, event: u32) -> Result<usize> {
    let gave_up = |e: String| {
        error!("Unable to read the players of event {event}: {e}");
        GenericError::PdgaGaveUp("PDGA has no player list for that event")
    };
    let mut count = 0;
    for division in [Division::MPO, Division::FPO] {
        let players = match fetch(event, division).await {
            Ok(players) => players,
            Err(_) if count > 0 || division == Division::MPO => continue,
            Err(e) => return Err(gave_up(e)),
        };
        count += players.len();
        save(db, players, division).await?;
    }
    if count == 0 {
        return Err(GenericError::BadRequest(
            "PDGA has no list of MPO or FPO players for that event yet",
        ));
    }
    Ok(count)
}

/// Best first.
pub async fn all(db: &impl ConnectionTrait) -> Result<Vec<PoolPlayer>> {
    let mut known: HashMap<i32, (Division, Option<i32>, i32)> =
        player_division_in_fantasy_tournament::Entity::find()
            .all(db)
            .await
            .map_err(db_error)?
            .into_iter()
            .map(|p| (p.player_pdga_number, (p.division.into(), None, 0)))
            .collect();
    for p in known_player::Entity::find().all(db).await.map_err(db_error)? {
        known.insert(p.pdga_number, (p.division.into(), p.rating, p.starts));
    }
    let mut pool: Vec<PoolPlayer> = player::Entity::find()
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .filter_map(|p| {
            let (division, rating, starts) = known.get(&p.pdga_number)?;
            Some(PoolPlayer {
                pdga_number: p.pdga_number,
                name: format!("{} {}", p.first_name.trim(), p.last_name.trim()),
                division: *division,
                rating: *rating,
                starts: *starts,
                plays: 1.0,
                registered: 0,
                lists: 0,
            })
        })
        .collect();
    let most = |d: Division| {
        let starts = pool.iter().filter(|p| p.division == d).map(|p| p.starts);
        starts.max().unwrap_or(0)
    };
    let (mpo, fpo) = (most(Division::MPO), most(Division::FPO));
    for p in &mut pool {
        p.plays = usually_plays(p.starts, if p.division == Division::MPO { mpo } else { fpo });
    }
    pool.sort_by(|a, b| b.rating.cmp(&a.rating).then_with(|| a.name.cmp(&b.name)));
    Ok(pool)
}

pub(crate) async fn division_of(db: &impl ConnectionTrait, player: i32) -> Result<Option<Division>> {
    Ok(known_player::Entity::find_by_id(player)
        .one(db)
        .await
        .map_err(db_error)?
        .map(|p| p.division.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuesdays_at_noon() {
        let time = |t: &str| t.parse::<DateTime<Utc>>().unwrap();
        for (after, next) in [
            ("2026-12-25T17:00:00Z", "2026-12-29T11:00:00Z"),
            ("2026-12-29T10:59:00Z", "2026-12-29T11:00:00Z"),
            ("2026-12-29T11:00:00Z", "2027-01-05T11:00:00Z"),
            // Already Tuesday in Sweden
            ("2027-01-04T23:30:00Z", "2027-01-05T11:00:00Z"),
            // Summer time starts in between
            ("2027-03-27T12:00:00Z", "2027-03-30T10:00:00Z"),
        ] {
            assert_eq!(next_tuesday(time(after)), time(next), "{after}");
        }
    }

    #[test]
    fn who_usually_plays() {
        assert_eq!(usually_plays(0, 0), 1.0);
        assert_eq!(usually_plays(0, 20), 0.05);
        assert_eq!(usually_plays(6, 20), 0.5);
        assert_eq!(usually_plays(15, 20), 1.0);
    }

    #[test]
    fn reads_both_shapes() {
        let scores = serde_json::json!({"scores": [
            {"PDGANum": 5, "FirstName": "A", "LastName": "B", "Rating": 1000, "AvatarURL": null},
            {"PDGANum": null, "FirstName": "No", "LastName": "Number", "Rating": null},
        ]});
        let one = listed(&serde_json::json!({ "data": scores }));
        assert_eq!((one.len(), one[0].rating), (1, Some(1000)));
        assert_eq!(listed(&serde_json::json!({"data": [scores, scores]})).len(), 2);
        assert_eq!(listed(&serde_json::json!({"data": null})).len(), 0);
    }
}
