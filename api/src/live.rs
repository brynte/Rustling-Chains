//! The scores while competitions are on.

use crate::authenticate::UserAuthentication;
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use serde::Deserialize;
use service::board::{self, Board};
use service::live::{self, Live};
use service::pause::{self, Weeks};
use service::sea_orm::prelude::Date;

/// The competitions that are on, and what has changed in the scores
#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/live")]
pub(crate) async fn get_live(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
) -> Result<Json<Live>, GenericError> {
    let me = user.to_user_model()?;
    Ok(Json(
        pause::scope(
            db.inner(),
            me.results_until,
            live::show(db.inner(), fantasy_tournament_id),
        )
        .await?,
    ))
}

/// The results of a competition hole by hole, in the divisions of the tournament
#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/competition/<competition_id>/board")]
pub(crate) async fn get_score_board(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    competition_id: i32,
) -> Result<Json<Board>, GenericError> {
    let me = user.to_user_model()?;
    let board = board::show(db.inner(), fantasy_tournament_id, competition_id);
    Ok(Json(pause::scope(db.inner(), me.results_until, board).await?))
}

/// The weeks that the user can choose between, and what is chosen
#[openapi(tag = "User")]
#[get("/me/results")]
pub(crate) async fn my_results(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
) -> Result<Json<Weeks>, GenericError> {
    Ok(Json(pause::show(db.inner(), user.to_user_model()?).await?))
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct Until {
    /// The last day whose results are shown; none for all
    until: Option<Date>,
}

#[openapi(tag = "User")]
#[post("/me/results", data = "<new>")]
pub(crate) async fn set_my_results(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    new: Json<Until>,
) -> Result<&'static str, GenericError> {
    pause::set_until(db.inner(), user.to_user_model()?.id, new.until).await?;
    Ok("Saved")
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct FromStart {
    from_start: bool,
}

/// Whether results open before the first hole and not live
#[openapi(tag = "User")]
#[post("/me/results/from-start", data = "<new>")]
pub(crate) async fn set_my_results_from_start(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    new: Json<FromStart>,
) -> Result<&'static str, GenericError> {
    pause::set_from_start(db.inner(), user.to_user_model()?.id, new.from_start).await?;
    Ok("Saved")
}
