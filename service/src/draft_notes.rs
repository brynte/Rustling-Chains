//! What users write to themselves about the players on their list for a draft.
//! Nobody else sees it.

use crate::admin::db_error;
use crate::error::GenericError;
use crate::forum::{checked, run, sql};
use crate::status::members;
use entity::player;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::{ConnectionTrait, EntityTrait, FromQueryResult};
use serde::Serialize;

type Result<T> = std::result::Result<T, GenericError>;

const LONGEST: usize = 500;

#[derive(Serialize, JsonSchema, Debug, FromQueryResult)]
pub struct Note {
    pdga_number: i32,
    text: String,
}

/// The user's own.
pub(crate) async fn of(db: &impl ConnectionTrait, tournament: i32, user: i32) -> Result<Vec<Note>> {
    let text = "SELECT pdga_number, text FROM draft_note
        WHERE fantasy_tournament_id = $1 AND user_id = $2 ORDER BY pdga_number";
    Note::find_by_statement(sql(text, vec![tournament.into(), user.into()]))
        .all(db)
        .await
        .map_err(db_error)
}

/// Empty to remove it.
pub async fn set(
    db: &impl ConnectionTrait,
    tournament: i32,
    user: i32,
    number: i32,
    text: &str,
) -> Result<()> {
    let text = checked(text, LONGEST, "A comment can be at most 500 characters")?;
    if !members(db, tournament).await?.contains(&user) {
        return Err(GenericError::NotPermitted(
            "You do not take part in this tournament",
        ));
    }
    if text.is_empty() {
        let delete = "DELETE FROM draft_note
            WHERE fantasy_tournament_id = $1 AND user_id = $2 AND pdga_number = $3";
        run(db, delete, vec![tournament.into(), user.into(), number.into()]).await?;
        return Ok(());
    }
    let known = player::Entity::find_by_id(number).one(db).await;
    if known.map_err(db_error)?.is_none() {
        return Err(GenericError::Conflict("No such player"));
    }
    let save = "INSERT INTO draft_note (fantasy_tournament_id, user_id, pdga_number, text)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (fantasy_tournament_id, user_id, pdga_number) DO UPDATE SET text = $4";
    let values = vec![tournament.into(), user.into(), number.into(), text.into()];
    run(db, save, values).await?;
    Ok(())
}
