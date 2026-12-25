//! Ready-made lists of competitions: everyone can see them, admins make them.

use crate::authenticate::{Admin, UserAuthentication};
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::competition_list::{self, CompetitionList, NewInList};

type Db = State<DatabaseConnection>;
type Done = Result<&'static str, GenericError>;

#[openapi(tag = "Competition lists")]
#[get("/competition-lists")]
pub(crate) async fn competition_lists(
    user: UserAuthentication,
    db: &Db,
) -> Result<Json<Vec<CompetitionList>>, GenericError> {
    user.to_user_model()?;
    competition_list::all(db.inner()).await.map(Json)
}

#[openapi(tag = "Competition lists")]
#[post("/admin/competition-list", data = "<name>")]
pub(crate) async fn create_competition_list(_admin: Admin, db: &Db, name: Json<String>) -> Done {
    competition_list::save(db, None, &name).await?;
    Ok("Created")
}

#[openapi(tag = "Competition lists")]
#[post("/admin/competition-list/<id>", data = "<name>")]
pub(crate) async fn rename_competition_list(_admin: Admin, db: &Db, id: i32, name: Json<String>) -> Done {
    competition_list::save(db, Some(id), &name).await?;
    Ok("Saved")
}

/// Tournaments keep what they have got from it
#[openapi(tag = "Competition lists")]
#[delete("/admin/competition-list/<id>")]
pub(crate) async fn delete_competition_list(_admin: Admin, db: &Db, id: i32) -> Done {
    competition_list::delete(db.inner(), id).await?;
    Ok("Deleted")
}

#[openapi(tag = "Competition lists")]
#[post("/admin/competition-list/<id>/competition", data = "<new>")]
pub(crate) async fn add_to_competition_list(_admin: Admin, db: &Db, id: i32, new: Json<NewInList>) -> Done {
    competition_list::add(db, id, new.into_inner()).await?;
    Ok("Added")
}

#[openapi(tag = "Competition lists")]
#[delete("/admin/competition-list/<id>/competition/<listed>")]
pub(crate) async fn remove_from_competition_list(_admin: Admin, db: &Db, id: i32, listed: i32) -> Done {
    competition_list::remove(db.inner(), id, listed).await?;
    Ok("Removed")
}
