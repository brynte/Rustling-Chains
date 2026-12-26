//! The bulletin board that all users share.

use crate::authenticate::{Admin, UserAuthentication};
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::serde::Deserialize;
use rocket::State;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::forum::{self, Posts, Thread, What};

type Db = State<DatabaseConnection>;
type Done = Result<&'static str, GenericError>;

/// Sorted as hot, new or top
#[openapi(tag = "Forum")]
#[get("/forum?<sort>&<topic>&<page>")]
pub(crate) async fn forum_posts(
    user: UserAuthentication,
    db: &Db,
    sort: Option<&str>,
    topic: Option<&str>,
    page: Option<u32>,
) -> Result<Json<Posts>, GenericError> {
    let me = user.to_user_model()?.id;
    let sort = sort.unwrap_or("hot");
    Ok(Json(
        forum::list(db.inner(), me, sort, topic, page.unwrap_or(0)).await?,
    ))
}

#[derive(Deserialize, JsonSchema)]
pub struct NewPost {
    topic: String,
    title: String,
    text: String,
    /// Empty for none
    link: String,
}

#[openapi(tag = "Forum")]
#[post("/forum", data = "<new>")]
pub(crate) async fn write_forum_post(user: UserAuthentication, db: &Db, new: Json<NewPost>) -> Done {
    let me = user.to_user_model()?.id;
    forum::write(db.inner(), me, &new.topic, &new.title, &new.text, &new.link).await?;
    Ok("Posted")
}

/// Marks it as seen too
#[openapi(tag = "Forum")]
#[get("/forum/post/<id>")]
pub(crate) async fn forum_thread(
    user: UserAuthentication,
    db: &Db,
    id: i32,
) -> Result<Json<Thread>, GenericError> {
    Ok(Json(forum::show(db.inner(), user.to_user_model()?.id, id).await?))
}

#[derive(Deserialize, JsonSchema)]
pub struct NewComment {
    text: String,
    /// The comment that it answers
    parent: Option<i32>,
}

#[openapi(tag = "Forum")]
#[post("/forum/post/<id>/comment", data = "<new>")]
pub(crate) async fn write_forum_comment(
    user: UserAuthentication,
    db: &Db,
    id: i32,
    new: Json<NewComment>,
) -> Done {
    forum::comment(db.inner(), user.to_user_model()?.id, id, new.parent, &new.text).await?;
    Ok("Sent")
}

#[derive(Deserialize, JsonSchema)]
pub struct Edited {
    text: String,
}

#[openapi(tag = "Forum")]
#[post("/forum/post/<id>", data = "<new>")]
pub(crate) async fn edit_forum_post(user: UserAuthentication, db: &Db, id: i32, new: Json<Edited>) -> Done {
    forum::edit(db.inner(), user.to_user_model()?.id, What::Post, id, &new.text).await?;
    Ok("Saved")
}

#[openapi(tag = "Forum")]
#[post("/forum/comment/<id>", data = "<new>")]
pub(crate) async fn edit_forum_comment(
    user: UserAuthentication,
    db: &Db,
    id: i32,
    new: Json<Edited>,
) -> Done {
    forum::edit(db.inner(), user.to_user_model()?.id, What::Comment, id, &new.text).await?;
    Ok("Saved")
}

#[openapi(tag = "Forum")]
#[delete("/forum/post/<id>")]
pub(crate) async fn remove_forum_post(user: UserAuthentication, db: &Db, id: i32) -> Done {
    let me = user.to_user_model()?;
    forum::remove(db.inner(), me.id, me.admin, What::Post, id).await?;
    Ok("Removed")
}

#[openapi(tag = "Forum")]
#[delete("/forum/comment/<id>")]
pub(crate) async fn remove_forum_comment(user: UserAuthentication, db: &Db, id: i32) -> Done {
    let me = user.to_user_model()?;
    forum::remove(db.inner(), me.id, me.admin, What::Comment, id).await?;
    Ok("Removed")
}

#[derive(Deserialize, JsonSchema)]
pub struct Vote {
    /// 1, -1 or 0 to take it back
    value: i32,
}

#[openapi(tag = "Forum")]
#[post("/forum/post/<id>/vote", data = "<vote>")]
pub(crate) async fn vote_forum_post(user: UserAuthentication, db: &Db, id: i32, vote: Json<Vote>) -> Done {
    forum::vote(db.inner(), user.to_user_model()?.id, What::Post, id, vote.value).await?;
    Ok("Saved")
}

#[openapi(tag = "Forum")]
#[post("/forum/comment/<id>/vote", data = "<vote>")]
pub(crate) async fn vote_forum_comment(user: UserAuthentication, db: &Db, id: i32, vote: Json<Vote>) -> Done {
    forum::vote(
        db.inner(),
        user.to_user_model()?.id,
        What::Comment,
        id,
        vote.value,
    )
    .await?;
    Ok("Saved")
}

#[derive(Deserialize, JsonSchema)]
pub struct Moderation {
    pinned: bool,
    locked: bool,
}

#[openapi(tag = "Forum")]
#[post("/forum/post/<id>/moderate", data = "<new>")]
pub(crate) async fn moderate_forum_post(_admin: Admin, db: &Db, id: i32, new: Json<Moderation>) -> Done {
    forum::moderate(db.inner(), id, new.pinned, new.locked).await?;
    Ok("Saved")
}
