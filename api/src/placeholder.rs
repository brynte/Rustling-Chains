//! Competitions that are not in PDGA's calendar yet, kept by the tournament's owner.

use crate::authenticate::TournamentAuthentication;
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::dto::forms::AddCompetition;
use service::placeholder::{self, NewPlaceholder};

type Done = Result<&'static str, GenericError>;
type Db = State<DatabaseConnection>;

#[openapi(tag = "Fantasy Tournament")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/placeholder", data = "<new>")]
pub(crate) async fn add_placeholder(
    auth: TournamentAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    new: Json<NewPlaceholder>,
) -> Done {
    auth.assure_ownership()?;
    placeholder::create(db, fantasy_tournament_id, new.into_inner()).await?;
    Ok("Placeholder added")
}

#[openapi(tag = "Fantasy Tournament")]
#[post(
    "/fantasy-tournament/<fantasy_tournament_id>/placeholder/<id>/connect",
    data = "<to>"
)]
pub(crate) async fn connect_placeholder(
    auth: TournamentAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    id: i32,
    to: Json<AddCompetition>,
) -> Done {
    auth.assure_ownership()?;
    let to = to.into_inner();
    placeholder::connect(db, fantasy_tournament_id, id, to.competition_id, to.level).await?;
    Ok("Placeholder connected")
}

#[openapi(tag = "Fantasy Tournament")]
#[delete("/fantasy-tournament/<fantasy_tournament_id>/placeholder/<id>")]
pub(crate) async fn remove_placeholder(
    auth: TournamentAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    id: i32,
) -> Done {
    auth.assure_ownership()?;
    placeholder::remove(db, fantasy_tournament_id, id).await?;
    Ok("Placeholder removed")
}
