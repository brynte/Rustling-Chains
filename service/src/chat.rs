//! The chat of a tournament, shared by its sub-tournaments, and the owner's notice.

use crate::admin::db_error;
use crate::deals::{named, user_names, Named};
use crate::error::GenericError;
use crate::notify::{tell, News};
use crate::rules::find;
use crate::status::everyone;
use chrono::{DateTime, Duration, Utc};
use entity::{chat_message, chat_read, fantasy_tournament};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::OnConflict;
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, IntoActiveModel, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use serde::Serialize;

type Result<T> = std::result::Result<T, GenericError>;

const LONGEST: usize = 1000;
const SHOWN: u64 = 200;
const PER_MINUTE: u64 = 20;

#[derive(Serialize, JsonSchema, Debug)]
pub struct Message {
    id: i32,
    user: Named,
    text: String,
    at: DateTime<Utc>,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Chat {
    /// The oldest first
    messages: Vec<Message>,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Board {
    notice: Option<String>,
    notice_at: Option<DateTime<Utc>>,
    unread: u64,
}

/// The main tournament, for those who may read and write there.
async fn room(
    db: &impl ConnectionTrait,
    id: i32,
    user: i32,
    admin: bool,
) -> Result<fantasy_tournament::Model> {
    let mut t = find(db, id).await?;
    if let Some(main) = t.parent_id {
        t = find(db, main).await?;
    }
    if !admin && t.owner != user && !everyone(db, t.id).await?.contains(&user) {
        return Err(GenericError::NotPermitted(
            "The chat is for those who take part in the tournament",
        ));
    }
    Ok(t)
}

pub async fn show(db: &impl ConnectionTrait, id: i32, user: i32, admin: bool) -> Result<Chat> {
    let t = room(db, id, user, admin).await?;
    let mut all = chat_message::Entity::find()
        .filter(chat_message::Column::FantasyTournamentId.eq(t.id))
        .order_by_desc(chat_message::Column::Id)
        .limit(SHOWN)
        .all(db)
        .await
        .map_err(db_error)?;
    all.reverse();
    if let Some(last) = all.last() {
        chat_read::Entity::insert(chat_read::ActiveModel {
            fantasy_tournament_id: Set(t.id),
            user_id: Set(user),
            latest: Set(last.id),
        })
        .on_conflict(
            OnConflict::columns([chat_read::Column::FantasyTournamentId, chat_read::Column::UserId])
                .update_column(chat_read::Column::Latest)
                .to_owned(),
        )
        .exec_without_returning(db)
        .await
        .map_err(db_error)?;
    }
    let users = user_names(db, all.iter().map(|m| m.user_id)).await?;
    Ok(Chat {
        messages: all
            .into_iter()
            .map(|m| Message {
                id: m.id,
                user: named(&users, m.user_id),
                text: m.text,
                at: m.at.with_timezone(&Utc),
            })
            .collect(),
    })
}

pub async fn write(db: &impl ConnectionTrait, id: i32, user: i32, admin: bool, text: &str) -> Result<()> {
    let t = room(db, id, user, admin).await?;
    let text = checked(text, LONGEST)?;
    let lately = chat_message::Entity::find()
        .filter(chat_message::Column::UserId.eq(user))
        .filter(chat_message::Column::At.gt(Utc::now() - Duration::minutes(1)))
        .count(db)
        .await
        .map_err(db_error)?;
    if lately >= PER_MINUTE {
        return Err(GenericError::Conflict("That was many messages. Wait a minute"));
    }
    chat_message::ActiveModel {
        id: NotSet,
        fantasy_tournament_id: Set(t.id),
        user_id: Set(user),
        text: Set(text),
        at: Set(Utc::now().fixed_offset()),
    }
    .insert(db)
    .await
    .map_err(db_error)?;
    Ok(())
}

fn checked(text: &str, longest: usize) -> Result<String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(GenericError::BadRequest("Write something first"));
    }
    if text.chars().count() > longest {
        return Err(GenericError::BadRequest(
            "The text can be at most 1000 characters",
        ));
    }
    Ok(text.to_owned())
}

/// By the one who wrote it, the owner of the tournament or an admin.
pub async fn remove(db: &impl ConnectionTrait, id: i32, user: i32, admin: bool, message: i32) -> Result<()> {
    let t = room(db, id, user, admin).await?;
    let found = chat_message::Entity::find_by_id(message)
        .filter(chat_message::Column::FantasyTournamentId.eq(t.id))
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::Conflict("The message is already gone"))?;
    if !(admin || found.user_id == user || t.owner == user) {
        return Err(GenericError::NotPermitted(
            "Only the owner can remove what others wrote",
        ));
    }
    chat_message::Entity::delete_by_id(message)
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

/// The notice, and how much there is to read in the chat.
pub async fn board(db: &impl ConnectionTrait, id: i32, user: i32, admin: bool) -> Result<Board> {
    let t = room(db, id, user, admin).await?;
    let latest = chat_read::Entity::find_by_id((t.id, user))
        .one(db)
        .await
        .map_err(db_error)?
        .map_or(0, |r| r.latest);
    let unread = chat_message::Entity::find()
        .filter(chat_message::Column::FantasyTournamentId.eq(t.id))
        .filter(chat_message::Column::Id.gt(latest))
        .filter(chat_message::Column::UserId.ne(user))
        .count(db)
        .await
        .map_err(db_error)?;
    Ok(Board {
        notice: t.notice,
        notice_at: t.notice_at.map(|a| a.with_timezone(&Utc)),
        unread,
    })
}

/// Empty to take it down. For the owner; everyone else is told about a new one.
pub async fn set_notice(db: &impl ConnectionTrait, id: i32, text: &str) -> Result<()> {
    let mut t = find(db, id).await?;
    if let Some(main) = t.parent_id {
        t = find(db, main).await?;
    }
    let text = if text.trim().is_empty() {
        None
    } else {
        Some(checked(text, LONGEST)?)
    };
    if text == t.notice {
        return Ok(());
    }
    let now = Utc::now();
    if let Some(text) = &text {
        for user in everyone(db, t.id).await? {
            if user == t.owner {
                continue;
            }
            let news = News {
                key: format!("notice:{}:{}", t.id, now.timestamp()),
                title: format!("New notice in {}", t.name),
                body: text.clone(),
            };
            tell(db, user, t.id, news, false).await?;
        }
    }
    let mut row = t.into_active_model();
    row.notice_at = Set(text.as_ref().map(|_| now.fixed_offset()));
    row.notice = Set(text);
    row.update(db).await.map_err(db_error)?;
    Ok(())
}
