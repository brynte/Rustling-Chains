//! The last in each competition is out, and their players are free for the others.

use crate::admin::{begin, commit, db_error};
use crate::deals::{named, user_names, Named};
use crate::error::GenericError;
use crate::notify::{tell, News};
use crate::rules;
use crate::status::{everyone, full_name, members};
use chrono::{DateTime, FixedOffset, Utc};
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::user_competition_score_in_fantasy_tournament as user_score;
use entity::{elimination, fantasy_pick, fantasy_tournament};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
use serde::Serialize;
use std::collections::HashMap;

type Result<T> = std::result::Result<T, GenericError>;

#[derive(Serialize, JsonSchema, Debug)]
struct Out {
    user: Named,
    competition: String,
    at: DateTime<FixedOffset>,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Guillotine {
    on: bool,
    left: Vec<Named>,
    /// The latest first
    out: Vec<Out>,
}

pub(crate) async fn out(db: &impl ConnectionTrait, id: i32) -> Result<Vec<elimination::Model>> {
    elimination::Entity::find()
        .filter(elimination::Column::FantasyTournamentId.eq(id))
        .filter(crate::pause::shown(elimination::Column::CompetitionId))
        .order_by_desc(elimination::Column::At)
        .all(db)
        .await
        .map_err(db_error)
}

pub async fn show(db: &impl ConnectionTrait, id: i32) -> Result<Guillotine> {
    let out = out(db, id).await?;
    let names = user_names(
        db,
        everyone(db, id)
            .await?
            .into_iter()
            .chain(out.iter().map(|o| o.user_id)),
    )
    .await?;
    let competitions: HashMap<i32, String> = crate::get_competitions_in_fantasy_tournament(db, id, true)
        .await?
        .into_iter()
        .map(|c| (c.id, c.name.trim().to_owned()))
        .collect();
    Ok(Guillotine {
        on: rules::show(db, id).await?.guillotine,
        left: members(db, id)
            .await?
            .into_iter()
            .map(|u| named(&names, u))
            .collect(),
        out: out
            .into_iter()
            .map(|o| Out {
                user: named(&names, o.user_id),
                competition: competitions.get(&o.competition_id).cloned().unwrap_or_default(),
                at: o.at,
            })
            .collect(),
    })
}

/// The lowest in the competition, and among equals the lowest in the season. The
/// one who joined last is out if that is equal too.
fn last(users: &[i32], here: &HashMap<i32, i32>, season: &HashMap<i32, i32>) -> Option<i32> {
    let of = |all: &HashMap<i32, i32>, u: i32| all.get(&u).copied().unwrap_or(0);
    users
        .iter()
        .copied()
        .min_by_key(|u| (of(here, *u), of(season, *u), std::cmp::Reverse(*u)))
}

/// Called every minute.
pub(crate) async fn look_at(db: &DatabaseConnection, t: &fantasy_tournament::Model) -> Result<()> {
    if !rules::of(t).guillotine || crate::whole::is_elsewhere(db, t.id).await? {
        return Ok(());
    }
    let Some(since) = t.guillotine_since else {
        return Ok(());
    };
    let mut season = crate::get_competitions_in_fantasy_tournament(db, t.id, false).await?;
    season.sort_by_key(|c| (c.ended_at, c.id));
    let done: Vec<i32> = out(db, t.id).await?.iter().map(|o| o.competition_id).collect();
    let next = season.iter().find(|c| {
        c.status == CompetitionStatus::Finished
            && c.ended_at.is_some_and(|e| e > since)
            && !done.contains(&c.id)
    });
    let Some(c) = next else {
        return Ok(());
    };
    let users = members(db, t.id).await?;
    if users.len() < 2 {
        // Somebody has won
        return Ok(());
    }
    let ids: Vec<i32> = season.iter().map(|c| c.id).collect();
    let (mut here, mut all) = (HashMap::new(), HashMap::new());
    for s in user_score::Entity::find()
        .filter(user_score::Column::FantasyTournamentId.eq(t.id))
        .filter(user_score::Column::CompetitionId.is_in(ids))
        .all(db)
        .await
        .map_err(db_error)?
    {
        *all.entry(s.user).or_default() += s.score;
        if s.competition_id == c.id {
            *here.entry(s.user).or_default() += s.score;
        }
    }
    // Nobody had a roster
    if here.is_empty() {
        return Ok(());
    }
    let Some(user) = last(&users, &here, &all) else {
        return Ok(());
    };
    let txn = begin(db).await?;
    elimination::Entity::insert(elimination::ActiveModel {
        fantasy_tournament_id: Set(t.id),
        user_id: Set(user),
        competition_id: Set(c.id),
        at: Set(Utc::now().fixed_offset()),
    })
    .exec_without_returning(&txn)
    .await
    .map_err(db_error)?;
    fantasy_pick::Entity::delete_many()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(t.id))
        .filter(fantasy_pick::Column::User.eq(user))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    let names = user_names(&txn, users.clone()).await?;
    let (name, who) = (full_name(&txn, t).await?, named(&names, user).name);
    let winner = users.iter().find(|u| **u != user).filter(|_| users.len() == 2);
    for &u in &users {
        let title = match (u == user, winner) {
            (true, _) => format!("You are out of {name}"),
            (_, Some(w)) if *w == u => format!("You have won {name}"),
            _ => format!("{who} is out of {name}"),
        };
        let news = News {
            key: format!("out:{}:{}", t.id, c.id),
            title,
            body: format!(
                "{who} had the fewest points in {}. Their players are free now.",
                c.name.trim()
            ),
        };
        tell(&txn, u, t.id, news, false).await?;
    }
    commit(txn).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_last() {
        let here = HashMap::from([(1, 5), (2, 9), (3, 5)]);
        let season = HashMap::from([(1, 50), (2, 9), (3, 40)]);
        assert_eq!(last(&[1, 2, 3], &here, &season), Some(3));
        assert_eq!(last(&[1, 2], &here, &season), Some(1));
        // Without any points at all
        assert_eq!(last(&[1, 4], &here, &season), Some(4));
        assert_eq!(last(&[7, 8], &here, &season), Some(8));
        assert_eq!(last(&[], &here, &season), None);
    }
}
