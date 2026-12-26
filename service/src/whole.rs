//! One roster for a main tournament and all of its sub-tournaments, when the
//! owner has chosen that. The picks are then in the main tournament only, in
//! order of priority. In every competition the first ones who play there count,
//! up to a number for each division that the tournament of the competition has.
//! The others are the bench.

use crate::admin::db_error;
use crate::dto::Division;
use crate::error::GenericError;
use crate::{get_competitions_in_fantasy_tournament, parts, rules};
use entity::{
    competition, competition_in_fantasy_tournament, fantasy_pick, fantasy_tournament,
    fantasy_tournament_division,
};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, GenericError>;

/// How many from a division that count in a competition.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct Places {
    pub division: Division,
    pub count: i32,
}

/// A main tournament or a sub-tournament, with its own competitions.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct Group {
    pub tournament_id: i32,
    pub name: String,
    pub places: Vec<Places>,
}

/// The tournament that has the picks: the main one when it has the whole roster.
pub(crate) async fn holder(db: &impl ConnectionTrait, id: i32) -> Result<fantasy_tournament::Model> {
    let t = rules::find(db, id).await?;
    if let Some(parent) = t.parent_id {
        let main = rules::find(db, parent).await?;
        if main.whole_roster {
            return Ok(main);
        }
    }
    Ok(t)
}

/// Whether the roster of this sub-tournament is in the main one.
pub(crate) async fn is_elsewhere(db: &impl ConnectionTrait, id: i32) -> Result<bool> {
    Ok(holder(db, id).await?.id != id)
}

pub(crate) async fn require_own(db: &impl ConnectionTrait, id: i32) -> Result<()> {
    if is_elsewhere(db, id).await? {
        return Err(GenericError::Conflict(
            "There is one roster for all competitions. Go to the main tournament",
        ));
    }
    Ok(())
}

/// Those whose competitions the picks of this tournament are for.
pub(crate) async fn ids(db: &impl ConnectionTrait, id: i32) -> Result<Vec<i32>> {
    let mut all = vec![id];
    if rules::find(db, id).await?.whole_roster {
        all.extend(parts::subs_of(db, id).await?.iter().map(|t| t.id));
    }
    Ok(all)
}

/// This season's competitions that the tournament's roster is for, wherever
/// the roster is.
pub(crate) async fn competitions(db: &impl ConnectionTrait, id: i32) -> Result<Vec<competition::Model>> {
    let holder = holder(db, id).await?.id;
    let (mut all, mut seen) = (Vec::new(), HashSet::new());
    for t in ids(db, holder).await? {
        for c in get_competitions_in_fantasy_tournament(db, t, false).await? {
            if seen.insert(c.id) {
                all.push(c);
            }
        }
    }
    Ok(all)
}

async fn places(db: &impl ConnectionTrait, t: &fantasy_tournament::Model) -> Result<Vec<Places>> {
    let mut all: Vec<Places> = fantasy_tournament_division::Entity::find()
        .filter(fantasy_tournament_division::Column::FantasyTournamentId.eq(t.id))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|d| Places {
            count: d.playing.unwrap_or((t.max_picks_per_user - t.bench_size).max(1)),
            division: d.division.into(),
        })
        .collect();
    all.sort_by_key(|p| p.division);
    Ok(all)
}

/// The main tournament and its parts, whether or not they have one roster.
pub(crate) async fn groups(
    db: &impl ConnectionTrait,
    main: &fantasy_tournament::Model,
) -> Result<Vec<Group>> {
    let mut all = Vec::new();
    for t in std::iter::once(main.clone()).chain(parts::subs_of(db, main.id).await?) {
        all.push(Group {
            places: places(db, &t).await?,
            tournament_id: t.id,
            name: t.name,
        });
    }
    Ok(all)
}

/// How many count from each division in the tournament's own competitions. None
/// when slots and a bench decide it.
pub(crate) async fn limits(db: &impl ConnectionTrait, id: i32) -> Result<Option<HashMap<Division, i32>>> {
    if !holder(db, id).await?.whole_roster {
        return Ok(None);
    }
    let places = places(db, &rules::find(db, id).await?).await?;
    Ok(Some(places.into_iter().map(|p| (p.division, p.count)).collect()))
}

/// The same for one competition of the roster in tournament `id`.
pub(crate) async fn limits_in(
    db: &impl ConnectionTrait,
    id: i32,
    competition: i32,
) -> Result<Option<HashMap<Division, i32>>> {
    let with: Vec<i32> = competition_in_fantasy_tournament::Entity::find()
        .filter(competition_in_fantasy_tournament::Column::FantasyTournamentId.is_in(ids(db, id).await?))
        .filter(competition_in_fantasy_tournament::Column::CompetitionId.eq(competition))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|c| c.fantasy_tournament_id)
        .collect();
    let mut most: Option<HashMap<Division, i32>> = None;
    for t in with {
        for (division, count) in limits(db, t).await?.into_iter().flatten() {
            let old = most.get_or_insert_with(HashMap::new).entry(division).or_default();
            *old = count.max(*old);
        }
    }
    Ok(most)
}

/// The picks that count, of one participant's who play in a competition.
pub(crate) fn counting(playing: &[fantasy_pick::Model], limits: &HashMap<Division, i32>) -> HashSet<i32> {
    let mut order: Vec<(i32, i32, Division)> = playing
        .iter()
        .map(|p| (p.pick_number, p.id, p.division.clone().into()))
        .collect();
    order.sort_unstable();
    let mut left = limits.clone();
    let mut chosen = HashSet::new();
    for (_, id, division) in order {
        if let Some(n) = left.get_mut(&division).filter(|n| **n > 0) {
            *n -= 1;
            chosen.insert(id);
        }
    }
    chosen
}

/// The picks that count when the best do, of those who are compared with each
/// other: `best` in all, or as many from each division as `limits` says.
pub(crate) fn best(
    scored: &[(&fantasy_pick::Model, i32)],
    limits: Option<&HashMap<Division, i32>>,
    best: i32,
) -> HashSet<i32> {
    let mut order: Vec<_> = scored.iter().collect();
    order.sort_by_key(|(p, score)| (-score, p.pick_number, p.id));
    let Some(limits) = limits else {
        return order
            .iter()
            .take(best.max(0) as usize)
            .map(|(p, _)| p.id)
            .collect();
    };
    let mut left = limits.clone();
    order
        .into_iter()
        .filter(|(p, _)| {
            let free = left.get_mut(&p.division.clone().into()).filter(|n| **n > 0);
            free.map(|n| *n -= 1).is_some()
        })
        .map(|(p, _)| p.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_who_play_count() {
        let pick = |slot, division: Division| fantasy_pick::Model {
            id: slot * 10,
            user: 1,
            pick_number: slot,
            player: slot,
            fantasy_tournament_id: 1,
            division: division.into(),
            benched: false,
        };
        use Division::*;
        // Number 2 does not play, and they come in any order
        let playing = [
            pick(5, MPO),
            pick(1, MPO),
            pick(3, FPO),
            pick(4, MPO),
            pick(6, MP40),
        ];
        let sorted = |limits: &[(Division, i32)]| {
            let mut c: Vec<i32> = counting(&playing, &limits.iter().copied().collect())
                .into_iter()
                .collect();
            c.sort_unstable();
            c
        };
        assert_eq!(sorted(&[(MPO, 2), (FPO, 2)]), [10, 30, 40]);
        assert_eq!(sorted(&[(MPO, 1), (FPO, 0)]), [10]);
        assert_eq!(sorted(&[(MPO, 9), (FPO, 9), (MP40, 1)]).len(), 5);

        let points = [3, 0, 9, 7, 7];
        let scored: Vec<_> = playing.iter().zip(points).collect();
        assert_eq!(best(&scored, None, 2), HashSet::from([30, 40]));
        let one_each = HashMap::from([(MPO, 1), (FPO, 1)]);
        assert_eq!(best(&scored, Some(&one_each), 0), HashSet::from([40, 30]));
    }
}
