//! Ready-made lists of competitions. Admins make them, and the owners of
//! tournaments can then add all that is in one, without looking for each. The
//! tournaments get the competitions as they are at that time: a list that is
//! changed later does not change them.

use crate::admin::{begin, checked_name, commit, db_error};
use crate::dto::{CompetitionInfo, CompetitionLevel};
use crate::error::GenericError;
use chrono::{NaiveDate, Utc};
use entity::{competition, competition_in_list, competition_list};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, GenericError>;

const NO_LIST: GenericError = GenericError::NotFound("No such list");

#[derive(Serialize, JsonSchema)]
pub struct CompetitionList {
    id: i32,
    name: String,
    /// In the order they start
    competitions: Vec<ListedCompetition>,
}

#[derive(Serialize, JsonSchema)]
pub struct ListedCompetition {
    id: i32,
    /// None when it is not in PDGA's calendar yet
    event_id: Option<i32>,
    name: String,
    level: CompetitionLevel,
    start_date: NaiveDate,
    end_date: Option<NaiveDate>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum NewInList {
    Event {
        competition_id: u32,
        level: CompetitionLevel,
    },
    Placeholder {
        name: String,
        level: CompetitionLevel,
        start_date: NaiveDate,
    },
}

pub async fn all(db: &impl ConnectionTrait) -> Result<Vec<CompetitionList>> {
    let mut competitions = competition_in_list::Entity::find()
        .order_by_asc(competition_in_list::Column::StartDate)
        .order_by_asc(competition_in_list::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?;
    let lists = competition_list::Entity::find()
        .order_by_asc(competition_list::Column::Name)
        .all(db)
        .await
        .map_err(db_error)?;
    Ok(lists
        .into_iter()
        .map(|list| {
            let (own, others) = competitions.drain(..).partition(|c| c.list_id == list.id);
            competitions = others;
            let own: Vec<competition_in_list::Model> = own;
            CompetitionList {
                id: list.id,
                name: list.name,
                competitions: own
                    .into_iter()
                    .map(|c| ListedCompetition {
                        id: c.id,
                        event_id: c.event_id,
                        name: c.name,
                        level: c.level.into(),
                        start_date: c.start_date,
                        end_date: c.end_date,
                    })
                    .collect(),
            }
        })
        .collect())
}

/// Makes a list, or gives one a new name.
pub async fn save(db: &DatabaseConnection, id: Option<i32>, name: &str) -> Result<()> {
    let name = checked_name(name)?;
    let txn = begin(db).await?;
    let mut same = competition_list::Entity::find().filter(competition_list::Column::Name.eq(&name));
    if let Some(id) = id {
        require(&txn, id).await?;
        same = same.filter(competition_list::Column::Id.ne(id));
    }
    if same.count(&txn).await.map_err(db_error)? > 0 {
        return Err(GenericError::Conflict("There is already a list with that name"));
    }
    let list = competition_list::ActiveModel {
        id: id.map_or(NotSet, Set),
        name: Set(name),
    };
    list.save(&txn).await.map_err(db_error)?;
    commit(txn).await
}

pub async fn delete(db: &impl ConnectionTrait, id: i32) -> Result<()> {
    let gone = competition_list::Entity::delete_by_id(id)
        .exec(db)
        .await
        .map_err(db_error)?;
    if gone.rows_affected == 0 {
        return Err(NO_LIST);
    }
    Ok(())
}

async fn require(db: &impl ConnectionTrait, id: i32) -> Result<()> {
    competition_list::Entity::find_by_id(id)
        .one(db)
        .await
        .map_err(db_error)?
        .map(|_| ())
        .ok_or(NO_LIST)
}

pub async fn add(db: &DatabaseConnection, list_id: i32, new: NewInList) -> Result<()> {
    require(db, list_id).await?;
    let (event_id, name, level, start_date, end_date) = match new {
        NewInList::Placeholder {
            name,
            level,
            start_date,
        } => {
            if start_date < Utc::now().date_naive() {
                return Err(GenericError::BadRequest("The date has already passed"));
            }
            (None, checked_name(&name)?, level, start_date, None)
        }
        NewInList::Event {
            competition_id,
            level,
        } => {
            let id = competition_id as i32;
            let there = competition_in_list::Entity::find()
                .filter(competition_in_list::Column::ListId.eq(list_id))
                .filter(competition_in_list::Column::EventId.eq(id))
                .count(db)
                .await
                .map_err(db_error)?;
            if there > 0 {
                return Err(GenericError::Conflict("It is already in the list"));
            }
            let known = competition::Entity::find_by_id(id)
                .one(db)
                .await
                .map_err(db_error)?;
            match known {
                Some(c) => (Some(id), c.name, c.level.into(), c.start_date, c.end_date),
                None => {
                    let (name, start, end) = CompetitionInfo::name_and_days(competition_id).await?;
                    (Some(id), name, level, start, Some(end))
                }
            }
        }
    };
    let level = CompetitionLevel::for_event(&name, level);
    competition_in_list::ActiveModel {
        id: NotSet,
        list_id: Set(list_id),
        event_id: Set(event_id),
        name: Set(name),
        level: Set(level.into()),
        start_date: Set(start_date),
        end_date: Set(end_date),
    }
    .insert(db)
    .await
    .map_err(db_error)?;
    Ok(())
}

pub async fn remove(db: &impl ConnectionTrait, list_id: i32, id: i32) -> Result<()> {
    let gone = competition_in_list::Entity::delete_many()
        .filter(competition_in_list::Column::ListId.eq(list_id))
        .filter(competition_in_list::Column::Id.eq(id))
        .exec(db)
        .await
        .map_err(db_error)?;
    if gone.rows_affected == 0 {
        return Err(GenericError::NotFound("It is not in the list"));
    }
    Ok(())
}
