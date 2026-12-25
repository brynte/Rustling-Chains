//! Drafts with a time to start at. The participants are told the time, and
//! reminded an hour before. If the draft cannot start then, the owner is told why
//! and has to start it, or choose a new time.

use crate::admin::{begin, commit, db_error};
use crate::draft::{self, StartDraft};
use crate::error::GenericError;
use crate::notify::{tell, News};
use crate::status::{full_name, members};
use chrono::{DateTime, Duration, Utc};
use chrono_tz::Europe::Stockholm;
use entity::{fantasy_tournament, planned_draft, user};
use log::error;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, GenericError>;

/// Nobody is reminded of what they were told less than this before it.
const REMIND: i64 = 60;

#[derive(Deserialize, JsonSchema)]
pub struct NewPlan {
    starts_at: DateTime<Utc>,
    draft: StartDraft,
}

#[derive(Serialize, JsonSchema)]
pub struct Plan {
    starts_at: DateTime<Utc>,
    draft: StartDraft,
    problem: Option<String>,
}

/// What the rest of the app shows about a draft that will start.
#[derive(Serialize, JsonSchema, Debug)]
pub struct DraftSoon {
    /// Where the draft will be: a sub-tournament can be in its main tournament's
    tournament_id: i32,
    starts_at: DateTime<Utc>,
}

fn read(row: &planned_draft::Model) -> Result<StartDraft> {
    serde_json::from_str(&row.settings).map_err(|e| {
        error!("Unreadable plan for a draft: {e}");
        GenericError::UnknownError("The plan for the draft could not be read")
    })
}

async fn find(db: &impl ConnectionTrait, id: i32) -> Result<Option<planned_draft::Model>> {
    planned_draft::Entity::find_by_id(id)
        .one(db)
        .await
        .map_err(db_error)
}

pub(crate) async fn show(db: &impl ConnectionTrait, id: i32) -> Result<Option<Plan>> {
    find(db, id)
        .await?
        .map(|row| {
            Ok(Plan {
                starts_at: row.starts_at.with_timezone(&Utc),
                draft: read(&row)?,
                problem: row.problem,
            })
        })
        .transpose()
}

/// The draft that will fill the rosters of this tournament: its own, or that of
/// its main tournament.
pub(crate) async fn coming(
    db: &impl ConnectionTrait,
    t: &fantasy_tournament::Model,
) -> Result<Option<DraftSoon>> {
    let usable = |row: planned_draft::Model| {
        row.problem.is_none().then(|| DraftSoon {
            tournament_id: row.fantasy_tournament_id,
            starts_at: row.starts_at.with_timezone(&Utc),
        })
    };
    if let Some(own) = find(db, t.id).await?.and_then(usable) {
        return Ok(Some(own));
    }
    let Some(main) = t.parent_id else { return Ok(None) };
    match find(db, main).await? {
        Some(row) if read(&row)?.settings.all_rosters => Ok(usable(row)),
        _ => Ok(None),
    }
}

/// The site does not know where the participants are; its own pages show the
/// time where the reader is.
fn when(at: DateTime<Utc>) -> String {
    at.with_timezone(&Stockholm)
        .format("%A %-d %B %Y at %H:%M (Swedish time)")
        .to_string()
}

async fn tell_all(
    db: &impl ConnectionTrait,
    id: i32,
    key: String,
    title: String,
    body: String,
) -> Result<()> {
    for member in members(db, id).await? {
        let news = News {
            key: key.clone(),
            title: title.clone(),
            body: body.clone(),
        };
        tell(db, member, id, news, draft::wants_mail(db, member).await?).await?;
    }
    Ok(())
}

pub async fn save(db: &DatabaseConnection, id: i32, new: NewPlan) -> Result<()> {
    let NewPlan { starts_at, draft } = new;
    let now = Utc::now();
    if starts_at <= now {
        return Err(GenericError::BadRequest("That time has already passed"));
    }
    if starts_at > now + Duration::days(730) {
        return Err(GenericError::BadRequest("That is too far away"));
    }
    let txn = begin(db).await?;
    draft::require_none(&txn, id).await?;
    draft::check(&txn, id, &draft.settings).await?;
    let t = draft::tournament(&txn, id).await?;
    let before = find(&txn, id).await?;
    let settings = serde_json::to_string(&draft).map_err(|e| {
        error!("Unable to save the plan for a draft: {e}");
        GenericError::UnknownError("The plan could not be saved")
    })?;
    planned_draft::Entity::insert(planned_draft::ActiveModel {
        fantasy_tournament_id: Set(id),
        starts_at: Set(starts_at.fixed_offset()),
        settings: Set(settings),
        reminded: Set(starts_at - now <= Duration::minutes(2 * REMIND)),
        problem: Set(None),
    })
    .on_conflict(
        OnConflict::column(planned_draft::Column::FantasyTournamentId)
            .update_columns([
                planned_draft::Column::StartsAt,
                planned_draft::Column::Settings,
                planned_draft::Column::Reminded,
                planned_draft::Column::Problem,
            ])
            .to_owned(),
    )
    .exec_without_returning(&txn)
    .await
    .map_err(db_error)?;
    let moved = before
        .as_ref()
        .map_or(true, |b| b.starts_at != starts_at.fixed_offset());
    if moved {
        let name = full_name(&txn, &t).await?;
        let what = match before {
            Some(b) if b.problem.is_none() => "has a new time",
            _ => "has a time",
        };
        tell_all(
            &txn,
            id,
            format!("draft:plan:{id}:{}", now.timestamp_millis()),
            format!("The draft in {name} {what}"),
            format!(
                "It starts on {}. Until then, make a list of the players you want: the first one who is free \
                 is picked if you run out of time.",
                when(starts_at)
            ),
        )
        .await?;
    }
    commit(txn).await
}

pub async fn remove(db: &DatabaseConnection, id: i32) -> Result<()> {
    let txn = begin(db).await?;
    let plan = find(&txn, id)
        .await?
        .ok_or(GenericError::Conflict("No draft is planned"))?;
    forget(&txn, id).await?;
    if plan.problem.is_none() {
        let name = full_name(&txn, &draft::tournament(&txn, id).await?).await?;
        tell_all(
            &txn,
            id,
            format!("draft:off:{id}:{}", Utc::now().timestamp_millis()),
            format!("The draft in {name} is called off"),
            format!(
                "It does not start on {}.",
                when(plan.starts_at.with_timezone(&Utc))
            ),
        )
        .await?;
    }
    commit(txn).await
}

/// The draft has started, or is not to be.
pub(crate) async fn forget(db: &impl ConnectionTrait, id: i32) -> Result<()> {
    planned_draft::Entity::delete_by_id(id)
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

/// Starts those that are due, and reminds of those that soon are.
pub(crate) async fn look(db: &DatabaseConnection) -> Result<()> {
    let now = Utc::now();
    let near = planned_draft::Entity::find()
        .filter(planned_draft::Column::Problem.is_null())
        .filter(planned_draft::Column::StartsAt.lte((now + Duration::minutes(REMIND)).fixed_offset()))
        .all(db)
        .await
        .map_err(db_error)?;
    for plan in near {
        let id = plan.fantasy_tournament_id;
        let done = if plan.starts_at.with_timezone(&Utc) <= now {
            start(db, &plan).await
        } else if plan.reminded {
            Ok(())
        } else {
            remind(db, &plan).await
        };
        if let Err(e) = done {
            error!("Unable to handle the planned draft in tournament {id}: {e:?}");
        }
    }
    Ok(())
}

async fn start(db: &DatabaseConnection, plan: &planned_draft::Model) -> Result<()> {
    let id = plan.fantasy_tournament_id;
    let started = match read(plan) {
        Ok(new) => draft::start_planned(db, id, new).await,
        Err(e) => Err(e),
    };
    let Err(e) = started else { return Ok(()) };
    let problem = e.text();
    let txn = begin(db).await?;
    planned_draft::Entity::update_many()
        .col_expr(planned_draft::Column::Problem, Expr::value(problem))
        .filter(planned_draft::Column::FantasyTournamentId.eq(id))
        // Unless it has got a new time
        .filter(planned_draft::Column::StartsAt.eq(plan.starts_at))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    let t = draft::tournament(&txn, id).await?;
    let owner = user::Entity::find_by_id(t.owner)
        .one(&txn)
        .await
        .map_err(db_error)?;
    if let Some(owner) = owner {
        let news = News {
            key: format!("draft:problem:{id}:{}", plan.starts_at.timestamp()),
            title: format!("The draft in {} could not start", full_name(&txn, &t).await?),
            body: format!("{problem}. Start it when that is solved, or choose a new time."),
        };
        tell(&txn, owner.id, id, news, owner.email_draft).await?;
    }
    commit(txn).await
}

async fn remind(db: &DatabaseConnection, plan: &planned_draft::Model) -> Result<()> {
    let id = plan.fantasy_tournament_id;
    let txn = begin(db).await?;
    let name = full_name(&txn, &draft::tournament(&txn, id).await?).await?;
    tell_all(
        &txn,
        id,
        format!("draft:soon:{id}:{}", plan.starts_at.timestamp()),
        format!("The draft in {name} starts soon"),
        format!("It starts on {}.", when(plan.starts_at.with_timezone(&Utc))),
    )
    .await?;
    planned_draft::Entity::update_many()
        .col_expr(planned_draft::Column::Reminded, Expr::value(true))
        .filter(planned_draft::Column::FantasyTournamentId.eq(id))
        .filter(planned_draft::Column::StartsAt.eq(plan.starts_at))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    commit(txn).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_the_time() {
        let at = |s: &str| when(s.parse().unwrap());
        assert_eq!(
            at("2027-04-02T18:00:00Z"),
            "Friday 2 April 2027 at 20:00 (Swedish time)"
        );
        assert_eq!(
            at("2027-01-01T18:00:00Z"),
            "Friday 1 January 2027 at 19:00 (Swedish time)"
        );
    }
}
