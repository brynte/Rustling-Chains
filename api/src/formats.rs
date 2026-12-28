//! The total, side games, matches, the guillotine, kept players, computer players
//! and notifications to phones.

use crate::authenticate::{TournamentAuthentication, UserAuthentication};
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use serde::Deserialize;
use service::computer::{self, Computers, Period};
use service::guillotine::{self, Guillotine};
use service::keepers::{self, Keepers};
use service::matches::{self, Matches};
use service::pause;
use service::progress::{self, Progress};
use service::push::{self, Subscription};
use service::sides::{self, Choice, Game, Sides};
use service::total::{self, Total};

type Answer<T> = Result<Json<T>, GenericError>;
type Done = Result<&'static str, GenericError>;
type Db = State<DatabaseConnection>;

/// The main tournament and its sub-tournaments together
#[openapi(tag = "Formats")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/total")]
pub(crate) async fn get_total(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<Total> {
    let me = user.to_user_model()?;
    Ok(Json(
        pause::scope(
            db.inner(),
            me.results_until,
            total::show(db.inner(), fantasy_tournament_id),
        )
        .await?,
    ))
}

/// Every participant's points from every disc golfer this season
#[openapi(tag = "Formats")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/progress")]
pub(crate) async fn get_progress(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<Progress> {
    let me = user.to_user_model()?;
    Ok(Json(
        pause::scope(
            db.inner(),
            me.results_until,
            progress::show(db.inner(), fantasy_tournament_id),
        )
        .await?,
    ))
}

#[openapi(tag = "Formats")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/sides")]
pub(crate) async fn get_sides(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<Sides> {
    let me = user.to_user_model()?;
    Ok(Json(
        pause::scope(
            db.inner(),
            me.results_until,
            sides::show(db.inner(), fantasy_tournament_id, me.id),
        )
        .await?,
    ))
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct SideChoice {
    competition_id: i32,
    game: Game,
    choice: Choice,
}

#[openapi(tag = "Formats")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/sides", data = "<new>")]
pub(crate) async fn choose_side(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    new: Json<SideChoice>,
) -> Done {
    let me = user.to_user_model()?.id;
    let SideChoice {
        competition_id,
        game,
        choice,
    } = new.into_inner();
    sides::choose(
        db.inner(),
        fantasy_tournament_id,
        competition_id,
        me,
        game,
        choice,
    )
    .await?;
    Ok("Saved")
}

#[openapi(tag = "Formats")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/matches")]
pub(crate) async fn get_matches(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<Matches> {
    let me = user.to_user_model()?;
    Ok(Json(
        pause::scope(
            db.inner(),
            me.results_until,
            matches::show(db.inner(), fantasy_tournament_id),
        )
        .await?,
    ))
}

#[openapi(tag = "Formats")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/guillotine")]
pub(crate) async fn get_guillotine(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<Guillotine> {
    let me = user.to_user_model()?;
    Ok(Json(
        pause::scope(
            db.inner(),
            me.results_until,
            guillotine::show(db.inner(), fantasy_tournament_id),
        )
        .await?,
    ))
}

/// The user's own, for the next season
#[openapi(tag = "Formats")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/keepers")]
pub(crate) async fn get_keepers(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<Keepers> {
    let me = user.to_user_model()?.id;
    Ok(Json(keepers::show(db.inner(), fantasy_tournament_id, me).await?))
}

#[openapi(tag = "Formats")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/keepers", data = "<players>")]
pub(crate) async fn set_keepers(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    players: Json<Vec<i32>>,
) -> Done {
    let me = user.to_user_model()?.id;
    keepers::choose(db.inner(), fantasy_tournament_id, me, players.into_inner()).await?;
    Ok("Saved")
}

#[openapi(tag = "Formats")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/computers")]
pub(crate) async fn get_computers(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<Computers> {
    user.to_user_model()?;
    Ok(Json(computer::show(db.inner(), fantasy_tournament_id).await?))
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct HowMany {
    count: usize,
}

#[openapi(tag = "Formats")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/computers", data = "<new>")]
pub(crate) async fn add_computers(
    auth: TournamentAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    new: Json<HowMany>,
) -> Done {
    auth.assure_ownership()?;
    computer::add(db.inner(), fantasy_tournament_id, new.count).await?;
    Ok("Added")
}

#[openapi(tag = "Formats")]
#[delete("/fantasy-tournament/<fantasy_tournament_id>/computers/<user_id>")]
pub(crate) async fn remove_computer(
    auth: TournamentAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    user_id: i32,
) -> Done {
    auth.assure_ownership()?;
    computer::remove(db.inner(), fantasy_tournament_id, user_id).await?;
    Ok("Removed")
}

/// Lets the computer play for the user between two days, or not any more
#[openapi(tag = "Formats")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/autopilot", data = "<period>")]
pub(crate) async fn set_autopilot(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    period: Json<Option<Period>>,
) -> Done {
    let me = user.to_user_model()?.id;
    computer::hand_over(db.inner(), fantasy_tournament_id, me, period.into_inner()).await?;
    Ok("Saved")
}

/// The server's public key, which a browser needs to subscribe
#[openapi(tag = "Formats")]
#[get("/push/key")]
pub(crate) async fn push_key(user: UserAuthentication, db: &Db) -> Answer<String> {
    user.to_user_model()?;
    Ok(Json(push::public_key(db.inner()).await?))
}

#[openapi(tag = "Formats")]
#[post("/push/subscribe", data = "<new>")]
pub(crate) async fn push_subscribe(user: UserAuthentication, db: &Db, new: Json<Subscription>) -> Done {
    let me = user.to_user_model()?.id;
    push::subscribe(db.inner(), me, new.into_inner()).await?;
    Ok("Saved")
}

#[derive(Deserialize, JsonSchema)]
pub(crate) struct Endpoint {
    endpoint: String,
}

/// The address is a secret of the browser, so it is enough to know it
#[openapi(tag = "Formats")]
#[post("/push/unsubscribe", data = "<old>")]
pub(crate) async fn push_unsubscribe(db: &Db, old: Json<Endpoint>) -> Done {
    push::unsubscribe(db.inner(), &old.endpoint).await?;
    Ok("Removed")
}
