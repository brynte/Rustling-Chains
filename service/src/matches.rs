//! Two participants meet in each competition. A win gives a win, and with the
//! median also being in the better half does.

use crate::admin::db_error;
use crate::deals::{named, user_names, Named};
use crate::error::GenericError;
use crate::pause;
use crate::rules;
use crate::status::members;
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::user_competition_score_in_fantasy_tournament as user_score;
use entity::{competition, match_pair};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use serde::Serialize;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

type Result<T> = std::result::Result<T, GenericError>;

#[derive(Serialize, JsonSchema, Debug)]
struct Side {
    user: Named,
    /// None before the competition has started
    score: Option<i32>,
}

#[derive(Serialize, JsonSchema, Debug)]
struct Round {
    competition_id: i32,
    competition: String,
    started: bool,
    over: bool,
    /// The better half has more than this
    median: Option<f32>,
    /// One side is alone when the number is odd
    matches: Vec<Vec<Side>>,
}

#[derive(Serialize, JsonSchema, Debug, Clone, PartialEq)]
struct Row {
    user: Named,
    wins: u32,
    draws: u32,
    losses: u32,
    /// In the competitions that count
    score: i32,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Matches {
    on: bool,
    median: bool,
    table: Vec<Row>,
    /// In order, with the next one if there is any
    rounds: Vec<Round>,
}

/// Everyone meets everyone before any two meet again.
fn pairs(users: &[i32], round: usize) -> Vec<(i32, Option<i32>)> {
    let mut all: Vec<Option<i32>> = users.iter().copied().map(Some).collect();
    if all.len() % 2 == 1 {
        all.push(None);
    }
    let n = all.len();
    if n < 2 {
        return Vec::new();
    }
    // The first stays, and the others go around
    all[1..].rotate_right(round % (n - 1));
    (0..n / 2)
        .filter_map(|i| match (all[i], all[n - 1 - i]) {
            (Some(a), b) => Some((a, b)),
            (None, Some(b)) => Some((b, None)),
            (None, None) => None,
        })
        .collect()
}

async fn saved(db: &impl ConnectionTrait, id: i32) -> Result<Vec<match_pair::Model>> {
    match_pair::Entity::find()
        .filter(match_pair::Column::FantasyTournamentId.eq(id))
        .all(db)
        .await
        .map_err(db_error)
}

/// When a competition starts: decides who meets, once.
pub(crate) async fn pair(db: &impl ConnectionTrait, id: i32, competition: i32) -> Result<()> {
    if rules::show(db, id).await?.matches.is_none() {
        return Ok(());
    }
    let model = competition::Entity::find_by_id(competition)
        .one(db)
        .await
        .map_err(db_error)?;
    if model.map_or(true, |c| c.status == CompetitionStatus::Finished) {
        // It was over before there were any matches
        return Ok(());
    }
    let saved = saved(db, id).await?;
    if saved.iter().any(|p| p.competition_id == competition) {
        return Ok(());
    }
    let mut users = members(db, id).await?;
    users.sort_unstable();
    let round = round_after(db, id, &saved).await?;
    let mut rows = Vec::new();
    for (a, b) in pairs(&users, round) {
        rows.push((a, b));
        rows.extend(b.map(|b| (b, Some(a))));
    }
    if !rows.is_empty() {
        match_pair::Entity::insert_many(rows.into_iter().map(|(user, opponent)| match_pair::ActiveModel {
            fantasy_tournament_id: Set(id),
            competition_id: Set(competition),
            user_id: Set(user),
            opponent: Set(opponent),
        }))
        .exec_without_returning(db)
        .await
        .map_err(db_error)?;
    }
    Ok(())
}

/// How many there have been this season.
async fn round_after(db: &impl ConnectionTrait, id: i32, saved: &[match_pair::Model]) -> Result<usize> {
    let season = crate::get_competitions_in_fantasy_tournament(db, id, false).await?;
    let paired: HashSet<i32> = saved.iter().map(|p| p.competition_id).collect();
    Ok(season.iter().filter(|c| paired.contains(&c.id)).count())
}

fn median(scores: &[i32]) -> Option<f32> {
    let mut all = scores.to_vec();
    all.sort_unstable();
    let n = all.len();
    if n < 3 {
        return None;
    }
    Some((all[(n - 1) / 2] + all[n / 2]) as f32 / 2.0)
}

fn count(row: &mut Row, result: Ordering) {
    match result {
        Ordering::Greater => row.wins += 1,
        Ordering::Equal => row.draws += 1,
        Ordering::Less => row.losses += 1,
    }
}

pub async fn show(db: &impl ConnectionTrait, id: i32) -> Result<Matches> {
    let Some(rules) = rules::show(db, id).await?.matches else {
        return Ok(Matches {
            on: false,
            median: false,
            table: Vec::new(),
            rounds: Vec::new(),
        });
    };
    let saved = saved(db, id).await?;
    let mut season = crate::get_competitions_in_fantasy_tournament(db, id, false).await?;
    season.sort_by_key(|c| (c.start_date, c.id));
    let mut scores: HashMap<(i32, i32), i32> = HashMap::new();
    for s in user_score::Entity::find()
        .filter(user_score::Column::FantasyTournamentId.eq(id))
        .all(db)
        .await
        .map_err(db_error)?
    {
        *scores.entry((s.competition_id, s.user)).or_default() += s.score;
    }
    let mut now = members(db, id).await?;
    now.sort_unstable();
    let names = user_names(db, now.iter().copied().chain(saved.iter().map(|p| p.user_id))).await?;
    let empty = |user: i32| Row {
        user: named(&names, user),
        wins: 0,
        draws: 0,
        losses: 0,
        score: 0,
    };
    let mut table: BTreeMap<i32, Row> = now.iter().map(|u| (*u, empty(*u))).collect();
    let mut rounds = Vec::new();
    let mut next_shown = false;
    for c in season {
        let mut of_this: Vec<(i32, Option<i32>)> = saved
            .iter()
            .filter(|p| p.competition_id == c.id)
            .map(|p| (p.user_id, p.opponent))
            .collect();
        let started = !of_this.is_empty();
        if !started {
            // As it will be if nobody comes or goes
            if c.status != CompetitionStatus::NotStarted || next_shown {
                continue;
            }
            next_shown = true;
            of_this = pairs(&now, rounds.len());
        }
        let hidden = pause::is_hidden(c.id);
        let over = c.status == CompetitionStatus::Finished && !hidden;
        let score = |u: i32| scores.get(&(c.id, u)).copied().unwrap_or(0);
        let everyone: Vec<i32> = of_this.iter().map(|(u, _)| score(*u)).collect();
        let median = median(&everyone).filter(|_| rules.median && started && !hidden);
        if over {
            for (user, opponent) in &of_this {
                let row = table.entry(*user).or_insert_with(|| empty(*user));
                let own = score(*user);
                row.score += own;
                if let Some(o) = opponent {
                    count(row, own.cmp(&score(*o)));
                }
                if let Some(m) = median {
                    count(row, (own as f32).total_cmp(&m));
                }
            }
        }
        let side = |user: i32| Side {
            user: named(&names, user),
            score: (started && !hidden).then(|| score(user)),
        };
        rounds.push(Round {
            competition_id: c.id,
            competition: c.name.trim().to_owned(),
            started,
            over,
            median,
            matches: of_this
                .iter()
                // Each pair is saved for both of them
                .filter(|(a, b)| !started || b.map_or(true, |b| *a < b))
                .map(|(a, b)| std::iter::once(*a).chain(*b).map(side).collect())
                .collect(),
        });
    }
    let mut table: Vec<Row> = table.into_values().collect();
    table.sort_by_key(|r| {
        let points = 2 * r.wins + r.draws;
        (std::cmp::Reverse((points, r.score)), r.user.name.to_lowercase())
    });
    Ok(Matches {
        on: true,
        median: rules.median,
        table,
        rounds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_meets_everyone() {
        for n in [2, 3, 4, 5, 8] {
            let users: Vec<i32> = (1..=n).collect();
            let rounds = if n % 2 == 0 { n - 1 } else { n } as usize;
            let mut met = HashSet::new();
            for round in 0..rounds {
                let pairs = pairs(&users, round);
                let mut seen: Vec<i32> = pairs.iter().flat_map(|(a, b)| [Some(*a), *b]).flatten().collect();
                seen.sort_unstable();
                assert_eq!(seen, users);
                for (a, b) in pairs {
                    if let Some(b) = b {
                        assert!(met.insert((a.min(b), a.max(b))));
                    }
                }
            }
            assert_eq!(met.len() as i32, n * (n - 1) / 2);
        }
        assert!(pairs(&[], 0).is_empty());
    }

    #[test]
    fn the_median() {
        assert_eq!(median(&[5, 1, 9, 3]), Some(4.0));
        assert_eq!(median(&[5, 1, 9]), Some(5.0));
        assert_eq!(median(&[5, 1]), None);
    }
}
