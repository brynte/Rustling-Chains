//! The extra rules of a tournament, and the captains and jokers of its participants.

use crate::authenticate::{TournamentAuthentication, UserAuthentication};
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::lineup::{self, Choice, Lineup, Played};
use service::rules::{self, Rules};

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/rules")]
pub(crate) async fn get_rules(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
) -> Result<Json<Rules>, GenericError> {
    user.to_user_model()?;
    Ok(Json(rules::show(db.inner(), fantasy_tournament_id).await?))
}

#[openapi(tag = "Fantasy Tournament")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/rules", data = "<new>")]
pub(crate) async fn set_rules(
    auth: TournamentAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    new: Json<Rules>,
) -> Result<&'static str, GenericError> {
    auth.assure_ownership()?;
    rules::update(db.inner(), fantasy_tournament_id, new.into_inner()).await?;
    Ok("Saved")
}

/// The user's own captain and joker
#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/lineup")]
pub(crate) async fn get_lineup(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
) -> Result<Json<Lineup>, GenericError> {
    let me = user.to_user_model()?.id;
    Ok(Json(lineup::show(db.inner(), fantasy_tournament_id, me).await?))
}

#[openapi(tag = "Fantasy Tournament")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/lineup", data = "<new>")]
pub(crate) async fn set_lineup(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    new: Json<Choice>,
) -> Result<&'static str, GenericError> {
    let me = user.to_user_model()?.id;
    lineup::choose(db.inner(), fantasy_tournament_id, me, new.into_inner()).await?;
    Ok("Saved")
}

/// Everyone's captains and jokers in a competition that has started
#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/competition/<competition_id>/lineups")]
pub(crate) async fn get_lineups(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    competition_id: i32,
) -> Result<Json<Vec<Played>>, GenericError> {
    user.to_user_model()?;
    Ok(Json(
        lineup::played(db.inner(), fantasy_tournament_id, competition_id).await?,
    ))
}
