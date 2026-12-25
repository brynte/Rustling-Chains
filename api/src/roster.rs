//! Picks in tournaments where the divisions share the slots.

use crate::authenticate::{AllowedToExchangeGuard, UserAuthentication};
use crate::error::{GenericError, UserError};
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::dto::{FantasyPick, FantasyPicks};
use service::roster;

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/user/<user_id>/roster")]
pub(crate) async fn get_roster(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    user_id: i32,
) -> Result<Json<FantasyPicks>, GenericError> {
    let me = user.to_user_model()?.id;
    Ok(Json(
        roster::show(db.inner(), fantasy_tournament_id, user_id, me).await?,
    ))
}

/// Adds, changes or moves picks. Each goes to its slot, and swaps with a pick of
/// the user's that is there. Divisions in the picks are ignored
#[openapi(tag = "Fantasy Tournament")]
#[post(
    "/fantasy-tournament/<fantasy_tournament_id>/user/<user_id>/roster",
    data = "<picks>"
)]
pub(crate) async fn save_roster(
    user: UserAuthentication,
    exchange: AllowedToExchangeGuard,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    user_id: i32,
    picks: Json<Vec<FantasyPick>>,
) -> Result<&'static str, GenericError> {
    if user.to_user_model()?.id != user_id {
        return Err(UserError::NotPermitted("You are not permitted to add picks for this user").into());
    }
    let may_move = exchange.is_move_allowed(db.inner(), fantasy_tournament_id).await;
    roster::save(
        db,
        fantasy_tournament_id,
        user_id,
        picks.into_inner(),
        exchange.is_allowed(),
        may_move,
    )
    .await?;
    Ok("Saved")
}
