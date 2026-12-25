use bcrypt::{hash, DEFAULT_COST};
use entity::prelude::*;
use entity::sea_orm_active_enums::{CompetitionStatus, FantasyTournamentInvitationStatus};
use entity::*;
use log::error;
use rand::distributions::Alphanumeric;
use rand::Rng;
use rocket::http::{Cookie, CookieJar};
use sea_orm::ActiveValue::*;
use sea_orm::{
    sea_query, ActiveModelTrait, ConnectionTrait, DatabaseConnection, EntityTrait, IntoActiveModel,
    ModelTrait,
};
use sea_orm::{ColumnTrait, QueryFilter};

use crate::admin::{begin, commit, db_error};
use crate::dto::traits::InsertCompetition;
use crate::error::{GenericError, InviteError};
use crate::{dto, query};

pub async fn generate_cookie(
    db: &DatabaseConnection,
    user_id: i32,
    cookies: &CookieJar<'_>,
) -> Result<(), GenericError> {
    let random_value: String = rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(30)
        .map(char::from)
        .collect();

    let user_cookie = user_cookies::ActiveModel {
        user_id: Set(user_id),
        cookie: Set(random_value.clone()),
    };
    UserCookies::insert(user_cookie)
        .exec(db)
        .await
        .map_err(|_| GenericError::UnknownError("unable to insert cookie in database"))?;

    #[cfg(debug_assertions)]
    let secure = false;
    #[cfg(not(debug_assertions))]
    let secure = true;

    let cookie: Cookie<'static> = Cookie::build(("auth".to_string(), random_value.clone()))
        .secure(secure)
        .build();

    cookies.add_private(cookie);
    Ok(())
}

pub async fn create_invite(
    db: &DatabaseConnection,
    receiver_name: String,
    fantasy_tournament_id: i32,
) -> Result<(), InviteError> {
    let invited_user = if let Ok(Some(u)) = crate::get_user_by_name(db, receiver_name).await {
        u
    } else {
        return Err(InviteError::UserNotFound);
    };
    let invite = user_in_fantasy_tournament::ActiveModel {
        id: NotSet,
        fantasy_tournament_id: Set(fantasy_tournament_id),
        user_id: Set(invited_user.id),
        invitation_status: Set(FantasyTournamentInvitationStatus::Pending),
    };

    if user_in_fantasy_tournament::Entity::insert(invite)
        .exec(db)
        .await
        .is_ok()
    {
        Ok(())
    } else {
        Err(InviteError::UserNotFound)
    }
}
pub async fn answer_invite(
    db: &DatabaseConnection,
    user: &user::Model,
    fantasy_tournament_id: i32,
    invitation_status: bool,
) -> Result<(), InviteError> {
    let mut invite = if let Ok(Some(i)) = UserInFantasyTournament::find()
        .filter(
            user_in_fantasy_tournament::Column::FantasyTournamentId
                .eq(fantasy_tournament_id)
                .and(user_in_fantasy_tournament::Column::UserId.eq(user.id)),
        )
        .one(db)
        .await
    {
        i.into_active_model()
    } else {
        return Err(InviteError::UserNotFound);
    };
    invite.invitation_status = Set(if invitation_status {
        FantasyTournamentInvitationStatus::Accepted
    } else {
        FantasyTournamentInvitationStatus::Declined
    });

    if invite.save(db).await.is_ok() {
        Ok(())
    } else {
        Err(InviteError::UserNotFound)
    }
}

/// Fetches each competition that is on, once, and saves its status, its results
/// and the scores they give in every tournament that has it.
pub async fn update_active_competitions(db: &DatabaseConnection) -> Result<(), GenericError> {
    for competition in query::competitions_to_update(db).await? {
        let id = competition.id;
        // A problem with one competition must not stop the others
        if let Err(e) = update_competition(db, competition).await {
            error!("Unable to update competition {id}: {e:#?}");
        }
    }
    Ok(())
}

async fn update_competition(db: &DatabaseConnection, model: competition::Model) -> Result<(), GenericError> {
    let id = model.id;
    let divisions = crate::divisions::of_competition(db, id, None).await?;
    let mut info = dto::CompetitionInfo::from_web_keeping_rounds(id as u32, &divisions).await?;
    let mut status: CompetitionStatus = info.status().into();
    if status == CompetitionStatus::Finished {
        // The final results must not be from up to an hour ago
        info = dto::CompetitionInfo::from_web(id as u32, &divisions).await?;
        status = info.status().into();
    }
    // Also the last time, when it has just finished
    let scored = model.status == CompetitionStatus::Running || status == CompetitionStatus::Running;

    let txn = begin(db).await?;
    info.save_round_scores(&txn).await?;
    commit(txn).await?;

    if scored {
        let tournaments = CompetitionInFantasyTournament::find()
            .filter(competition_in_fantasy_tournament::Column::CompetitionId.eq(id))
            .all(db)
            .await
            .map_err(db_error)?;
        for tournament in tournaments.into_iter().map(|t| t.fantasy_tournament_id) {
            let saved = async {
                let txn = begin(db).await?;
                info.save_user_scores(&txn, tournament as u32).await?;
                commit(txn).await
            };
            if let Err(e) = saved.await {
                error!("Unable to save scores of competition {id} in tournament {tournament}: {e:#?}");
            }
        }
    }

    // Last, so that a finished competition is tried again if something failed above
    if model.status != status {
        let mut model = model.into_active_model();
        if status == CompetitionStatus::Finished {
            model.ended_at = Set(Some(chrono::Utc::now().fixed_offset()));
        }
        model.status = Set(status);
        model.update(db).await.map_err(db_error)?;
    }
    Ok(())
}

pub async fn update_or_insert_many_player_round_scores(
    db: &impl ConnectionTrait,
    scores: Vec<player_round_score::ActiveModel>,
) -> Result<(), GenericError> {
    player_round_score::Entity::insert_many(scores)
        .on_conflict(
            sea_query::OnConflict::columns([
                player_round_score::Column::PdgaNumber,
                player_round_score::Column::CompetitionId,
                player_round_score::Column::Round,
            ])
            .update_columns([
                player_round_score::Column::Throws,
                player_round_score::Column::Placement,
            ])
            .to_owned(),
        )
        .exec(db)
        .await
        .map_err(|e| {
            error!("Unable to insert player scores into database: {:#?}", e);
            GenericError::UnknownError("Unable to insert player scores into database")
        })?;
    Ok(())
}

pub async fn insert_competition_in_fantasy(
    db: &impl ConnectionTrait,
    fantasy_tournament_id: u32,
    competition_id: u32,
    level: dto::CompetitionLevel,
) -> Result<(), GenericError> {
    let tournament = Some(fantasy_tournament_id as i32);
    let divisions = crate::divisions::of_competition(db, competition_id as i32, tournament).await?;
    match Competition::find_by_id(competition_id as i32)
        .one(db)
        .await
        .map_err(|_| GenericError::UnknownError("Internal error while trying to get competition"))?
    {
        Some(c) => {
            match c
                .find_related(CompetitionInFantasyTournament)
                .filter(
                    competition_in_fantasy_tournament::Column::FantasyTournamentId
                        .eq(fantasy_tournament_id as i32),
                )
                .one(db)
                .await
                .map_err(|_| {
                    GenericError::UnknownError(
                        "Internal db error while trying to find competition in fantasy tournament",
                    )
                })? {
                Some(_) => Err(GenericError::Conflict("Competition already added")),
                None => {
                    competition_in_fantasy_tournament::ActiveModel {
                        id: NotSet,
                        competition_id: Set(competition_id as i32),
                        fantasy_tournament_id: Set(fantasy_tournament_id as i32),
                        season_id: NotSet,
                    }
                    .save(db)
                    .await
                    .map_err(|_| {
                        GenericError::UnknownError(
                            "Unable to insert competition into fanatasy tournament due to unknown db error",
                        )
                    })?;
                    // The players' divisions are gone if the tournament that knew them was deleted
                    let competition = dto::CompetitionInfo::from_web(competition_id, &divisions).await?;
                    competition
                        .insert_players(db, Some(fantasy_tournament_id as i32))
                        .await?;
                    Ok(())
                }
            }
        }
        None => {
            let competition = dto::CompetitionInfo::from_web(competition_id, &divisions).await?;
            let level = dto::CompetitionLevel::for_event(&competition.name, level);
            competition.insert_in_db(db, level.into()).await?;

            competition.insert_in_fantasy(db, fantasy_tournament_id).await?;
            competition
                .insert_players(db, Some(fantasy_tournament_id as i32))
                .await?;
            Ok(())
        }
    }
}

pub async fn update_password(
    db: &impl ConnectionTrait,
    user_id: i32,
    new_password: String,
) -> Result<(), GenericError> {
    let hashed_password = hash(new_password, DEFAULT_COST).expect("hashing should work");
    let mut user = UserAuthentication::find_by_id(user_id)
        .one(db)
        .await
        .map_err(|_| GenericError::UnknownError("Unable to find user"))?
        .ok_or(GenericError::NotFound("User not found"))?
        .into_active_model();
    user.hashed_password = Set(hashed_password);
    user.save(db)
        .await
        .map_err(|_| GenericError::UnknownError("Unable to update password"))?;
    Ok(())
}
