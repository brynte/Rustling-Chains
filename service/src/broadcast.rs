//! Messages from the admins to everyone on the site. Each pops up until the
//! user closes it, also for those who log in later.

use crate::admin::db_error;
use crate::error::GenericError;
use crate::forum::{checked, run, sql};
use chrono::{DateTime, Utc};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::{ConnectionTrait, FromQueryResult};
use serde::Serialize;

type Result<T> = std::result::Result<T, GenericError>;

const LONGEST_TITLE: usize = 100;
const LONGEST: usize = 2000;

#[derive(Serialize, JsonSchema, Debug, FromQueryResult)]
pub struct Broadcast {
    id: i32,
    title: String,
    text: String,
    created_at: DateTime<Utc>,
}

/// As the admins see it.
#[derive(Serialize, JsonSchema, Debug, FromQueryResult)]
pub struct Sent {
    id: i32,
    title: String,
    text: String,
    created_at: DateTime<Utc>,
    /// How many have closed it
    seen: i64,
    /// Of how many
    users: i64,
}

/// The oldest one that the user has not closed.
pub async fn waiting(db: &impl ConnectionTrait, user: i32) -> Result<Option<Broadcast>> {
    let text = "SELECT id, title, text, created_at FROM broadcast b
        WHERE NOT EXISTS (SELECT 1 FROM broadcast_seen s WHERE s.broadcast_id = b.id AND s.user_id = $1)
        ORDER BY id LIMIT 1";
    Broadcast::find_by_statement(sql(text, vec![user.into()]))
        .one(db)
        .await
        .map_err(db_error)
}

/// One that has been removed meanwhile is no error.
pub async fn close(db: &impl ConnectionTrait, user: i32, id: i32) -> Result<()> {
    let text = "INSERT INTO broadcast_seen (broadcast_id, user_id) SELECT id, $2 FROM broadcast WHERE id = $1
        ON CONFLICT DO NOTHING";
    run(db, text, vec![id.into(), user.into()]).await?;
    Ok(())
}

/// The latest first.
pub async fn all(db: &impl ConnectionTrait) -> Result<Vec<Sent>> {
    let text = r#"SELECT id, title, text, created_at,
            (SELECT count(*) FROM broadcast_seen s WHERE s.broadcast_id = b.id) AS seen,
            (SELECT count(*) FROM "user") AS users
        FROM broadcast b ORDER BY id DESC"#;
    Sent::find_by_statement(sql(text, vec![]))
        .all(db)
        .await
        .map_err(db_error)
}

pub async fn send(db: &impl ConnectionTrait, title: &str, text: &str) -> Result<()> {
    let title = checked(title, LONGEST_TITLE, "The title can be at most 100 characters")?;
    let text = checked(text, LONGEST, "The message can be at most 2000 characters")?;
    if title.is_empty() || text.is_empty() {
        return Err(GenericError::BadRequest("Write both a title and a message"));
    }
    let insert = "INSERT INTO broadcast (title, text) VALUES ($1, $2)";
    run(db, insert, vec![title.into(), text.into()]).await?;
    Ok(())
}

pub async fn remove(db: &impl ConnectionTrait, id: i32) -> Result<()> {
    match run(db, "DELETE FROM broadcast WHERE id = $1", vec![id.into()]).await? {
        0 => Err(GenericError::Conflict("The message is already gone")),
        _ => Ok(()),
    }
}
