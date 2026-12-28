use crate::authenticate;
use crate::error::UserError;
use crate::error::{GenericError, TournamentError};
use dto::{FantasyPick, FantasyPicks};
use itertools::Itertools;
use rocket::serde::json::Json;
use rocket::State;
use rocket_okapi::openapi;
use sea_orm::DatabaseConnection;
use service::dto::Division;
use service::dto::UserDataCombination;
use service::{dto, make_dto_user_attribute, SimpleFantasyTournament};
use std::collections::HashMap;
/// The last day whose results the user wants to see, if there is one.
fn results_until(user: &authenticate::UserAuthentication) -> Option<service::sea_orm::prelude::Date> {
    user.to_user_model().ok().and_then(|u| u.results_until)
}

#[openapi(tag = "Fantasy Tournament")]
#[get("/my-tournaments")]
pub(crate) async fn see_tournaments(
    db: &State<DatabaseConnection>,
    user: authenticate::UserAuthentication,
) -> Result<Json<Vec<SimpleFantasyTournament>>, GenericError> {
    let user_model = user.to_user_model()?;
    match service::get_users_fantasy_tournaments(db.inner(), user_model).await {
        Ok(tournaments) => Ok(Json(tournaments)),
        Err(_) => Err(TournamentError::NotFound("Tournament not found").into()),
    }
}

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<id>")]
pub(crate) async fn get_tournament(
    db: &State<DatabaseConnection>,
    auth: authenticate::UserAuthentication,
    id: i32,
) -> Result<Json<SimpleFantasyTournament>, GenericError> {
    if let Ok(model) = auth.to_user_model() {
        if model.admin {
            return match service::get_fantasy_tournament(db.inner(), id, Some(model.id)).await {
                Ok(Some(tournament)) => Ok(Json(tournament)),
                Ok(None) | Err(_) => Err(TournamentError::NotFound("Tournament not found").into()),
            };
        }
    }
    match service::get_fantasy_tournament(db.inner(), id, None).await {
        Ok(Some(tournament)) => Ok(Json(tournament)),
        Ok(None) | Err(_) => Err(TournamentError::NotFound("Tournament not found").into()),
    }
}

use rocket_okapi::okapi::schemars;
make_dto_user_attribute!(Score, i32);
#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<id>/users")]
pub(crate) async fn see_participants(
    db: &State<DatabaseConnection>,
    user: authenticate::UserAuthentication,
    id: i32,
) -> Result<Json<Vec<UserDataCombination<AttributeScore>>>, GenericError> {
    let all = service::get_user_participants_in_tournament(db.inner(), id);
    match service::pause::scope(db.inner(), results_until(&user), all).await {
        Ok(participants) => Ok(Json(
            participants
                .into_iter()
                .map(|u| UserDataCombination::<AttributeScore> {
                    user: u.user,
                    data: u.score.into(),
                })
                .collect_vec(),
        )),
        Err(_) => Err(UserError::InvalidUserId("Unknown user").into()),
    }
}

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<tournament_id>/user/<user_id>/picks/div/<division>/pick/<pick_slot>")]
pub(crate) async fn get_user_pick(
    db: &State<DatabaseConnection>,
    requester: authenticate::UserAuthentication,
    tournament_id: i32,
    user_id: i32,
    pick_slot: i32,
    division: Division,
) -> Result<Json<FantasyPick>, GenericError> {
    if requester.to_user_model()?.id != user_id {
        Err(UserError::NotPermitted("You are not permitted to view this pick").into())
    } else {
        match service::get_user_pick_in_tournament(
            db.inner(),
            user_id,
            tournament_id,
            pick_slot,
            division.into(),
        )
        .await
        {
            Ok(pick) => Ok(Json(pick)),
            Err(_) => Err(GenericError::NotFound("Pick not found")),
        }
    }
}
#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<tournament_id>/user/<user_id>/picks/div/<division>")]
pub(crate) async fn get_user_picks(
    db: &State<DatabaseConnection>,
    requester: authenticate::UserAuthentication,
    tournament_id: i32,
    user_id: i32,
    division: dto::Division,
) -> Result<Json<FantasyPicks>, GenericError> {
    let res = service::get_user_picks_in_tournament_division(
        db.inner(),
        requester.to_user_model()?.id,
        user_id,
        tournament_id,
        &division,
    )
    .await;
    //dbg!(&res);
    match res {
        Ok(picks) => Ok(Json(picks)),
        Err(_) => Err(UserError::InvalidUserId("Unknown user").into()),
    }
}

make_dto_user_attribute!(FantasyPick, Vec<FantasyPick>);
#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<tournament_id>/picks")]
pub(crate) async fn get_all_picks(
    db: &State<DatabaseConnection>,
    tournament_id: i32,
) -> Result<Json<Vec<UserDataCombination<AttributeFantasyPick>>>, GenericError> {
    let picks = service::get_all_user_picks_in_fantasy_tournament(db.inner(), tournament_id)
        .await
        .map_err(|_| UserError::InvalidUserId("Unknown user"))?;

    let mut map: HashMap<dto::User, AttributeFantasyPick> = HashMap::new();
    for pick in picks {
        if let Some(pick_things) = map.get_mut(&pick.0) {
            pick_things.0.push(pick.1);
        } else {
            map.insert(pick.0, AttributeFantasyPick(vec![pick.1]));
        }
    }

    Ok(Json(
        map.into_iter()
            .map(|(user_id, picks)| UserDataCombination {
                user: user_id,
                data: picks,
            })
            .collect_vec(),
    ))
}

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<tournament_id>/divisions")]
pub(crate) async fn get_divisions(
    db: &State<DatabaseConnection>,
    tournament_id: i32,
) -> Result<Json<Vec<dto::Division>>, GenericError> {
    match service::get_tournament_divisions(db.inner(), tournament_id).await {
        Ok(divisions) => Ok(Json(divisions)),
        Err(_) => Err(TournamentError::NotFound("Tournament not found").into()),
    }
}

#[openapi(tag = "User")]
#[get("/my-id")]
pub(crate) async fn get_my_id(user: authenticate::UserAuthentication) -> Result<Json<i32>, GenericError> {
    Ok(Json(user.to_user_model()?.id))
}

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<tournament_id>/max-picks")]
pub(crate) async fn get_max_picks(
    db: &State<DatabaseConnection>,
    tournament_id: i32,
) -> Result<Json<i32>, GenericError> {
    match service::max_picks(db.inner(), tournament_id).await {
        Ok(max_picks) => Ok(Json(max_picks)),
        Err(_) => Err(TournamentError::NotFound("Tournament not found").into()),
    }
}

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<tournament_id>/competitions?<past>")]
pub(crate) async fn get_competitions(
    db: &State<DatabaseConnection>,
    tournament_id: i32,
    past: Option<bool>,
) -> Result<Json<Vec<dto::Competition>>, GenericError> {
    Ok(Json(
        dto::Competition::all_in_fantasy_tournament(db.inner(), tournament_id, past.unwrap_or(false)).await?,
    ))
}
#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<tournament_id>/competition/<competition_id>/scores")]
pub(crate) async fn get_competition_scores(
    db: &State<DatabaseConnection>,
    user: authenticate::UserAuthentication,
    tournament_id: i32,
    competition_id: i32,
) -> Result<Json<Vec<UserDataCombination<service::dto::AttributeCompetitionScores>>>, GenericError> {
    let scores = dto::user_competition_scores(db.inner(), tournament_id, competition_id);
    service::pause::scope(db.inner(), results_until(&user), scores)
        .await
        .map(Json)
}

#[openapi(tag = "Pick Exchange")]
#[get("/fantasy-tournament/<tournament_id>/user/<user_id>/exchange_window")]
pub(crate) async fn get_exchange_window(
    db: &State<DatabaseConnection>,
    tournament_id: u32,
    user_id: u32,
) -> Result<Json<dto::ExchangeWindowStatus>, GenericError> {
    dto::ExchangeWindowStatus::new(db.inner(), user_id, tournament_id)
        .await
        .map(Json)
}

#[openapi(tag = "Fantasy Tournament")]
#[get("/fantasy-tournament/<tournament_id>/trade-log")]
pub(crate) async fn get_trade_log(db: &State<DatabaseConnection>, tournament_id: i32) -> Json<Vec<String>> {
    let db = db.inner();
    dto::PlayerTradesLog::get(db, tournament_id)
        .await
        .into_formatting(db)
        .await
        .into()
}

/// Upcoming PDGA events of the levels that give points
#[openapi(tag = "Competition")]
#[get("/upcoming-events")]
pub(crate) async fn get_upcoming_events(
    user: authenticate::UserAuthentication,
) -> Result<Json<service::calendar::Calendar>, GenericError> {
    user.to_user_model()?;
    Ok(Json(service::calendar::upcoming()))
}
