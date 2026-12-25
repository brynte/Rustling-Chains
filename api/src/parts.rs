//! Sub-tournaments, kept by the main tournament's owner.

use crate::authenticate::{TournamentAuthentication, UserAuthentication};
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::dto::CreateTournament;
use service::parts::{self, Parts};

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/parts")]
pub(crate) async fn get_parts(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
) -> Result<Json<Parts>, GenericError> {
    user.to_user_model()?;
    Ok(Json(parts::show(db.inner(), fantasy_tournament_id).await?))
}

#[openapi(tag = "Fantasy Tournament")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/sub", data = "<new>")]
pub(crate) async fn add_sub_tournament(
    auth: TournamentAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    new: Json<CreateTournament>,
) -> Result<&'static str, GenericError> {
    auth.assure_ownership()?;
    parts::create(db, fantasy_tournament_id, new.into_inner()).await?;
    Ok("Sub-tournament created")
}

#[openapi(tag = "Fantasy Tournament")]
#[delete("/fantasy-tournament/<fantasy_tournament_id>/sub/<sub_id>")]
pub(crate) async fn remove_sub_tournament(
    auth: TournamentAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    sub_id: i32,
) -> Result<&'static str, GenericError> {
    auth.assure_ownership()?;
    parts::remove(db, fantasy_tournament_id, sub_id).await?;
    Ok("Sub-tournament removed")
}
