//! Invitations by e-mail and by link.

use crate::authenticate::{TournamentAuthentication, UserAuthentication};
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::serde::Deserialize;
use rocket::State;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::invitation::{self, Invitation, InviteLink};

type Done = Result<&'static str, GenericError>;

#[derive(Deserialize, JsonSchema)]
pub struct InviteEmail {
    email: String,
}

#[openapi(tag = "Fantasy Tournament")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/invitations", data = "<to>")]
pub(crate) async fn invite_by_email(
    auth: TournamentAuthentication,
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    to: Json<InviteEmail>,
) -> Done {
    auth.assure_ownership()?;
    invitation::send(db, fantasy_tournament_id, user.to_user_model()?, &to.email).await?;
    Ok("Sent")
}

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/invitations")]
pub(crate) async fn get_invitations(
    auth: TournamentAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
) -> Result<Json<Vec<Invitation>>, GenericError> {
    auth.assure_ownership()?;
    Ok(Json(invitation::list(db.inner(), fantasy_tournament_id).await?))
}

#[openapi(tag = "Fantasy Tournament")]
#[delete("/fantasy-tournament/<fantasy_tournament_id>/invitations/<id>")]
pub(crate) async fn withdraw_invitation(
    auth: TournamentAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
    id: i32,
) -> Done {
    auth.assure_ownership()?;
    invitation::close(db.inner(), fantasy_tournament_id, id).await?;
    Ok("Withdrawn")
}

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/invite-link")]
pub(crate) async fn get_invite_link(
    auth: TournamentAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
) -> Result<Json<InviteLink>, GenericError> {
    auth.assure_ownership()?;
    Ok(Json(invitation::link(db.inner(), fantasy_tournament_id).await?))
}

#[openapi(tag = "Fantasy Tournament")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/invite-link")]
pub(crate) async fn make_invite_link(
    auth: TournamentAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
) -> Done {
    auth.assure_ownership()?;
    invitation::make_link(db.inner(), fantasy_tournament_id).await?;
    Ok("Made")
}

#[openapi(tag = "Fantasy Tournament")]
#[delete("/fantasy-tournament/<fantasy_tournament_id>/invite-link")]
pub(crate) async fn remove_invite_link(
    auth: TournamentAuthentication,
    db: &State<DatabaseConnection>,
    fantasy_tournament_id: i32,
) -> Done {
    auth.assure_ownership()?;
    invitation::remove_link(db.inner(), fantasy_tournament_id).await?;
    Ok("Removed")
}

/// Turns a mailed or shared link into an invitation for the user
#[openapi(tag = "User")]
#[post("/invitation/<token>")]
pub(crate) async fn claim_invitation(
    user: UserAuthentication,
    db: &State<DatabaseConnection>,
    token: &str,
) -> Done {
    invitation::claim(db, token, user.to_user_model()?.id).await?;
    Ok("Invited")
}
