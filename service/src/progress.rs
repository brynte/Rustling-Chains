//! Where the points of a season come from: every competition, participant and
//! disc golfer. The charts are drawn from it.

use crate::admin::db_error;
use crate::deals::{player_names, Named};
use crate::error::GenericError;
use crate::{parts, rules};
use chrono::NaiveDate;
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::user_competition_score_in_fantasy_tournament as user_score;
use entity::{competition, competition_in_fantasy_tournament as connection};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, GenericError>;

#[derive(Serialize, JsonSchema, Debug)]
struct Part {
    id: i32,
    name: String,
    /// What its points are worth in the total, in percent
    weight: u32,
}

#[derive(Serialize, JsonSchema, Debug)]
struct Played {
    id: i32,
    name: String,
    start_date: NaiveDate,
    over: bool,
}

#[derive(Serialize, JsonSchema, Debug)]
struct Point {
    tournament_id: i32,
    competition_id: i32,
    user_id: i32,
    /// None for points from tips
    pdga_number: Option<i32>,
    points: i32,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Progress {
    /// The main tournament first
    parts: Vec<Part>,
    /// Those of this season that have begun, the earliest first
    competitions: Vec<Played>,
    participants: Vec<Named>,
    /// The disc golfers that have given points
    players: Vec<Named>,
    points: Vec<Point>,
}

/// The same whichever of the parts is asked about.
pub async fn show(db: &impl ConnectionTrait, id: i32) -> Result<Progress> {
    let mut main = rules::find(db, id).await?;
    if let Some(parent) = main.parent_id {
        main = rules::find(db, parent).await?;
    }
    let subs = parts::subs_of(db, main.id).await?;
    let mut all_parts = Vec::new();
    let mut competitions = BTreeMap::new();
    let mut participants = BTreeMap::new();
    let mut points = Vec::new();
    for t in std::iter::once(main).chain(subs) {
        let begun = connection::Entity::find()
            .filter(connection::Column::FantasyTournamentId.eq(t.id))
            .filter(connection::Column::SeasonId.is_null())
            .find_also_related(competition::Entity)
            .all(db)
            .await
            .map_err(db_error)?;
        let mut here = BTreeSet::new();
        for c in begun.into_iter().filter_map(|(_, c)| c) {
            if c.status == CompetitionStatus::NotStarted || crate::pause::is_hidden(c.id) {
                continue;
            }
            here.insert(c.id);
            competitions.insert(
                (c.start_date, c.id),
                Played {
                    id: c.id,
                    name: c.name.trim().to_owned(),
                    start_date: c.start_date,
                    over: c.status == CompetitionStatus::Finished,
                },
            );
        }
        let mut members = BTreeSet::new();
        for u in crate::status::everyone(db, t.id).await? {
            members.insert(u);
        }
        for (id, name) in crate::deals::user_names(db, members.iter().copied()).await? {
            participants.insert(id, Named { id, name });
        }
        let scores = user_score::Entity::find()
            .filter(user_score::Column::FantasyTournamentId.eq(t.id))
            .all(db)
            .await
            .map_err(db_error)?;
        let tips = crate::sides::in_standings(db, t.id).await?;
        let scores = scores
            .into_iter()
            .map(|s| (s.competition_id, s.user, Some(s.pdga_number), s.score))
            .chain(
                tips.into_iter()
                    .map(|s| (s.competition_id, s.user_id, None, s.score)),
            );
        points.extend(
            scores
                .filter(|(c, u, ..)| here.contains(c) && members.contains(u))
                .map(|(competition_id, user_id, pdga_number, points)| Point {
                    tournament_id: t.id,
                    competition_id,
                    user_id,
                    pdga_number,
                    points,
                }),
        );
        all_parts.push(Part {
            id: t.id,
            weight: rules::of(&t).weight.unwrap_or(100),
            name: t.name,
        });
    }
    let players: BTreeSet<i32> = points.iter().filter_map(|p| p.pdga_number).collect();
    let mut players: Vec<Named> = player_names(db, players)
        .await?
        .into_iter()
        .map(|(id, name)| Named { id, name })
        .collect();
    players.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Progress {
        parts: all_parts,
        competitions: competitions.into_values().collect(),
        participants: participants.into_values().collect(),
        players,
        points,
    })
}
