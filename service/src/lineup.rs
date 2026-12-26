//! Captains and jokers. A participant chooses them before a competition; when it
//! starts they are locked, and the scores are counted from what was locked.

use crate::admin::db_error;
use crate::error::GenericError;
use crate::rules::{self, Rules};
use crate::status::members;
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::{competition, fantasy_pick, lineup, lineup_plan};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::OnConflict;
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, GenericError>;

const TRIPLE: i32 = 300;

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joker {
    /// The captain's points are multiplied by three
    TripleCaptain,
    /// The players on the bench give points too
    BenchBoost,
}

impl Joker {
    fn name(self) -> &'static str {
        match self {
            Self::TripleCaptain => "TripleCaptain",
            Self::BenchBoost => "BenchBoost",
        }
    }

    fn read(name: Option<&str>) -> Option<Self> {
        [Self::TripleCaptain, Self::BenchBoost]
            .into_iter()
            .find(|j| Some(j.name()) == name)
    }

    fn allowed(self, rules: &Rules) -> u32 {
        match self {
            Self::TripleCaptain => rules.triple_captains,
            Self::BenchBoost => rules.bench_boosts,
        }
    }
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Lineup {
    rules: Rules,
    /// PDGA number
    captain: Option<i32>,
    joker: Option<Joker>,
    triple_captains_left: u32,
    bench_boosts_left: u32,
    /// The competition that it is locked for, while one is on
    locked_for: Option<String>,
}

#[derive(Deserialize, JsonSchema, Debug)]
pub struct Choice {
    pub captain: Option<i32>,
    pub joker: Option<Joker>,
}

/// How one participant's scores are to be counted in a competition.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Locked {
    pub captain: Option<i32>,
    pub joker: Option<Joker>,
}

impl Locked {
    pub fn multiplier(&self, player: i32, rules: &Rules) -> i32 {
        match rules.captain {
            Some(_) if self.captain == Some(player) && self.joker == Some(Joker::TripleCaptain) => TRIPLE,
            Some(percent) if self.captain == Some(player) => percent,
            _ => 100,
        }
    }

    pub fn bench_counts(&self) -> bool {
        self.joker == Some(Joker::BenchBoost)
    }
}

async fn left(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    user_id: i32,
    joker: Joker,
    rules: &Rules,
) -> Result<u32> {
    let used = lineup::Entity::find()
        .filter(lineup::Column::FantasyTournamentId.eq(tournament_id))
        .filter(lineup::Column::UserId.eq(user_id))
        .filter(lineup::Column::SeasonId.is_null())
        .filter(lineup::Column::Joker.eq(joker.name()))
        .count(db)
        .await
        .map_err(db_error)?;
    Ok(joker.allowed(rules).saturating_sub(used as u32))
}

async fn running(db: &impl ConnectionTrait, tournament_id: i32) -> Result<Option<competition::Model>> {
    Ok(
        crate::get_competitions_in_fantasy_tournament(db, tournament_id, false)
            .await?
            .into_iter()
            .find(|c| c.status == CompetitionStatus::Running),
    )
}

async fn has_player(db: &impl ConnectionTrait, tournament_id: i32, user: i32, player: i32) -> Result<bool> {
    let tournament_id = crate::whole::holder(db, tournament_id).await?.id;
    Ok(fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(tournament_id))
        .filter(fantasy_pick::Column::User.eq(user))
        .filter(fantasy_pick::Column::Player.eq(player))
        .one(db)
        .await
        .map_err(db_error)?
        .is_some())
}

/// Only for the participant: the others see it when the competition has started.
pub async fn show(db: &impl ConnectionTrait, tournament_id: i32, user_id: i32) -> Result<Lineup> {
    let rules = rules::show(db, tournament_id).await?;
    let plan = lineup_plan::Entity::find_by_id((tournament_id, user_id))
        .one(db)
        .await
        .map_err(db_error)?;
    let on = running(db, tournament_id).await?;
    let mut captain = plan.as_ref().and_then(|p| p.captain);
    let mut joker = Joker::read(plan.as_ref().and_then(|p| p.joker.as_deref()));
    if let Some(on) = &on {
        if let Some(locked) = lineup::Entity::find_by_id((tournament_id, on.id, user_id))
            .one(db)
            .await
            .map_err(db_error)?
        {
            captain = locked.captain;
            joker = Joker::read(locked.joker.as_deref());
        }
    }
    if let Some(c) = captain {
        // Someone who has left the roster since
        if on.is_none() && !has_player(db, tournament_id, user_id, c).await? {
            captain = None;
        }
    }
    Ok(Lineup {
        captain,
        joker,
        triple_captains_left: left(db, tournament_id, user_id, Joker::TripleCaptain, &rules).await?,
        bench_boosts_left: left(db, tournament_id, user_id, Joker::BenchBoost, &rules).await?,
        locked_for: on.map(|c| c.name.trim().to_owned()),
        rules,
    })
}

/// The joker that somebody has planned to play next.
pub(crate) async fn planned(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    user_id: i32,
) -> Result<Option<Joker>> {
    let plan = lineup_plan::Entity::find_by_id((tournament_id, user_id))
        .one(db)
        .await
        .map_err(db_error)?;
    Ok(Joker::read(plan.and_then(|p| p.joker).as_deref()))
}

pub async fn choose(db: &impl ConnectionTrait, tournament_id: i32, user_id: i32, new: Choice) -> Result<()> {
    let rules = rules::show(db, tournament_id).await?;
    if !members(db, tournament_id).await?.contains(&user_id) {
        return Err(GenericError::NotPermitted(
            "You do not take part in the tournament",
        ));
    }
    if running(db, tournament_id).await?.is_some() {
        return Err(GenericError::Conflict(
            "A competition is on. You can change it when it is over",
        ));
    }
    if let Some(captain) = new.captain {
        if rules.captain.is_none() {
            return Err(GenericError::Conflict("There are no captains in this tournament"));
        }
        if !has_player(db, tournament_id, user_id, captain).await? {
            return Err(GenericError::BadRequest("The captain must be in your roster"));
        }
    }
    if let Some(joker) = new.joker {
        if left(db, tournament_id, user_id, joker, &rules).await? == 0 {
            return Err(GenericError::Conflict("You have no such joker left"));
        }
        if joker == Joker::TripleCaptain && new.captain.is_none() {
            return Err(GenericError::BadRequest("Choose a captain first"));
        }
    }
    lineup_plan::Entity::insert(lineup_plan::ActiveModel {
        fantasy_tournament_id: Set(tournament_id),
        user_id: Set(user_id),
        captain: Set(new.captain),
        joker: Set(new.joker.map(|j| j.name().to_owned())),
    })
    .on_conflict(
        OnConflict::columns([
            lineup_plan::Column::FantasyTournamentId,
            lineup_plan::Column::UserId,
        ])
        .update_columns([lineup_plan::Column::Captain, lineup_plan::Column::Joker])
        .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    Ok(())
}

/// What everyone has in a competition, by user. Locks it the first time, unless
/// the competition was over before there were any captains.
pub(crate) async fn lock(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    competition_id: i32,
    rules: &Rules,
) -> Result<HashMap<i32, Locked>> {
    let mut locked: HashMap<i32, Locked> = lineup::Entity::find()
        .filter(lineup::Column::FantasyTournamentId.eq(tournament_id))
        .filter(lineup::Column::CompetitionId.eq(competition_id))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|l| {
            let joker = Joker::read(l.joker.as_deref());
            (
                l.user_id,
                Locked {
                    captain: l.captain,
                    joker,
                },
            )
        })
        .collect();
    let over = competition::Entity::find_by_id(competition_id)
        .one(db)
        .await
        .map_err(db_error)?
        .map_or(true, |c| c.status == CompetitionStatus::Finished);
    if over || !locked.is_empty() {
        return Ok(locked);
    }
    let plans = lineup_plan::Entity::find()
        .filter(lineup_plan::Column::FantasyTournamentId.eq(tournament_id))
        .all(db)
        .await
        .map_err(db_error)?;
    let holder = crate::whole::holder(db, tournament_id).await?.id;
    let picks: HashSet<(i32, i32)> = fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(holder))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|p| (p.user, p.player))
        .collect();
    let mut rows = Vec::new();
    for user in members(db, tournament_id).await? {
        let plan = plans.iter().find(|p| p.user_id == user);
        let captain = plan
            .and_then(|p| p.captain)
            .filter(|c| rules.captain.is_some() && picks.contains(&(user, *c)));
        let mut joker = Joker::read(plan.and_then(|p| p.joker.as_deref()));
        // The rules, or the roster, may have changed since it was chosen
        if let Some(j) = joker {
            if left(db, tournament_id, user, j, rules).await? == 0
                || (j == Joker::TripleCaptain && captain.is_none())
            {
                joker = None;
            }
        }
        locked.insert(user, Locked { captain, joker });
        rows.push(lineup::ActiveModel {
            fantasy_tournament_id: Set(tournament_id),
            competition_id: Set(competition_id),
            user_id: Set(user),
            captain: Set(captain),
            joker: Set(joker.map(|j| j.name().to_owned())),
            season_id: Set(None),
        });
    }
    if !rows.is_empty() {
        lineup::Entity::insert_many(rows)
            .exec_without_returning(db)
            .await
            .map_err(db_error)?;
    }
    // The captain stays until another is chosen, but a joker is played once
    lineup_plan::Entity::update_many()
        .col_expr(
            lineup_plan::Column::Joker,
            sea_orm::sea_query::Expr::value(Option::<String>::None),
        )
        .filter(lineup_plan::Column::FantasyTournamentId.eq(tournament_id))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(locked)
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Played {
    user_id: i32,
    captain: Option<i32>,
    joker: Option<Joker>,
}

impl Played {
    pub(crate) fn is_captain(&self, user: i32, player: i32) -> bool {
        self.user_id == user && self.captain == Some(player)
    }
}

/// The captains and jokers of a competition that has started.
pub async fn played(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    competition_id: i32,
) -> Result<Vec<Played>> {
    Ok(lineup::Entity::find()
        .filter(lineup::Column::FantasyTournamentId.eq(tournament_id))
        .filter(lineup::Column::CompetitionId.eq(competition_id))
        .order_by_asc(lineup::Column::UserId)
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|l| Played {
            user_id: l.user_id,
            captain: l.captain,
            joker: Joker::read(l.joker.as_deref()),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiplies() {
        let rules = Rules {
            captain: Some(200),
            ..Default::default()
        };
        let mut l = Locked {
            captain: Some(5),
            joker: None,
        };
        assert_eq!((l.multiplier(5, &rules), l.multiplier(6, &rules)), (200, 100));
        l.joker = Some(Joker::TripleCaptain);
        assert_eq!(l.multiplier(5, &rules), 300);
        assert_eq!(l.multiplier(5, &Rules::default()), 100);
        assert!(!l.bench_counts());
    }
}
