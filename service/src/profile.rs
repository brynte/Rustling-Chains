//! What there is to know about a disc golfer, seen from a tournament.

use crate::admin::db_error;
use crate::deals::{named, owner_of, player_names, user_names, Named};
use crate::divisions;
use crate::dto::{CompetitionLevel, Division};
use crate::error::GenericError;
use crate::holes::HoleCounts;
use crate::registration;
use chrono::NaiveDate;
use entity::user_competition_score_in_fantasy_tournament as user_score;
use entity::{competition, hole_result, known_player, player, player_round_score};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::Serialize;
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, GenericError>;

const SHOWN: usize = 20;

#[derive(Serialize, JsonSchema, Debug)]
pub struct Result_ {
    competition_id: i32,
    competition: String,
    level: CompetitionLevel,
    start_date: NaiveDate,
    /// After the last round that they played; 0 when they had none
    placement: i32,
    rounds: usize,
    throws: i32,
    holes: Option<HoleCounts>,
    /// What they gave someone in the tournament
    points: Option<i32>,
    points_to: Option<String>,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Profile {
    player: Named,
    division: Option<Division>,
    rating: Option<i32>,
    /// Who has the player in the tournament
    owner: Option<Named>,
    /// The next competition, and whether the player is registered, when that is known
    next: Option<String>,
    plays_next: Option<bool>,
    coming: Vec<registration::Coming>,
    /// In competitions that the app has followed, the latest first
    results: Vec<Result_>,
}

pub async fn show(db: &impl ConnectionTrait, tournament_id: i32, pdga_number: i32) -> Result<Profile> {
    crate::rules::find(db, tournament_id).await?;
    if player::Entity::find_by_id(pdga_number)
        .one(db)
        .await
        .map_err(db_error)?
        .is_none()
    {
        return Err(GenericError::Conflict("No such player"));
    }
    // As they were picked, or else would be
    let division = divisions::for_player(db, pdga_number, tournament_id)
        .await
        .ok()
        .and_then(|d| d.first().copied());
    let known = known_player::Entity::find()
        .filter(known_player::Column::PdgaNumber.eq(pdga_number))
        .order_by_desc(known_player::Column::UpdatedAt)
        .all(db)
        .await
        .map_err(db_error)?;
    let owner = owner_of(db, tournament_id, pdga_number).await?;
    let mut rounds: BTreeMap<i32, Vec<player_round_score::Model>> = BTreeMap::new();
    for r in player_round_score::Entity::find()
        .filter(player_round_score::Column::PdgaNumber.eq(pdga_number))
        .filter(crate::pause::shown(player_round_score::Column::CompetitionId))
        .all(db)
        .await
        .map_err(db_error)?
    {
        rounds.entry(r.competition_id).or_default().push(r);
    }
    let holes: BTreeMap<i32, HoleCounts> = hole_result::Entity::find()
        .filter(hole_result::Column::PdgaNumber.eq(pdga_number))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .filter_map(|h| Some((h.competition_id, serde_json::from_str(&h.counts).ok()?)))
        .collect();
    let points = user_score::Entity::find()
        .filter(user_score::Column::FantasyTournamentId.eq(tournament_id))
        .filter(user_score::Column::PdgaNumber.eq(pdga_number))
        .all(db)
        .await
        .map_err(db_error)?;
    let users = user_names(db, points.iter().map(|p| p.user).chain(owner)).await?;
    let mut competitions = competition::Entity::find()
        .filter(competition::Column::Id.is_in(rounds.keys().copied()))
        .all(db)
        .await
        .map_err(db_error)?;
    competitions.sort_by_key(|c| std::cmp::Reverse((c.start_date, c.id)));
    let results: Vec<Result_> = competitions
        .into_iter()
        .filter_map(|c| {
            let mut played: Vec<_> = rounds
                .remove(&c.id)?
                .into_iter()
                .filter(|r| r.throws > 0)
                .collect();
            played.sort_by_key(|r| r.round);
            let last = played.last()?;
            let point = points.iter().find(|p| p.competition_id == c.id);
            Some(Result_ {
                competition_id: c.id,
                competition: c.name.trim().to_owned(),
                level: c.level.into(),
                start_date: c.start_date,
                placement: last.placement,
                rounds: played.len(),
                throws: played.iter().map(|r| r.throws).sum(),
                holes: holes.get(&c.id).cloned(),
                points: point.map(|p| p.score),
                points_to: point.map(|p| named(&users, p.user).name),
            })
        })
        .take(SHOWN)
        .collect();
    let next = registration::for_next(db, tournament_id).await?;
    Ok(Profile {
        player: named(&player_names(db, [pdga_number]).await?, pdga_number),
        division: division.or_else(|| known.first().map(|k| k.division.clone().into())),
        rating: known.iter().find_map(|k| k.rating),
        owner: owner.map(|o| named(&users, o)),
        plays_next: next
            .as_ref()
            .filter(|n| n.known)
            .map(|n| division.is_some_and(|d| n.has(pdga_number, d))),
        next: next.map(|n| n.competition),
        coming: registration::coming(db, tournament_id, pdga_number).await?,
        results,
    })
}
