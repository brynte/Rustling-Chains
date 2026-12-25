//! The last day of the competitions that were added before it was saved.

use crate::calendar::polite;
use crate::dto::CompetitionInfo;
use entity::competition;
use log::error;
use sea_orm::ActiveModelTrait;
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, DatabaseConnection, DbErr, EntityTrait, IntoActiveModel, QueryFilter};

pub async fn fill_in(db: DatabaseConnection) {
    if let Err(e) = fill_in_missing(&db).await {
        error!("Unable to save the last days of competitions: {e}");
    }
}

async fn fill_in_missing(db: &DatabaseConnection) -> Result<(), DbErr> {
    let missing = competition::Entity::find()
        .filter(competition::Column::EndDate.is_null())
        // Not the placeholders
        .filter(competition::Column::Id.gt(0))
        .all(db)
        .await?;
    for c in missing {
        polite().await;
        match CompetitionInfo::from_web(c.id as u32).await {
            Ok(info) => {
                let end = info.end_date();
                // An admin may have moved the start
                if end >= c.start_date {
                    let mut c = c.into_active_model();
                    c.end_date = Set(Some(end));
                    c.update(db).await?;
                }
            }
            Err(e) => error!("Unable to fetch the dates of competition {}: {e:?}", c.id),
        }
    }
    Ok(())
}
