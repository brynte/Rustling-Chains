//! What happens to the scores while competitions are on.

use crate::error::GenericError;
use chrono::{DateTime, Duration, FixedOffset, Utc};
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::{competition, competition_in_fantasy_tournament, player, score_change};
use rocket::error;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

/// Changes are added up over this time.
const RECENT_MINUTES: i64 = 30;
/// How many of the latest changes are told one by one.
const LATEST: u64 = 20;
const KEEP_DAYS: i64 = 3;

/// (participant, PDGA number) and score
pub(crate) type Scores = BTreeMap<(i32, i32), i32>;

#[derive(Serialize, JsonSchema, Debug, Default)]
pub struct Live {
    /// The competitions that are on
    competitions: Vec<LiveCompetition>,
    recent_minutes: i64,
    /// How much the scores have changed in that time
    recent: Vec<RecentChange>,
    /// Newest first
    latest: Vec<LatestChange>,
}

#[derive(Serialize, JsonSchema, Debug)]
struct LiveCompetition {
    id: i32,
    name: String,
}

#[derive(Serialize, JsonSchema, Debug, PartialEq)]
struct RecentChange {
    competition_id: i32,
    user_id: i32,
    pdga_number: i32,
    change: i32,
}

#[derive(Serialize, JsonSchema, Debug)]
struct LatestChange {
    at: DateTime<FixedOffset>,
    competition_id: i32,
    user_id: i32,
    pdga_number: i32,
    player: String,
    before: i32,
    after: i32,
}

/// Those that differ, as (participant, PDGA number, before, after).
fn differences(before: &Scores, after: &Scores) -> Vec<(i32, i32, i32, i32)> {
    let mut keys: Vec<_> = before.keys().chain(after.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter_map(|k| {
            let score = |s: &Scores| s.get(k).copied().unwrap_or(0);
            let (b, a) = (score(before), score(after));
            (a != b).then_some((k.0, k.1, b, a))
        })
        .collect()
}

fn add_up(changes: &[score_change::Model]) -> Vec<RecentChange> {
    let mut sums: BTreeMap<_, i32> = BTreeMap::new();
    for c in changes {
        *sums
            .entry((c.competition_id, c.user_id, c.pdga_number))
            .or_default() += c.score_after - c.score_before;
    }
    sums.into_iter()
        .filter(|(_, change)| *change != 0)
        .map(|((competition_id, user_id, pdga_number), change)| RecentChange {
            competition_id,
            user_id,
            pdga_number,
            change,
        })
        .collect()
}

fn db_error(e: DbErr) -> GenericError {
    error!("Unable to read or save score changes: {e:#?}");
    GenericError::UnknownError("Unable to read or save score changes")
}

pub(crate) async fn save_changes(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    competition_id: i32,
    before: &Scores,
    after: &Scores,
) -> Result<(), GenericError> {
    let now = Utc::now().fixed_offset();
    let changes: Vec<_> = differences(before, after)
        .into_iter()
        .map(|(user, player, before, after)| score_change::ActiveModel {
            id: NotSet,
            fantasy_tournament_id: Set(tournament_id),
            competition_id: Set(competition_id),
            user_id: Set(user),
            pdga_number: Set(player),
            score_before: Set(before),
            score_after: Set(after),
            at: Set(now),
        })
        .collect();
    if changes.is_empty() {
        return Ok(());
    }
    score_change::Entity::delete_many()
        .filter(score_change::Column::At.lt(now - Duration::days(KEEP_DAYS)))
        .exec(db)
        .await
        .map_err(db_error)?;
    score_change::Entity::insert_many(changes)
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

pub async fn show(db: &impl ConnectionTrait, tournament_id: i32) -> Result<Live, GenericError> {
    let ids: Vec<i32> = competition_in_fantasy_tournament::Entity::find()
        .filter(competition_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|c| c.competition_id)
        .collect();
    let on = competition::Entity::find()
        .filter(competition::Column::Id.is_in(ids))
        .filter(competition::Column::Status.eq(CompetitionStatus::Running))
        .filter(crate::pause::shown(competition::Column::Id))
        .order_by_asc(competition::Column::StartDate)
        .all(db)
        .await
        .map_err(db_error)?;
    if on.is_empty() {
        return Ok(Live::default());
    }
    let changes = score_change::Entity::find()
        .filter(score_change::Column::FantasyTournamentId.eq(tournament_id))
        .filter(score_change::Column::CompetitionId.is_in(on.iter().map(|c| c.id)));
    let recent = changes
        .clone()
        .filter(score_change::Column::At.gt(Utc::now() - Duration::minutes(RECENT_MINUTES)))
        .all(db)
        .await
        .map_err(db_error)?;
    let latest = changes
        .order_by_desc(score_change::Column::Id)
        .limit(LATEST)
        .all(db)
        .await
        .map_err(db_error)?;
    let names: HashMap<i32, String> = player::Entity::find()
        .filter(player::Column::PdgaNumber.is_in(latest.iter().map(|c| c.pdga_number)))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|p| (p.pdga_number, format!("{} {}", p.first_name, p.last_name)))
        .collect();
    Ok(Live {
        competitions: on
            .into_iter()
            .map(|c| LiveCompetition {
                id: c.id,
                name: c.name,
            })
            .collect(),
        recent_minutes: RECENT_MINUTES,
        recent: add_up(&recent),
        latest: latest
            .into_iter()
            .map(|c| LatestChange {
                at: c.at,
                competition_id: c.competition_id,
                user_id: c.user_id,
                pdga_number: c.pdga_number,
                player: names
                    .get(&c.pdga_number)
                    .cloned()
                    .unwrap_or_else(|| format!("PDGA {}", c.pdga_number)),
                before: c.score_before,
                after: c.score_after,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_differences() {
        let before = Scores::from([((1, 10), 40), ((1, 11), 5), ((2, 12), 7)]);
        let after = Scores::from([((1, 10), 55), ((1, 11), 5), ((2, 13), 3)]);
        assert_eq!(
            differences(&before, &after),
            [(1, 10, 40, 55), (2, 12, 7, 0), (2, 13, 0, 3)]
        );
        assert!(differences(&after, &after).is_empty());
    }

    #[test]
    fn adds_up_changes() {
        let change = |player, before, after| score_change::Model {
            id: 0,
            fantasy_tournament_id: 1,
            competition_id: 2,
            user_id: 3,
            pdga_number: player,
            score_before: before,
            score_after: after,
            at: Utc::now().fixed_offset(),
        };
        // Up and back again is no change
        let changes = [
            change(10, 0, 5),
            change(10, 5, 12),
            change(11, 4, 9),
            change(11, 9, 4),
        ];
        assert_eq!(
            add_up(&changes),
            [RecentChange {
                competition_id: 2,
                user_id: 3,
                pdga_number: 10,
                change: 12
            }]
        );
    }
}
