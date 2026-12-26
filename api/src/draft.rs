//! The draft of a tournament. Its owner starts and controls it.

use crate::authenticate::{TournamentAuthentication, UserAuthentication};
use crate::error::GenericError;
use rocket::serde::json::Json;
use rocket::serde::Deserialize;
use rocket::State;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::draft::{self, Action, DraftPage, StartDraft};
use service::draft_plan::{self, NewPlan};
use service::pool::{self, PoolPlayer};

type Answer<T> = Result<Json<T>, GenericError>;
type Done = Result<&'static str, GenericError>;
type Db = State<DatabaseConnection>;

#[openapi(tag = "Draft")]
#[get("/fantasy-tournament/<id>/draft")]
pub(crate) async fn get_draft(user: UserAuthentication, db: &Db, id: i32) -> Answer<DraftPage> {
    Ok(Json(draft::show(db.inner(), id, user.to_user_model()?.id).await?))
}

#[openapi(tag = "Draft")]
#[get("/fantasy-tournament/<id>/draft/players")]
pub(crate) async fn get_draft_players(user: UserAuthentication, db: &Db, id: i32) -> Answer<Vec<PoolPlayer>> {
    user.to_user_model()?;
    Ok(Json(draft::players(db.inner(), id).await?))
}

/// Adds everyone who has played in an event to those who can be picked
#[openapi(tag = "Draft")]
#[post("/fantasy-tournament/<id>/draft/players/<event>")]
pub(crate) async fn add_draft_players(
    auth: TournamentAuthentication,
    db: &Db,
    id: i32,
    event: u32,
) -> Result<String, GenericError> {
    auth.assure_ownership()?;
    let count = pool::add_from_event(db, id, event).await?;
    Ok(format!("{count} players"))
}

#[openapi(tag = "Draft")]
#[post("/fantasy-tournament/<id>/draft/start", data = "<new>")]
pub(crate) async fn start_draft(
    auth: TournamentAuthentication,
    db: &Db,
    id: i32,
    new: Json<StartDraft>,
) -> Done {
    auth.assure_ownership()?;
    draft::start(db, id, new.into_inner()).await?;
    Ok("Started")
}

/// Starts it at the given time instead
#[openapi(tag = "Draft")]
#[post("/fantasy-tournament/<id>/draft/plan", data = "<new>")]
pub(crate) async fn plan_draft(auth: TournamentAuthentication, db: &Db, id: i32, new: Json<NewPlan>) -> Done {
    auth.assure_ownership()?;
    draft_plan::save(db, id, new.into_inner()).await?;
    Ok("Planned")
}

/// With the settings of the plan, whatever the time is
#[openapi(tag = "Draft")]
#[post("/fantasy-tournament/<id>/draft/plan/start")]
pub(crate) async fn start_planned_draft(auth: TournamentAuthentication, db: &Db, id: i32) -> Done {
    auth.assure_ownership()?;
    draft_plan::start_now(db, id).await?;
    Ok("Started")
}

#[openapi(tag = "Draft")]
#[delete("/fantasy-tournament/<id>/draft/plan")]
pub(crate) async fn remove_draft_plan(auth: TournamentAuthentication, db: &Db, id: i32) -> Done {
    auth.assure_ownership()?;
    draft_plan::remove(db, id).await?;
    Ok("Removed")
}

#[derive(Deserialize, JsonSchema)]
pub struct Choice {
    pdga_number: i32,
    /// For someone who plays in several of them
    #[serde(default)]
    division: Option<service::dto::Division>,
    /// Which of the draft's rosters, when it fills several
    #[serde(default)]
    roster: usize,
    /// The first bid in an auction
    bid: Option<i32>,
}

/// Picks a player, or puts them up in an auction
#[openapi(tag = "Draft")]
#[post("/fantasy-tournament/<id>/draft/pick", data = "<choice>")]
pub(crate) async fn draft_pick(user: UserAuthentication, db: &Db, id: i32, choice: Json<Choice>) -> Done {
    let action = Action::Choose {
        user: user.to_user_model()?.id,
        player: choice.pdga_number,
        division: choice.division,
        roster: choice.roster,
        bid: choice.bid.unwrap_or(1),
    };
    draft::act(db, id, action).await?;
    Ok("Picked")
}

#[derive(Deserialize, JsonSchema)]
pub struct Bid {
    pdga_number: i32,
    amount: i32,
}

#[openapi(tag = "Draft")]
#[post("/fantasy-tournament/<id>/draft/bid", data = "<bid>")]
pub(crate) async fn draft_bid(user: UserAuthentication, db: &Db, id: i32, bid: Json<Bid>) -> Done {
    let action = Action::Bid {
        user: user.to_user_model()?.id,
        player: bid.pdga_number,
        amount: bid.amount,
    };
    draft::act(db, id, action).await?;
    Ok("Bid")
}

/// The players that are picked first when the time runs out
#[openapi(tag = "Draft")]
#[post("/fantasy-tournament/<id>/draft/wishes", data = "<players>")]
pub(crate) async fn set_draft_wishes(
    user: UserAuthentication,
    db: &Db,
    id: i32,
    players: Json<Vec<i32>>,
) -> Done {
    draft::set_wishes(db.inner(), id, user.to_user_model()?.id, players.into_inner()).await?;
    Ok("Saved")
}

#[derive(Deserialize, JsonSchema)]
pub struct NoteText {
    /// Empty to remove the comment
    text: String,
}

/// The user's own comment on a player, which nobody else sees
#[openapi(tag = "Draft")]
#[post("/fantasy-tournament/<id>/draft/note/<pdga_number>", data = "<note>")]
pub(crate) async fn set_draft_note(
    user: UserAuthentication,
    db: &Db,
    id: i32,
    pdga_number: i32,
    note: Json<NoteText>,
) -> Done {
    let me = user.to_user_model()?.id;
    service::draft_notes::set(db.inner(), id, me, pdga_number, &note.text).await?;
    Ok("Saved")
}

/// `action` is pause, resume, undo, hurry or cancel
#[openapi(tag = "Draft")]
#[post("/fantasy-tournament/<id>/draft/control/<action>")]
pub(crate) async fn control_draft(auth: TournamentAuthentication, db: &Db, id: i32, action: &str) -> Done {
    auth.assure_ownership()?;
    let action = match action {
        "pause" => Action::Pause,
        "resume" => Action::Resume,
        "undo" => Action::Undo,
        "hurry" => Action::Hurry,
        "cancel" => {
            draft::cancel(db, id).await?;
            return Ok("Cancelled");
        }
        _ => return Err(GenericError::BadRequest("No such action")),
    };
    draft::act(db, id, action).await?;
    Ok("Done")
}
