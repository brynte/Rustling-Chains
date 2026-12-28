//! What happened in a competition that is over: the report that everyone gets.

use crate::admin::db_error;
use crate::deals::{named, player_names, user_names, Named};
use crate::error::GenericError;
use crate::lineup;
use crate::notify::{tell, News};
use crate::status::{full_name, members};
use chrono::{Duration, Utc};
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::user_competition_score_in_fantasy_tournament as user_score;
use entity::{bench_score, competition, competition_in_fantasy_tournament, fantasy_tournament, user};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use serde::Serialize;
use std::collections::HashMap;

type Result<T> = std::result::Result<T, GenericError>;

/// Older ones are not news, as when a competition was added afterwards.
const NEWS_DAYS: i64 = 2;

#[derive(Serialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct Line {
    user: Named,
    score: i32,
    /// In the standings of the season after the competition
    total: i32,
    rank: usize,
    /// How many places they went up, or down when negative
    climb: i32,
}

#[derive(Serialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct Star {
    user: Named,
    player: Named,
    score: i32,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Report {
    competition: String,
    /// Best first
    lines: Vec<Line>,
    /// The player who gave the most, and who gave the most for each
    best_pick: Option<Star>,
    /// The points that were left on the bench
    best_on_bench: Option<Star>,
    best_captain: Option<Star>,
    biggest_climb: Option<Line>,
}

/// Equal scores share a rank.
fn ranks(totals: &HashMap<i32, i32>) -> HashMap<i32, usize> {
    totals
        .iter()
        .map(|(user, score)| (*user, 1 + totals.values().filter(|s| *s > score).count()))
        .collect()
}

pub async fn show(db: &impl ConnectionTrait, tournament_id: i32, competition_id: i32) -> Result<Report> {
    if crate::pause::is_hidden(competition_id) {
        return Err(GenericError::Conflict("You have paused the results of that week"));
    }
    let missing = GenericError::Conflict("There is no report for that competition");
    let links = competition_in_fantasy_tournament::Entity::find()
        .filter(competition_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
        .all(db)
        .await
        .map_err(db_error)?;
    let Some(link) = links.iter().find(|l| l.competition_id == competition_id) else {
        return Err(missing);
    };
    let same_season: Vec<i32> = links
        .iter()
        .filter(|l| l.season_id == link.season_id)
        .map(|l| l.competition_id)
        .collect();
    let competitions = competition::Entity::find()
        .filter(competition::Column::Id.is_in(same_season))
        .all(db)
        .await
        .map_err(db_error)?;
    let this = competitions
        .iter()
        .find(|c| c.id == competition_id && c.status == CompetitionStatus::Finished)
        .ok_or(missing)?;
    let when = |c: &competition::Model| (c.start_date, c.id);
    let earlier: Vec<i32> = competitions
        .iter()
        .filter(|c| when(c) < when(this))
        .map(|c| c.id)
        .collect();
    let scores = user_score::Entity::find()
        .filter(user_score::Column::FantasyTournamentId.eq(tournament_id))
        .all(db)
        .await
        .map_err(db_error)?;
    let mine: Vec<&user_score::Model> = scores
        .iter()
        .filter(|s| s.competition_id == competition_id)
        .collect();
    let bench = bench_score::Entity::find()
        .filter(bench_score::Column::FantasyTournamentId.eq(tournament_id))
        .filter(bench_score::Column::CompetitionId.eq(competition_id))
        .all(db)
        .await
        .map_err(db_error)?;

    let mut everyone = members(db, tournament_id).await?;
    everyone.extend(mine.iter().map(|s| s.user));
    everyone.sort_unstable();
    everyone.dedup();
    let mut before: HashMap<i32, i32> = everyone.iter().map(|u| (*u, 0)).collect();
    let mut gained = before.clone();
    for s in &scores {
        if earlier.contains(&s.competition_id) {
            if let Some(b) = before.get_mut(&s.user) {
                *b += s.score;
            }
        } else if s.competition_id == competition_id {
            *gained.entry(s.user).or_default() += s.score;
        }
    }
    let after: HashMap<i32, i32> = before.iter().map(|(u, b)| (*u, b + gained[u])).collect();
    let (ranks_before, ranks_after) = (ranks(&before), ranks(&after));

    let users = user_names(db, everyone.iter().copied()).await?;
    let players = player_names(
        db,
        mine.iter()
            .map(|s| s.pdga_number)
            .chain(bench.iter().map(|b| b.pdga_number)),
    )
    .await?;
    let mut lines: Vec<Line> = everyone
        .iter()
        .map(|u| Line {
            user: named(&users, *u),
            score: gained[u],
            total: after[u],
            rank: ranks_after[u],
            // The first competition has nothing to climb from
            climb: if earlier.is_empty() {
                0
            } else {
                ranks_before[u] as i32 - ranks_after[u] as i32
            },
        })
        .collect();
    lines.sort_by_key(|l| (-l.score, l.rank, l.user.name.to_lowercase()));
    let star = |user, player, score| Star {
        user: named(&users, user),
        player: named(&players, player),
        score,
    };
    let captains = lineup::played(db, tournament_id, competition_id).await?;
    let best = |of: &mut dyn Iterator<Item = (i32, i32, i32)>| {
        of.filter(|(_, _, score)| *score > 0)
            .max_by_key(|(user, player, score)| (*score, -user, -player))
            .map(|(user, player, score)| star(user, player, score))
    };
    Ok(Report {
        competition: this.name.trim().to_owned(),
        best_pick: best(&mut mine.iter().map(|s| (s.user, s.pdga_number, s.score))),
        best_on_bench: best(&mut bench.iter().map(|b| (b.user_id, b.pdga_number, b.score))),
        best_captain: best(
            &mut mine
                .iter()
                .filter(|s| captains.iter().any(|c| c.is_captain(s.user, s.pdga_number)))
                .map(|s| (s.user, s.pdga_number, s.score)),
        ),
        biggest_climb: lines
            .iter()
            .filter(|l| l.climb > 0)
            .max_by_key(|l| l.climb)
            .cloned(),
        lines,
    })
}

fn summary(r: &Report, me: i32) -> String {
    let mut text = Vec::new();
    if let Some(best) = r.lines.first().filter(|l| l.score > 0) {
        text.push(format!("{} won it with {} points.", best.user.name, best.score));
    }
    if let Some(l) = r.lines.iter().find(|l| l.user.id == me) {
        text.push(format!(
            "You got {} points and are number {} with {} in all.",
            l.score, l.rank, l.total
        ));
    }
    if let Some(s) = &r.best_pick {
        text.push(format!(
            "Best pick: {} ({}), {}.",
            s.player.name, s.user.name, s.score
        ));
    }
    if let Some(s) = &r.best_on_bench {
        text.push(format!(
            "Best on the bench: {} ({}), {}.",
            s.player.name, s.user.name, s.score
        ));
    }
    if let Some(l) = &r.biggest_climb {
        text.push(format!("Biggest climb: {}, up {}.", l.user.name, l.climb));
    }
    text.join(" ")
}

/// Called every minute.
pub(crate) async fn look_at(
    db: &impl ConnectionTrait,
    t: &fantasy_tournament::Model,
    competitions: &[competition::Model],
) -> Result<()> {
    let since = Utc::now() - Duration::days(NEWS_DAYS);
    for c in competitions {
        if c.status != CompetitionStatus::Finished || c.ended_at.map_or(true, |e| e < since) {
            continue;
        }
        let key = format!("report:{}:{}", t.id, c.id);
        let told: Vec<i32> = entity::notification::Entity::find()
            .filter(entity::notification::Column::Key.eq(&key))
            .all(db)
            .await
            .map_err(db_error)?
            .into_iter()
            .map(|n| n.user_id)
            .collect();
        let new: Vec<i32> = members(db, t.id)
            .await?
            .into_iter()
            .filter(|m| !told.contains(m))
            .collect();
        if new.is_empty() {
            continue;
        }
        let report = show(db, t.id, c.id).await?;
        let title = format!("{} is over in {}", report.competition, full_name(db, t).await?);
        for m in new {
            let mail = user::Entity::find_by_id(m)
                .one(db)
                .await
                .map_err(db_error)?
                .is_some_and(|u| u.email_report);
            let news = News {
                key: key.clone(),
                title: title.clone(),
                body: summary(&report, m),
            };
            tell(db, m, t.id, news, mail).await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_scores_share_a_rank() {
        let r = ranks(&HashMap::from([(1, 50), (2, 70), (3, 50), (4, 0)]));
        assert_eq!((r[&2], r[&1], r[&3], r[&4]), (1, 2, 2, 4));
    }
}
