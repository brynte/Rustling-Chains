//! Seasons, bids, trades, chat, reports and players.

use crate::authenticate::{TournamentAuthentication, UserAuthentication};
use crate::error::GenericError;
use rocket::http::Header;
use rocket::response::Responder;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use serde::Deserialize;
use service::bids::{self, Bids, NewBid};
use service::career::{self, Career};
use service::chat::{self, Board, Chat};
use service::pause;
use service::profile::{self, Profile};
use service::registration::{self, Registered};
use service::report::{self, Report};
use service::season::{self, EndSeason, History, PartSettings, Season};
use service::trades::{self, NewOffer, Offer};
use service::{ics, portraits};

type Answer<T> = Result<Json<T>, GenericError>;
type Done = Result<&'static str, GenericError>;
type Db = State<DatabaseConnection>;

#[derive(Deserialize, JsonSchema)]
pub(crate) struct Text {
    text: String,
}

#[openapi(tag = "League")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/season")]
pub(crate) async fn get_season(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<Season> {
    let me = user.to_user_model()?;
    Ok(Json(
        pause::scope(
            db.inner(),
            me.results_until,
            season::show(db.inner(), fantasy_tournament_id),
        )
        .await?,
    ))
}

#[openapi(tag = "League")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/season", data = "<parts>")]
pub(crate) async fn set_season(
    auth: TournamentAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    parts: Json<Vec<PartSettings>>,
) -> Done {
    auth.assure_ownership()?;
    season::set_parts(db.inner(), fantasy_tournament_id, parts.into_inner()).await?;
    Ok("Saved")
}

/// Puts the standings in the history and starts again from zero
#[openapi(tag = "League")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/season/end", data = "<how>")]
pub(crate) async fn end_season(
    auth: TournamentAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    how: Json<EndSeason>,
) -> Done {
    auth.assure_ownership()?;
    season::end(db.inner(), fantasy_tournament_id, how.into_inner()).await?;
    Ok("The season is over")
}

#[openapi(tag = "League")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/history")]
pub(crate) async fn get_history(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<History> {
    let me = user.to_user_model()?;
    Ok(Json(
        pause::scope(
            db.inner(),
            me.results_until,
            season::history(db.inner(), fantasy_tournament_id),
        )
        .await?,
    ))
}

#[openapi(tag = "League")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/competition/<competition_id>/report")]
pub(crate) async fn get_report(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    competition_id: i32,
) -> Answer<Report> {
    let me = user.to_user_model()?;
    Ok(Json(
        pause::scope(
            db.inner(),
            me.results_until,
            report::show(db.inner(), fantasy_tournament_id, competition_id),
        )
        .await?,
    ))
}

/// Who plays in the next competition, as far as PDGA knows
#[openapi(tag = "League")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/registered")]
pub(crate) async fn get_registered(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<Option<Registered>> {
    user.to_user_model()?;
    Ok(Json(
        registration::for_next(db.inner(), fantasy_tournament_id).await?,
    ))
}

#[openapi(tag = "League")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/bids")]
pub(crate) async fn get_bids(user: UserAuthentication, db: &Db, fantasy_tournament_id: i32) -> Answer<Bids> {
    let me = user.to_user_model()?.id;
    Ok(Json(bids::show(db.inner(), fantasy_tournament_id, me).await?))
}

#[openapi(tag = "League")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/bids", data = "<new>")]
pub(crate) async fn place_bid(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    new: Json<NewBid>,
) -> Done {
    let me = user.to_user_model()?.id;
    bids::place(db.inner(), fantasy_tournament_id, me, new.into_inner()).await?;
    Ok("Saved")
}

#[openapi(tag = "League")]
#[delete("/fantasy-tournament/<fantasy_tournament_id>/bids/<bid_id>")]
pub(crate) async fn withdraw_bid(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    bid_id: i32,
) -> Done {
    let me = user.to_user_model()?.id;
    bids::withdraw(db.inner(), fantasy_tournament_id, me, bid_id).await?;
    Ok("Withdrawn")
}

#[openapi(tag = "League")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/trade-offers")]
pub(crate) async fn get_offers(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<Vec<Offer>> {
    let me = user.to_user_model()?.id;
    Ok(Json(trades::show(db.inner(), fantasy_tournament_id, me).await?))
}

#[openapi(tag = "League")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/trade-offers", data = "<new>")]
pub(crate) async fn offer_trade(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    new: Json<NewOffer>,
) -> Done {
    let me = user.to_user_model()?.id;
    trades::offer(db.inner(), fantasy_tournament_id, me, new.into_inner()).await?;
    Ok("Sent")
}

#[openapi(tag = "League")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/trade-offers/<offer_id>/<accept>")]
pub(crate) async fn answer_trade(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    offer_id: i32,
    accept: bool,
) -> Done {
    let me = user.to_user_model()?.id;
    trades::answer(db.inner(), fantasy_tournament_id, me, offer_id, accept).await?;
    Ok("Answered")
}

#[openapi(tag = "League")]
#[delete("/fantasy-tournament/<fantasy_tournament_id>/trade-offers/<offer_id>")]
pub(crate) async fn withdraw_trade(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    offer_id: i32,
) -> Done {
    let me = user.to_user_model()?.id;
    trades::withdraw(db.inner(), fantasy_tournament_id, me, offer_id).await?;
    Ok("Withdrawn")
}

/// The owner's notice, and how much is unread in the chat
#[openapi(tag = "League")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/board")]
pub(crate) async fn get_board(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
) -> Answer<Board> {
    let me = user.to_user_model()?;
    Ok(Json(
        chat::board(db.inner(), fantasy_tournament_id, me.id, me.admin).await?,
    ))
}

#[openapi(tag = "League")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/notice", data = "<new>")]
pub(crate) async fn set_notice(
    auth: TournamentAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    new: Json<Text>,
) -> Done {
    auth.assure_ownership()?;
    chat::set_notice(db.inner(), fantasy_tournament_id, &new.text).await?;
    Ok("Saved")
}

/// Marks it as read too
#[openapi(tag = "League")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/chat")]
pub(crate) async fn get_chat(user: UserAuthentication, db: &Db, fantasy_tournament_id: i32) -> Answer<Chat> {
    let me = user.to_user_model()?;
    Ok(Json(
        chat::show(db.inner(), fantasy_tournament_id, me.id, me.admin).await?,
    ))
}

#[openapi(tag = "League")]
#[post("/fantasy-tournament/<fantasy_tournament_id>/chat", data = "<new>")]
pub(crate) async fn write_chat(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    new: Json<Text>,
) -> Done {
    let me = user.to_user_model()?;
    chat::write(db.inner(), fantasy_tournament_id, me.id, me.admin, &new.text).await?;
    Ok("Sent")
}

#[openapi(tag = "League")]
#[delete("/fantasy-tournament/<fantasy_tournament_id>/chat/<message_id>")]
pub(crate) async fn remove_chat(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    message_id: i32,
) -> Done {
    let me = user.to_user_model()?;
    chat::remove(db.inner(), fantasy_tournament_id, me.id, me.admin, message_id).await?;
    Ok("Removed")
}

#[openapi(tag = "League")]
#[get("/fantasy-tournament/<fantasy_tournament_id>/player/<pdga_number>")]
pub(crate) async fn get_profile(
    user: UserAuthentication,
    db: &Db,
    fantasy_tournament_id: i32,
    pdga_number: i32,
) -> Answer<Profile> {
    let me = user.to_user_model()?;
    Ok(Json(
        pause::scope(
            db.inner(),
            me.results_until,
            profile::show(db.inner(), fantasy_tournament_id, pdga_number),
        )
        .await?,
    ))
}

/// How the disc golfer has done, according to StatMando. With a tournament,
/// only in its divisions
#[openapi(tag = "League")]
#[get("/player/<pdga_number>/career?<tournament>")]
pub(crate) async fn get_career(
    user: UserAuthentication,
    db: &Db,
    pdga_number: i32,
    tournament: Option<i32>,
) -> Answer<Career> {
    let me = user.to_user_model()?;
    Ok(Json(
        pause::scope(
            db.inner(),
            me.results_until,
            career::of(db.inner(), pdga_number, tournament),
        )
        .await?,
    ))
}

/// The secret address of the user's calendar
#[openapi(tag = "League")]
#[get("/my-calendar")]
pub(crate) async fn my_calendar(user: UserAuthentication, db: &Db) -> Answer<String> {
    Ok(Json(
        ics::address(db.inner(), user.to_user_model()?, false).await?,
    ))
}

/// A new address; the old one stops working
#[openapi(tag = "League")]
#[post("/my-calendar")]
pub(crate) async fn new_calendar(user: UserAuthentication, db: &Db) -> Answer<String> {
    Ok(Json(ics::address(db.inner(), user.to_user_model()?, true).await?))
}

#[derive(Responder)]
#[response(content_type = "text/calendar; charset=utf-8")]
pub(crate) struct Feed(String);

#[openapi(skip)]
#[get("/calendar/<token>/feed.ics")]
pub(crate) async fn calendar_feed(db: &Db, token: &str) -> Result<Feed, GenericError> {
    Ok(Feed(ics::feed(db.inner(), token).await?))
}

#[derive(Responder)]
pub(crate) struct Portrait {
    image: (rocket::http::ContentType, Vec<u8>),
    cache: Header<'static>,
}

#[openapi(skip)]
#[get("/player/<pdga_number>/image")]
pub(crate) async fn proxy_image(db: &Db, pdga_number: i32) -> Result<Portrait, rocket::http::Status> {
    use rocket::http::{ContentType, Status};
    let bytes = portraits::of(db.inner(), pdga_number)
        .await
        .ok_or(Status::NotFound)?;
    let kind = match bytes.as_slice() {
        [0x89, b'P', b'N', b'G', ..] => ContentType::PNG,
        [b'R', b'I', b'F', b'F', ..] => ContentType::WEBP,
        _ => ContentType::JPEG,
    };
    Ok(Portrait {
        image: (kind, bytes),
        cache: Header::new("Cache-Control", "public, max-age=604800"),
    })
}
