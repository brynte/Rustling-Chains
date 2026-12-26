//! The players that can be picked. They are read from the start lists of the
//! last year's biggest events, with the ratings that PDGA gives there.

use crate::admin::{begin, commit, db_error};
use crate::calendar::{client, past_big_events, polite};
use crate::divisions::{in_use, of_tournaments};
use crate::dto::{CompetitionInfo, Division};
use crate::error::GenericError;
use crate::player_places::Places;
use chrono::{DateTime, Datelike, Days, TimeZone, Utc, Weekday};
use chrono_tz::Europe::Stockholm;
use entity::sea_orm_active_enums::Division as Stored;
use entity::{
    division_read, known_player, player, player_division_in_fantasy_tournament, player_in_competition,
};
use log::{error, info};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::Expr;
use sea_orm::sea_query::OnConflict;
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, GenericError>;

const ROUND: &str = "https://www.pdga.com/apps/tournament/live-api/live_results_fetch_round.php";
const RETRY: std::time::Duration = std::time::Duration::from_secs(60 * 60);
const LOOK: std::time::Duration = std::time::Duration::from_secs(60);
/// Always read, so that a new tournament has players at once
const OPEN: [Division; 2] = [Division::MPO, Division::FPO];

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
    /// Two letters
    pub country: Option<String>,
    /// In standings and rankings
    pub places: Places,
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
    /// Where they live
    #[serde(rename = "Country")]
    country: Option<String>,
    #[serde(rename = "Nationality")]
    nationality: Option<String>,
}

impl Listed {
    fn from(&self) -> Option<String> {
        [&self.nationality, &self.country]
            .into_iter()
            .flatten()
            .find(|c| c.len() == 2)
            .map(|c| c.to_uppercase())
    }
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
        country: Set(p.from()),
    }))
    .on_conflict(
        OnConflict::column(player::Column::PdgaNumber)
            .value(
                player::Column::Country,
                Expr::cust("COALESCE(excluded.country, player.country)"),
            )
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
        OnConflict::columns([known_player::Column::PdgaNumber, known_player::Column::Division])
            .update_columns([known_player::Column::Rating, known_player::Column::UpdatedAt])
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

/// Those of the tournaments' divisions whose players are to be read now.
async fn due(db: &DatabaseConnection) -> Result<Vec<Division>> {
    let read: HashMap<Division, DateTime<Utc>> = division_read::Entity::find()
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| (r.division.into(), r.at.with_timezone(&Utc)))
        .collect();
    let mut divisions = in_use(db).await?;
    divisions.extend(OPEN);
    divisions.sort_unstable();
    divisions.dedup();
    let now = Utc::now();
    // A restart in the middle does not count as done, and a Tuesday that was
    // missed is made up for at once
    divisions.retain(|d| read.get(d).map_or(true, |at| next_tuesday(*at) <= now));
    Ok(divisions)
}

/// Never returns.
pub async fn keep_updated(db: DatabaseConnection) {
    loop {
        let updated = match due(&db).await {
            Ok(due) if due.is_empty() => Ok(()),
            Ok(due) => update(&db, &due).await,
            Err(e) => Err(format!("{e:?}")),
        };
        let wait = match updated {
            // A tournament may get a new division at any time
            Ok(()) => LOOK,
            Err(e) => {
                error!("Unable to fetch the players of PDGA's biggest events: {e}");
                RETRY
            }
        };
        tokio::time::sleep(wait).await;
    }
}

async fn update(db: &DatabaseConnection, divisions: &[Division]) -> std::result::Result<(), String> {
    let mut events = past_big_events().await?;
    // The oldest first, so that the latest rating is the one that stays
    events.sort_unstable();
    let mut count = 0;
    let mut starts: HashMap<(i32, Division), i32> = HashMap::new();
    let mut problem = None;
    let only_open = divisions.iter().all(|d| OPEN.contains(d));
    for (event, amateur) in events {
        if only_open && amateur {
            continue;
        }
        // Nearly all of the others have both of the open divisions
        let mut offered = divisions.to_vec();
        if !only_open {
            polite().await;
            match CompetitionInfo::divisions_of(event).await {
                Ok(has) => offered.retain(|d| has.contains(d)),
                Err(e) => {
                    problem = Some(format!("{e:?}"));
                    continue;
                }
            }
        }
        for division in offered {
            polite().await;
            match fetch(event, division).await {
                Ok(players) => {
                    count += players.len();
                    let numbers: HashSet<i32> = players.iter().filter_map(|p| p.pdga_number).collect();
                    for number in numbers {
                        *starts.entry((number, division)).or_default() += 1;
                    }
                    save(db, players, division).await.map_err(|e| format!("{e:?}"))?;
                }
                Err(e) => problem = Some(e),
            }
        }
    }
    info!("{count} starts read from PDGA's biggest events");
    match problem {
        Some(e) if count == 0 => Err(e),
        _ => save_starts(db, starts, divisions)
            .await
            .map_err(|e| format!("{e:?}")),
    }
}

async fn save_starts(
    db: &DatabaseConnection,
    starts: HashMap<(i32, Division), i32>,
    divisions: &[Division],
) -> Result<()> {
    let mut by_count: HashMap<(Division, i32), Vec<i32>> = HashMap::new();
    for ((player, division), count) in starts {
        by_count.entry((division, count)).or_default().push(player);
    }
    let txn = begin(db).await?;
    let set = |division: Division, count: i32| {
        known_player::Entity::update_many()
            .col_expr(known_player::Column::Starts, Expr::value(count))
            .filter(known_player::Column::Division.eq(Stored::from(division)))
    };
    for division in divisions {
        set(*division, 0).exec(&txn).await.map_err(db_error)?;
    }
    for ((division, count), players) in by_count {
        set(division, count)
            .filter(known_player::Column::PdgaNumber.is_in(players))
            .exec(&txn)
            .await
            .map_err(db_error)?;
    }
    let now = Utc::now().fixed_offset();
    division_read::Entity::insert_many(divisions.iter().map(|d| division_read::ActiveModel {
        division: Set(d.into()),
        at: Set(now),
    }))
    .on_conflict(
        OnConflict::column(division_read::Column::Division)
            .update_column(division_read::Column::At)
            .to_owned(),
    )
    .exec_without_returning(&txn)
    .await
    .map_err(db_error)?;
    commit(txn).await
}

/// Makes it possible to pick those who are registered for a competition: their
/// PDGA number, division, name and rating.
pub(crate) async fn add_registered(
    db: &impl ConnectionTrait,
    players: Vec<(i32, Division, &str, Option<i32>)>,
) -> Result<()> {
    if players.is_empty() {
        return Ok(());
    }
    player::Entity::insert_many(players.iter().map(|(n, _, name, _)| {
        let (first, last) = name.split_once(' ').unwrap_or((name, ""));
        player::ActiveModel {
            pdga_number: Set(*n),
            first_name: Set(first.to_owned()),
            last_name: Set(last.to_owned()),
            avatar: Set(None),
            country: NotSet,
        }
    }))
    .on_conflict(
        OnConflict::column(player::Column::PdgaNumber)
            .do_nothing()
            .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    let now = Utc::now().fixed_offset();
    known_player::Entity::insert_many(players.into_iter().map(|(n, division, _, rating)| {
        known_player::ActiveModel {
            pdga_number: Set(n),
            division: Set(division.into()),
            rating: Set(rating),
            updated_at: Set(now),
            starts: Set(0),
        }
    }))
    .on_conflict(
        OnConflict::columns([known_player::Column::PdgaNumber, known_player::Column::Division])
            .do_nothing()
            .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    Ok(())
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

/// Also those who play in smaller events, in the divisions of a tournament and
/// its sub-tournaments. Returns how many there were.
pub async fn add_from_event(db: &DatabaseConnection, tournament: i32, event: u32) -> Result<usize> {
    let gave_up = |e: String| {
        error!("Unable to read the players of event {event}: {e}");
        GenericError::PdgaGaveUp("PDGA has no player list for that event")
    };
    let mut ids = vec![tournament];
    ids.extend(crate::parts::subs_of(db, tournament).await?.iter().map(|t| t.id));
    let wanted = of_tournaments(db, ids).await?;
    let has = CompetitionInfo::divisions_of(event).await?;
    let mut count = 0;
    let mut problem = None;
    for division in wanted.into_iter().filter(|d| has.contains(d)) {
        match fetch(event, division).await {
            Ok(players) => {
                count += players.len();
                save(db, players, division).await?;
            }
            Err(e) => problem = Some(e),
        }
    }
    match problem {
        Some(e) if count == 0 => Err(gave_up(e)),
        _ if count == 0 => Err(GenericError::BadRequest(
            "PDGA has no list of players in the tournament's divisions for that event yet",
        )),
        _ => Ok(count),
    }
}

/// Best first. Whoever plays in several divisions is there once for each.
pub async fn all(db: &impl ConnectionTrait) -> Result<Vec<PoolPlayer>> {
    let mut ratings: HashMap<i32, i32> = HashMap::new();
    let mut known: HashMap<(i32, Division), i32> = HashMap::new();
    for p in known_player::Entity::find()
        .order_by_asc(known_player::Column::UpdatedAt)
        .all(db)
        .await
        .map_err(db_error)?
    {
        known.insert((p.pdga_number, p.division.into()), p.starts);
        if let Some(rating) = p.rating {
            ratings.insert(p.pdga_number, rating);
        }
    }
    for p in player_in_competition::Entity::find()
        .all(db)
        .await
        .map_err(db_error)?
    {
        known.entry((p.pdga_number, p.division.into())).or_default();
    }
    let numbers: HashSet<i32> = known.keys().map(|(n, _)| *n).collect();
    for p in player_division_in_fantasy_tournament::Entity::find()
        .all(db)
        .await
        .map_err(db_error)?
    {
        if !numbers.contains(&p.player_pdga_number) {
            known
                .entry((p.player_pdga_number, p.division.into()))
                .or_default();
        }
    }
    let mut most: HashMap<Division, i32> = HashMap::new();
    for ((_, division), starts) in &known {
        let most = most.entry(*division).or_default();
        *most = (*most).max(*starts);
    }
    let names: HashMap<i32, (String, Option<String>)> = player::Entity::find()
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|p| {
            let name = format!("{} {}", p.first_name.trim(), p.last_name.trim());
            (p.pdga_number, (name, p.country))
        })
        .collect();
    let mut pool: Vec<PoolPlayer> = known
        .into_iter()
        .filter_map(|((pdga_number, division), starts)| {
            let (name, country) = names.get(&pdga_number)?.clone();
            Some(PoolPlayer {
                pdga_number,
                name,
                division,
                rating: ratings.get(&pdga_number).copied(),
                starts,
                plays: usually_plays(starts, most[&division]),
                registered: 0,
                lists: 0,
                country,
                places: Places::new(),
            })
        })
        .collect();
    pool.sort_by(|a, b| {
        b.rating
            .cmp(&a.rating)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| b.starts.cmp(&a.starts))
            .then_with(|| a.division.cmp(&b.division))
    });
    Ok(pool)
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
