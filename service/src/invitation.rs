//! Invitations by e-mail, also to those who have no account, and a link for the
//! owner to share. Whoever opens a link and logs in gets an ordinary invitation.

use crate::account::{checked_email, new_token, site, token_hash};
use crate::admin::{begin, commit, db_error};
use crate::error::GenericError;
use crate::mail::Mailer;
use crate::parts;
use chrono::{DateTime, Duration, FixedOffset, Utc};
use entity::sea_orm_active_enums::FantasyTournamentInvitationStatus;
use entity::{fantasy_tournament, invitation, invite_link, user, user_in_fantasy_tournament};
use log::error;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::{Expr, Func, OnConflict};
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
};
use serde::Serialize;

type Result<T> = std::result::Result<T, GenericError>;

/// How long a link works.
const DAYS: i64 = 30;
// Anyone can register and make a tournament, so the mails are limited, per day
const PER_ADDRESS: u64 = 3;
const PER_USER: u64 = 30;
const IN_ALL: u64 = 150;

#[derive(Serialize, JsonSchema)]
pub struct Invitation {
    id: i32,
    email: String,
    sent: DateTime<FixedOffset>,
}

async fn require_room(db: &impl ConnectionTrait, inviter: i32, email: &str) -> Result<()> {
    let today = invitation::Entity::find()
        .filter(invitation::Column::CreatedAt.gt(Utc::now().fixed_offset() - Duration::days(1)));
    let to_address = today.clone().filter(
        Expr::expr(Func::lower(Expr::col((
            invitation::Entity,
            invitation::Column::Email,
        ))))
        .eq(email.to_lowercase()),
    );
    if to_address.count(db).await.map_err(db_error)? >= PER_ADDRESS {
        return Err(GenericError::Conflict(
            "That address has been sent several invitations today. Try again tomorrow",
        ));
    }
    let by_user = today
        .clone()
        .filter(invitation::Column::InvitedBy.eq(inviter))
        .count(db)
        .await
        .map_err(db_error)?;
    if by_user >= PER_USER || today.count(db).await.map_err(db_error)? >= IN_ALL {
        return Err(GenericError::Conflict(
            "Too many invitations have been mailed today. Try again tomorrow, or invite by username",
        ));
    }
    Ok(())
}

/// Someone who takes part, or has been asked already, stays as they are.
async fn invite_account(db: &impl ConnectionTrait, tournament_id: i32, user_id: i32) -> Result<()> {
    let pending = FantasyTournamentInvitationStatus::Pending;
    user_in_fantasy_tournament::Entity::insert(user_in_fantasy_tournament::ActiveModel {
        id: NotSet,
        fantasy_tournament_id: Set(tournament_id),
        user_id: Set(user_id),
        invitation_status: Set(pending.clone()),
    })
    .on_conflict(
        OnConflict::columns([
            user_in_fantasy_tournament::Column::UserId,
            user_in_fantasy_tournament::Column::FantasyTournamentId,
        ])
        .do_nothing()
        .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    user_in_fantasy_tournament::Entity::update_many()
        .set(user_in_fantasy_tournament::ActiveModel {
            invitation_status: Set(pending),
            ..Default::default()
        })
        .filter(user_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
        .filter(user_in_fantasy_tournament::Column::UserId.eq(user_id))
        .filter(
            user_in_fantasy_tournament::Column::InvitationStatus
                .eq(FantasyTournamentInvitationStatus::Declined),
        )
        .exec(db)
        .await
        .map_err(db_error)?;
    parts::sync(db, tournament_id).await
}

/// The answer does not tell whether the address has an account.
pub async fn send(
    db: &DatabaseConnection,
    tournament_id: i32,
    inviter: &user::Model,
    email: &str,
) -> Result<()> {
    let email = checked_email(email)?;
    parts::require_main(db, tournament_id).await?;
    let mailer = Mailer::from_env()
        .unwrap_or_else(|e| {
            error!("The mail settings are wrong: {e}");
            None
        })
        .ok_or(GenericError::BadRequest(
            "The server cannot send e-mail yet. Invite by username",
        ))?;
    let tournament = fantasy_tournament::Entity::find_by_id(tournament_id)
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::NotFound("No such tournament"))?;
    let now = Utc::now().fixed_offset();
    invitation::Entity::delete_many()
        .filter(invitation::Column::CreatedAt.lt(now - Duration::days(DAYS)))
        .exec(db)
        .await
        .map_err(db_error)?;
    require_room(db, inviter.id, &email).await?;

    let token = new_token();
    // Counted before it is sent, so that failures cannot be used to get past the limits
    let id = invitation::Entity::insert(invitation::ActiveModel {
        id: NotSet,
        token_hash: Set(token_hash(&token)),
        fantasy_tournament_id: Set(tournament_id),
        email: Set(email.clone()),
        invited_by: Set(inviter.id),
        created_at: Set(now),
        open: Set(true),
    })
    .exec(db)
    .await
    .map_err(db_error)?
    .last_insert_id;

    let text = format!(
        "Hi!\n\n{} has invited you to the tournament \"{}\" on Rustling Chains, a fantasy game \
         for disc golf.\n\nOpen this link to join. You can create an account there if you do not \
         have one:\n\n{}/#/invite/{token}\n\n\
         The link works for {DAYS} days. If you do not know who this is, ignore this mail.\n",
        inviter.name,
        tournament.name,
        site(),
    );
    if let Err(e) = mailer.send(&email, "Invitation to Rustling Chains", text).await {
        error!("Unable to mail an invitation: {e}");
        close(db, tournament_id, id).await?;
        return Err(GenericError::UnknownError(
            "The mail could not be sent. Check the address and try again",
        ));
    }
    // An earlier link to the same address is replaced
    invitation::Entity::update_many()
        .col_expr(invitation::Column::Open, Expr::value(false))
        .filter(invitation::Column::FantasyTournamentId.eq(tournament_id))
        .filter(invitation::Column::Email.eq(email.as_str()))
        .filter(invitation::Column::Id.ne(id))
        .exec(db)
        .await
        .map_err(db_error)?;
    // Those who have an account also find it on their first page
    let account = user::Entity::find()
        .filter(
            Expr::expr(Func::lower(Expr::col((user::Entity, user::Column::Email)))).eq(email.to_lowercase()),
        )
        .one(db)
        .await
        .map_err(db_error)?;
    if let Some(account) = account {
        invite_account(db, tournament_id, account.id).await?;
    }
    Ok(())
}

/// Those that have not been used, newest first.
pub async fn list(db: &impl ConnectionTrait, tournament_id: i32) -> Result<Vec<Invitation>> {
    Ok(invitation::Entity::find()
        .filter(invitation::Column::FantasyTournamentId.eq(tournament_id))
        .filter(invitation::Column::Open.eq(true))
        .filter(invitation::Column::CreatedAt.gt(Utc::now().fixed_offset() - Duration::days(DAYS)))
        .order_by_desc(invitation::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|i| Invitation {
            id: i.id,
            email: i.email,
            sent: i.created_at,
        })
        .collect())
}

/// The link stops working.
pub async fn close(db: &impl ConnectionTrait, tournament_id: i32, id: i32) -> Result<()> {
    invitation::Entity::update_many()
        .col_expr(invitation::Column::Open, Expr::value(false))
        .filter(invitation::Column::FantasyTournamentId.eq(tournament_id))
        .filter(invitation::Column::Id.eq(id))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

/// The link to share, which works any number of times until it is turned off.
#[derive(Serialize, JsonSchema)]
pub struct InviteLink {
    url: Option<String>,
}

pub async fn link(db: &impl ConnectionTrait, tournament_id: i32) -> Result<InviteLink> {
    let found = invite_link::Entity::find_by_id(tournament_id)
        .one(db)
        .await
        .map_err(db_error)?;
    Ok(InviteLink {
        url: found.map(|l| format!("{}/#/invite/{}", site(), l.token)),
    })
}

/// Makes one if there is none.
pub async fn make_link(db: &impl ConnectionTrait, tournament_id: i32) -> Result<()> {
    parts::require_main(db, tournament_id).await?;
    invite_link::Entity::insert(invite_link::ActiveModel {
        fantasy_tournament_id: Set(tournament_id),
        token: Set(new_token()),
    })
    .on_conflict(
        OnConflict::column(invite_link::Column::FantasyTournamentId)
            .do_nothing()
            .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    Ok(())
}

pub async fn remove_link(db: &impl ConnectionTrait, tournament_id: i32) -> Result<()> {
    invite_link::Entity::delete_by_id(tournament_id)
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

/// Someone who is logged in has opened a link.
pub async fn claim(db: &DatabaseConnection, token: &str, user_id: i32) -> Result<()> {
    let gone = GenericError::BadRequest("The invitation has expired or has been used. Ask for a new one");
    let txn = begin(db).await?;
    let shared = invite_link::Entity::find()
        .filter(invite_link::Column::Token.eq(token))
        .one(&txn)
        .await
        .map_err(db_error)?;
    if let Some(shared) = shared {
        invite_account(&txn, shared.fantasy_tournament_id, user_id).await?;
        return commit(txn).await;
    }
    let found = invitation::Entity::find()
        .filter(invitation::Column::TokenHash.eq(token_hash(token)))
        .filter(invitation::Column::Open.eq(true))
        .filter(invitation::Column::CreatedAt.gt(Utc::now().fixed_offset() - Duration::days(DAYS)))
        .one(&txn)
        .await
        .map_err(db_error)?;
    let Some(found) = found else {
        return Err(gone);
    };
    // Whoever closes it gets to use it, should two requests come at once
    let closed = invitation::Entity::update_many()
        .col_expr(invitation::Column::Open, Expr::value(false))
        .filter(invitation::Column::Id.eq(found.id))
        .filter(invitation::Column::Open.eq(true))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    if closed.rows_affected == 0 {
        return Err(gone);
    }
    invite_account(&txn, found.fantasy_tournament_id, user_id).await?;
    commit(txn).await
}
