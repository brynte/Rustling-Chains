//! Results that a user does not want to see yet. What reads results leaves out
//! those of later weeks while it runs inside `scope`. Everything that runs by
//! itself is outside, so scores and warnings are never affected.

use crate::admin::db_error;
use crate::error::GenericError;
use chrono::{Datelike, Days, NaiveDate};
use entity::sea_orm_active_enums::{CompetitionStatus, FantasyTournamentInvitationStatus};
use entity::{
    competition, competition_in_fantasy_tournament as connection, user, user_in_fantasy_tournament,
};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, Condition, ConnectionTrait, EntityTrait, QueryFilter};
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::future::Future;

type Result<T> = std::result::Result<T, GenericError>;

struct Paused {
    until: NaiveDate,
    /// The competitions whose results are not shown
    hidden: HashSet<i32>,
}

tokio::task_local! {
    static PAUSED: Paused;
}

fn last_day(c: &competition::Model) -> NaiveDate {
    c.end_date.map_or(c.start_date, |e| e.max(c.start_date))
}

async fn hidden_after(db: &impl ConnectionTrait, until: NaiveDate) -> Result<HashSet<i32>> {
    Ok(competition::Entity::find()
        .filter(competition::Column::Status.ne(CompetitionStatus::NotStarted))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .filter(|c| last_day(c) > until)
        .map(|c| c.id)
        .collect())
}

/// Does the work without the results of competitions that end after `until`.
pub async fn scope<T, E: From<GenericError>>(
    db: &impl ConnectionTrait,
    until: Option<NaiveDate>,
    work: impl Future<Output = std::result::Result<T, E>>,
) -> std::result::Result<T, E> {
    let Some(until) = until else {
        return work.await;
    };
    let hidden = hidden_after(db, until).await?;
    PAUSED.scope(Paused { until, hidden }, work).await
}

pub(crate) fn until() -> Option<NaiveDate> {
    PAUSED.try_with(|p| p.until).ok()
}

pub(crate) fn is_hidden(competition: i32) -> bool {
    PAUSED
        .try_with(|p| p.hidden.contains(&competition))
        .unwrap_or(false)
}

/// For a query, given its column with the competition.
pub(crate) fn shown(column: impl ColumnTrait) -> Condition {
    let hidden: Vec<i32> = PAUSED
        .try_with(|p| p.hidden.iter().copied().collect())
        .unwrap_or_default();
    let all = Condition::all();
    if hidden.is_empty() {
        all
    } else {
        all.add(column.is_not_in(hidden))
    }
}

/// The competition whose result a notification tells, if it does.
pub(crate) fn told_by(key: &str) -> Option<i32> {
    let mut parts = key.split(':');
    matches!(parts.next(), Some("report" | "out"))
        .then(|| parts.nth(1)?.parse().ok())
        .flatten()
}

/// The title and text without the result.
pub(crate) fn masked() -> (String, String) {
    (
        "There is a result for you".to_owned(),
        "You have paused the results. This one is shown when you get to its week.".to_owned(),
    )
}

/// Which of these users do not want to know of which competitions.
pub(crate) async fn hidden_from(db: &impl ConnectionTrait, users: Vec<i32>) -> Result<HashSet<(i32, i32)>> {
    let mut all = HashSet::new();
    for u in user::Entity::find()
        .filter(user::Column::Id.is_in(users))
        .filter(user::Column::ResultsUntil.is_not_null())
        .all(db)
        .await
        .map_err(db_error)?
    {
        if let Some(until) = u.results_until {
            all.extend(hidden_after(db, until).await?.into_iter().map(|c| (u.id, c)));
        }
    }
    Ok(all)
}

#[derive(Serialize, JsonSchema, Debug, PartialEq)]
pub struct Week {
    monday: NaiveDate,
    competitions: Vec<String>,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Weeks {
    /// The last day whose results are shown; none for all
    until: Option<NaiveDate>,
    /// Those with a competition that has begun, the earliest first
    weeks: Vec<Week>,
}

fn monday(day: NaiveDate) -> NaiveDate {
    day - Days::new(u64::from(day.weekday().num_days_from_monday()))
}

fn weeks(mut competitions: Vec<competition::Model>) -> Vec<Week> {
    competitions.sort_by_key(|c| (last_day(c), c.id));
    let mut all: BTreeMap<NaiveDate, Vec<String>> = BTreeMap::new();
    for c in competitions {
        all.entry(monday(last_day(&c)))
            .or_default()
            .push(c.name.trim().to_owned());
    }
    all.into_iter()
        .map(|(monday, competitions)| Week { monday, competitions })
        .collect()
}

/// In the tournaments that the user takes part in, this season.
pub async fn show(db: &impl ConnectionTrait, user: &user::Model) -> Result<Weeks> {
    let mine = user_in_fantasy_tournament::Entity::find()
        .filter(user_in_fantasy_tournament::Column::UserId.eq(user.id))
        .filter(
            user_in_fantasy_tournament::Column::InvitationStatus
                .eq(FantasyTournamentInvitationStatus::Accepted),
        )
        .all(db)
        .await
        .map_err(db_error)?;
    let ids: HashSet<i32> = connection::Entity::find()
        .filter(connection::Column::FantasyTournamentId.is_in(mine.iter().map(|m| m.fantasy_tournament_id)))
        .filter(connection::Column::SeasonId.is_null())
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|c| c.competition_id)
        .collect();
    let begun = competition::Entity::find()
        .filter(competition::Column::Id.is_in(ids))
        .filter(competition::Column::Status.ne(CompetitionStatus::NotStarted))
        .all(db)
        .await
        .map_err(db_error)?;
    Ok(Weeks {
        until: user.results_until,
        weeks: weeks(begun),
    })
}

async fn set(db: &impl ConnectionTrait, user: i32, column: user::Column, value: Expr) -> Result<()> {
    user::Entity::update_many()
        .col_expr(column, value.into())
        .filter(user::Column::Id.eq(user))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

pub async fn set_until(db: &impl ConnectionTrait, user: i32, until: Option<NaiveDate>) -> Result<()> {
    set(db, user, user::Column::ResultsUntil, Expr::val(until)).await
}

pub async fn set_from_start(db: &impl ConnectionTrait, user: i32, from_start: bool) -> Result<()> {
    set(db, user, user::Column::ResultsFromStart, Expr::val(from_start)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use entity::sea_orm_active_enums::CompetitionLevel;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, 4, d).unwrap()
    }

    fn competition(id: i32, start: u32, end: Option<u32>) -> competition::Model {
        competition::Model {
            id,
            name: format!("C{id} "),
            status: CompetitionStatus::Finished,
            rounds: 3,
            level: CompetitionLevel::Major,
            ended_at: None,
            start_date: day(start),
            end_date: end.map(day),
        }
    }

    #[test]
    fn a_competition_is_in_the_week_when_it_ends() {
        // 5 April 2027 is a Monday
        let all = weeks(vec![
            competition(1, 10, Some(12)),
            competition(2, 9, Some(11)),
            competition(3, 5, None),
        ]);
        let of = |monday, names: &[&str]| Week {
            monday: day(monday),
            competitions: names.iter().map(|n| n.to_string()).collect(),
        };
        assert_eq!(all, [of(5, &["C3", "C2"]), of(12, &["C1"])]);
    }

    #[test]
    fn notifications_with_results() {
        assert_eq!(told_by("report:4:109368"), Some(109368));
        assert_eq!(told_by("out:4:7"), Some(7));
        for other in ["roster:4:7", "open:4:first", "draft:4", "report:4"] {
            assert_eq!(told_by(other), None, "{other}");
        }
    }

    #[tokio::test]
    async fn only_inside_the_scope() {
        assert!(!is_hidden(7) && until().is_none());
        let paused = Paused {
            until: day(11),
            hidden: HashSet::from([7]),
        };
        PAUSED
            .scope(paused, async {
                assert!(is_hidden(7) && !is_hidden(8));
                assert_eq!(until(), Some(day(11)));
            })
            .await;
        assert!(!is_hidden(7));
    }
}
