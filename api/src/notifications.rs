//! What the user should know: the state of their tournaments, and notifications.

use crate::authenticate::UserAuthentication;
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::notify::{self, Inbox, MailSettings};
use service::status::{self, TournamentStatus};

type Answer<T> = Result<Json<T>, GenericError>;
type Db = State<DatabaseConnection>;

#[openapi(tag = "User")]
#[get("/me/status")]
pub(crate) async fn my_status(user: UserAuthentication, db: &Db) -> Answer<Vec<TournamentStatus>> {
    Ok(Json(
        status::of_user(db.inner(), user.to_user_model()?.id).await?,
    ))
}

#[openapi(tag = "User")]
#[get("/fantasy-tournament/<id>/status")]
pub(crate) async fn my_tournament_status(
    user: UserAuthentication,
    db: &Db,
    id: i32,
) -> Answer<TournamentStatus> {
    Ok(Json(
        status::of_tournament(db.inner(), id, user.to_user_model()?.id).await?,
    ))
}

#[openapi(tag = "User")]
#[get("/me/notifications")]
pub(crate) async fn my_notifications(user: UserAuthentication, db: &Db) -> Answer<Inbox> {
    Ok(Json(notify::inbox(db, user.to_user_model()?.id).await?))
}

#[openapi(tag = "User")]
#[post("/me/notifications/read/<latest>")]
pub(crate) async fn read_notifications(
    user: UserAuthentication,
    db: &Db,
    latest: i32,
) -> Result<&'static str, GenericError> {
    notify::mark_read(db.inner(), user.to_user_model()?.id, latest).await?;
    Ok("Saved")
}

#[openapi(tag = "User")]
#[get("/me/mail-settings")]
pub(crate) async fn my_mail_settings(user: UserAuthentication) -> Answer<MailSettings> {
    Ok(Json(MailSettings::of(user.to_user_model()?)))
}

#[openapi(tag = "User")]
#[post("/me/mail-settings", data = "<new>")]
pub(crate) async fn set_my_mail_settings(
    user: UserAuthentication,
    db: &Db,
    new: Json<MailSettings>,
) -> Result<&'static str, GenericError> {
    notify::set_mail_settings(db.inner(), user.to_user_model()?, new.into_inner()).await?;
    Ok("Saved")
}
