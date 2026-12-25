//! A tournament's settings, for its owner to change afterwards.

use crate::authenticate::TournamentAuthentication;
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::admin::{self, TournamentSettings};

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/settings")]
pub(crate) async fn get_settings(
    auth: TournamentAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
) -> Result<Json<TournamentSettings>, GenericError> {
    auth.assure_ownership()?;
    Ok(Json(
        admin::tournament_settings(db.inner(), fantasy_tournament_id).await?,
    ))
}

#[openapi(tag = "Fantasy Tournament")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/settings", data = "<new>")]
pub(crate) async fn set_settings(
    auth: TournamentAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    new: Json<TournamentSettings>,
) -> Result<&'static str, GenericError> {
    auth.assure_ownership()?;
    let new = new.into_inner();
    admin::require_owner_candidate(db.inner(), fantasy_tournament_id, &new).await?;
    admin::update_tournament(db, fantasy_tournament_id, new).await?;
    Ok("Saved")
}
