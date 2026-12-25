//! What the placements are worth in a tournament.

use crate::authenticate::{TournamentAuthentication, UserAuthentication};
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::scoring::{self, Scoring, TournamentScoring};

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/scoring")]
pub(crate) async fn get_scoring(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
) -> Result<Json<TournamentScoring>, GenericError> {
    user.to_user_model()?;
    Ok(Json(scoring::show(db.inner(), fantasy_tournament_id).await?))
}

#[openapi(tag = "Fantasy Tournament")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/scoring", data = "<new>")]
pub(crate) async fn set_scoring(
    auth: TournamentAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    new: Json<Scoring>,
) -> Result<&'static str, GenericError> {
    auth.assure_ownership()?;
    scoring::update(db, fantasy_tournament_id, new.into_inner()).await?;
    Ok("Points saved")
}
