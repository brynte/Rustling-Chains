//! Competitions that are known to come but are not in PDGA's calendar yet. A
//! placeholder is an ordinary competition with a negative id, so it counts for
//! the trading windows like any other, but nothing is fetched for it. It belongs
//! to one tournament, and is replaced by the real competition once there is one.

use crate::admin::{begin, checked_name, commit, db_error, require_competition};
use crate::dto::CompetitionLevel;
use crate::error::GenericError;
use chrono::{NaiveDate, Utc};
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::user_competition_score_in_fantasy_tournament as user_score;
use entity::{competition, competition_in_fantasy_tournament};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::{Expr, Query};
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder,
};
use serde::Deserialize;

type Result<T> = std::result::Result<T, GenericError>;

#[derive(Deserialize, JsonSchema)]
pub struct NewPlaceholder {
    name: String,
    level: CompetitionLevel,
    start_date: NaiveDate,
}

pub fn is_placeholder(competition_id: i32) -> bool {
    competition_id < 0
}

fn require_placeholder(id: i32) -> Result<()> {
    if is_placeholder(id) {
        Ok(())
    } else {
        Err(GenericError::BadRequest("The competition is not a placeholder"))
    }
}

pub async fn create(db: &DatabaseConnection, tournament_id: i32, new: NewPlaceholder) -> Result<()> {
    let name = checked_name(&new.name)?;
    if new.start_date < Utc::now().date_naive() {
        return Err(GenericError::BadRequest("The date has already passed"));
    }
    let level = CompetitionLevel::for_event(&name, new.level);
    let txn = begin(db).await?;
    let lowest = competition::Entity::find()
        .order_by_asc(competition::Column::Id)
        .one(&txn)
        .await
        .map_err(db_error)?
        .map_or(0, |c| c.id);
    let id = lowest.min(0) - 1;
    competition::ActiveModel {
        id: Set(id),
        name: Set(name),
        status: Set(CompetitionStatus::NotStarted),
        rounds: Set(0),
        level: Set(level.into()),
        ended_at: Set(None),
        start_date: Set(new.start_date),
        end_date: Set(None),
    }
    .insert(&txn)
    .await
    .map_err(db_error)?;
    competition_in_fantasy_tournament::ActiveModel {
        id: NotSet,
        competition_id: Set(id),
        fantasy_tournament_id: Set(tournament_id),
        season_id: NotSet,
    }
    .insert(&txn)
    .await
    .map_err(db_error)?;
    commit(txn).await
}

/// Puts the real competition in the placeholder's place.
pub async fn connect(
    db: &DatabaseConnection,
    tournament_id: i32,
    id: i32,
    competition_id: u32,
    level: CompetitionLevel,
) -> Result<()> {
    require_placeholder(id)?;
    let txn = begin(db).await?;
    require_competition(&txn, tournament_id, id).await?;
    crate::insert_competition_in_fantasy(&txn, tournament_id as u32, competition_id, level).await?;
    // An admin may have given points already
    user_score::Entity::update_many()
        .col_expr(
            user_score::Column::CompetitionId,
            Expr::value(competition_id as i32),
        )
        .filter(user_score::Column::CompetitionId.eq(id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    competition::Entity::delete_by_id(id)
        .exec(&txn)
        .await
        .map_err(db_error)?;
    commit(txn).await
}

pub async fn remove(db: &DatabaseConnection, tournament_id: i32, id: i32) -> Result<()> {
    require_placeholder(id)?;
    crate::admin::remove_competition(db, tournament_id, id).await
}

/// Deletes placeholders that no tournament has any more.
pub(crate) async fn delete_unused(db: &impl ConnectionTrait) -> Result<()> {
    competition::Entity::delete_many()
        .filter(competition::Column::Id.lt(0))
        .filter(
            competition::Column::Id.not_in_subquery(
                Query::select()
                    .column(competition_in_fantasy_tournament::Column::CompetitionId)
                    .from(competition_in_fantasy_tournament::Entity)
                    .to_owned(),
            ),
        )
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}
