//! The scores while competitions are on.

use crate::authenticate::UserAuthentication;
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::live::{self, Live};

/// The competitions that are on, and what has changed in the scores
#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/live")]
pub(crate) async fn get_live(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
) -> Result<Json<Live>, GenericError> {
    user.to_user_model()?;
    Ok(Json(live::show(db.inner(), fantasy_tournament_id).await?))
}
