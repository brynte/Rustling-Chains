//! Messages from the admins that pop up for everyone.

use crate::authenticate::{Admin, UserAuthentication};
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::serde::Deserialize;
use rocket::State;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::broadcast::{self, Sent};

type Db = State<DatabaseConnection>;
type Done = Result<&'static str, GenericError>;

#[openapi(tag = "Admin")]
#[get("/admin/broadcast")]
pub(crate) async fn admin_broadcasts(_admin: Admin, db: &Db) -> Result<Json<Vec<Sent>>, GenericError> {
    Ok(Json(broadcast::all(db.inner()).await?))
}

#[derive(Deserialize, JsonSchema)]
pub struct NewBroadcast {
    title: String,
    text: String,
}

#[openapi(tag = "Admin")]
#[post("/admin/broadcast", data = "<new>")]
pub(crate) async fn admin_send_broadcast(_admin: Admin, db: &Db, new: Json<NewBroadcast>) -> Done {
    broadcast::send(db.inner(), &new.title, &new.text).await?;
    Ok("Sent")
}

#[openapi(tag = "Admin")]
#[delete("/admin/broadcast/<id>")]
pub(crate) async fn admin_remove_broadcast(_admin: Admin, db: &Db, id: i32) -> Done {
    broadcast::remove(db.inner(), id).await?;
    Ok("Removed")
}

/// The user has read it
#[openapi(tag = "User")]
#[post("/me/broadcast/<id>/close")]
pub(crate) async fn close_broadcast(user: UserAuthentication, db: &Db, id: i32) -> Done {
    broadcast::close(db.inner(), user.to_user_model()?.id, id).await?;
    Ok("Saved")
}
