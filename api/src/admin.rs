//! Endpoints for admins. Each takes [`Admin`], which only an admin's request can give.

use crate::authenticate::Admin;
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::admin;

type Db = State<DatabaseConnection>;
type Done = Result<&'static str, GenericError>;

#[openapi(tag = "Admin")]
#[get("/admin/overview")]
pub(crate) async fn admin_overview(_admin: Admin, db: &Db) -> Result<Json<admin::Overview>, GenericError> {
    admin::overview(db).await.map(Json)
}

#[openapi(tag = "Admin")]
#[get("/admin/tournament/<id>")]
pub(crate) async fn admin_tournament(
    _admin: Admin,
    db: &Db,
    id: i32,
) -> Result<Json<admin::TournamentDetails>, GenericError> {
    admin::tournament_details(db, id).await.map(Json)
}

#[openapi(tag = "Admin")]
#[post("/admin/user", data = "<user>")]
pub(crate) async fn admin_create_user(_admin: Admin, db: &Db, user: Json<admin::NewUser>) -> Done {
    admin::create_user(db, user.into_inner()).await?;
    Ok("Created")
}

#[openapi(tag = "Admin")]
#[post("/admin/user/<id>", data = "<user>")]
pub(crate) async fn admin_update_user(me: Admin, db: &Db, id: i32, user: Json<admin::UserSettings>) -> Done {
    admin::update_user(db, me.id(), id, user.into_inner()).await?;
    Ok("Saved")
}

#[openapi(tag = "Admin")]
#[delete("/admin/user/<id>")]
pub(crate) async fn admin_delete_user(me: Admin, db: &Db, id: i32) -> Done {
    admin::delete_user(db, me.id(), id).await?;
    Ok("Deleted")
}

#[openapi(tag = "Admin")]
#[post("/admin/user/<id>/logout")]
pub(crate) async fn admin_logout_user(_admin: Admin, db: &Db, id: i32) -> Done {
    admin::end_sessions(db.inner(), id).await?;
    Ok("Logged out")
}

#[openapi(tag = "Admin")]
#[post("/user/<user_id>/change_password", data = "<password>")]
pub(crate) async fn change_passsword(me: Admin, db: &Db, user_id: i32, password: Json<String>) -> Done {
    admin::set_password(db, me.id(), user_id, password.into_inner()).await?;
    Ok("Success!")
}

#[openapi(tag = "Admin")]
#[post("/admin/tournament/<id>", data = "<settings>")]
pub(crate) async fn admin_update_tournament(
    _admin: Admin,
    db: &Db,
    id: i32,
    settings: Json<admin::TournamentSettings>,
) -> Done {
    admin::update_tournament(db, id, settings.into_inner()).await?;
    Ok("Saved")
}

#[openapi(tag = "Admin")]
#[delete("/admin/tournament/<id>")]
pub(crate) async fn admin_delete_tournament(_admin: Admin, db: &Db, id: i32) -> Done {
    admin::delete_tournament(db, id).await?;
    Ok("Deleted")
}

#[openapi(tag = "Admin")]
#[post("/admin/tournament/<id>/member", data = "<member>")]
pub(crate) async fn admin_set_member(
    _admin: Admin,
    db: &Db,
    id: i32,
    member: Json<admin::SetMember>,
) -> Done {
    admin::set_member(db, id, member.into_inner()).await?;
    Ok("Saved")
}

#[openapi(tag = "Admin")]
#[delete("/admin/tournament/<id>/member/<user_id>")]
pub(crate) async fn admin_remove_member(_admin: Admin, db: &Db, id: i32, user_id: i32) -> Done {
    admin::remove_member(db, id, user_id).await?;
    Ok("Removed")
}

#[openapi(tag = "Admin")]
#[post("/admin/tournament/<id>/pick", data = "<pick>")]
pub(crate) async fn admin_set_pick(_admin: Admin, db: &Db, id: i32, pick: Json<admin::SetPick>) -> Done {
    admin::set_pick(db, id, pick.into_inner()).await?;
    Ok("Saved")
}

#[openapi(tag = "Admin")]
#[delete("/admin/tournament/<id>/pick/<pick_id>")]
pub(crate) async fn admin_remove_pick(_admin: Admin, db: &Db, id: i32, pick_id: i32) -> Done {
    admin::remove_pick(db, id, pick_id).await?;
    Ok("Removed")
}

#[openapi(tag = "Admin")]
#[post("/admin/competition/<id>", data = "<settings>")]
pub(crate) async fn admin_update_competition(
    _admin: Admin,
    db: &Db,
    id: i32,
    settings: Json<admin::CompetitionSettings>,
) -> Done {
    admin::update_competition(db, id, settings.into_inner()).await?;
    Ok("Saved")
}

#[openapi(tag = "Admin")]
#[delete("/admin/tournament/<id>/competition/<competition_id>")]
pub(crate) async fn admin_remove_competition(_admin: Admin, db: &Db, id: i32, competition_id: i32) -> Done {
    admin::remove_competition(db, id, competition_id).await?;
    Ok("Removed")
}

#[openapi(tag = "Admin")]
#[post("/admin/tournament/<id>/competition/<competition_id>/recalculate")]
pub(crate) async fn admin_recalculate(_admin: Admin, db: &Db, id: i32, competition_id: i32) -> Done {
    admin::recalculate(db, id, competition_id).await?;
    Ok("Recalculated")
}

#[openapi(tag = "Admin")]
#[post("/admin/tournament/<id>/score", data = "<score>")]
pub(crate) async fn admin_set_score(_admin: Admin, db: &Db, id: i32, score: Json<admin::SetScore>) -> Done {
    admin::set_score(db, id, score.into_inner()).await?;
    Ok("Saved")
}

#[openapi(tag = "Admin")]
#[delete("/admin/tournament/<id>/score/<score_id>")]
pub(crate) async fn admin_remove_score(_admin: Admin, db: &Db, id: i32, score_id: i32) -> Done {
    admin::remove_score(db, id, score_id).await?;
    Ok("Removed")
}
