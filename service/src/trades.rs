//! Participants who trade players with each other: one offers, the other accepts.

use crate::admin::{begin, commit, db_error};
use crate::deals::{named, pairs, player_names, require_member, require_quiet, swap, user_names, Named};
use crate::error::GenericError;
use crate::notify::{tell, News};
use crate::rules;
use crate::status::full_name;
use chrono::{DateTime, Utc};
use entity::{fantasy_tournament, trade_offer, user};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

type Result<T> = std::result::Result<T, GenericError>;

const MOST_PLAYERS: usize = 10;
const MOST_OPEN: usize = 20;
const LONGEST: usize = 300;
const SHOWN: u64 = 30;

#[derive(Serialize, JsonSchema, Debug)]
pub struct Offer {
    id: i32,
    from: Named,
    to: Named,
    /// What `from` gives and wants
    gives: Vec<Named>,
    wants: Vec<Named>,
    message: String,
    /// open, accepted, declined, withdrawn
    status: String,
    created_at: DateTime<Utc>,
    decided_at: Option<DateTime<Utc>>,
}

#[derive(Deserialize, JsonSchema, Debug)]
pub struct NewOffer {
    pub to: i32,
    pub gives: Vec<i32>,
    pub wants: Vec<i32>,
    #[serde(default)]
    pub message: String,
}

fn list(json: &str) -> Vec<i32> {
    serde_json::from_str(json).unwrap_or_default()
}

async fn tournament(db: &impl ConnectionTrait, id: i32) -> Result<fantasy_tournament::Model> {
    crate::whole::require_own(db, id).await?;
    let t = rules::find(db, id).await?;
    if !rules::of(&t).trades {
        return Err(GenericError::Conflict(
            "Participants cannot trade with each other in this tournament",
        ));
    }
    Ok(t)
}

/// The open offers from and to the user, and everyone's trades that were made.
pub async fn show(db: &impl ConnectionTrait, id: i32, user: i32) -> Result<Vec<Offer>> {
    let find = trade_offer::Entity::find().filter(trade_offer::Column::FantasyTournamentId.eq(id));
    let mut all = find
        .clone()
        .filter(trade_offer::Column::Status.eq("open"))
        .filter(
            Condition::any()
                .add(trade_offer::Column::FromUser.eq(user))
                .add(trade_offer::Column::ToUser.eq(user)),
        )
        .order_by_desc(trade_offer::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?;
    all.extend(
        find.filter(trade_offer::Column::Status.eq("accepted"))
            .order_by_desc(trade_offer::Column::DecidedAt)
            .limit(SHOWN)
            .all(db)
            .await
            .map_err(db_error)?,
    );
    let users = user_names(db, all.iter().flat_map(|o| [o.from_user, o.to_user])).await?;
    let ids: Vec<i32> = all
        .iter()
        .flat_map(|o| [list(&o.gives), list(&o.wants)].concat())
        .collect();
    let players = player_names(db, ids).await?;
    let named_list = |json: &str| list(json).into_iter().map(|p| named(&players, p)).collect();
    Ok(all
        .into_iter()
        .map(|o| Offer {
            from: named(&users, o.from_user),
            to: named(&users, o.to_user),
            gives: named_list(&o.gives),
            wants: named_list(&o.wants),
            // Between the two of them
            message: if [o.from_user, o.to_user].contains(&user) {
                o.message
            } else {
                String::new()
            },
            id: o.id,
            status: o.status,
            created_at: o.created_at.with_timezone(&Utc),
            decided_at: o.decided_at.map(|d| d.with_timezone(&Utc)),
        })
        .collect())
}

async fn news(
    db: &impl ConnectionTrait,
    t: &fantasy_tournament::Model,
    to: i32,
    key: String,
    title: String,
    body: String,
) -> Result<()> {
    let mail = user::Entity::find_by_id(to)
        .one(db)
        .await
        .map_err(db_error)?
        .is_some_and(|u| u.email_deals);
    tell(db, to, t.id, News { key, title, body }, mail).await
}

async fn listed(db: &impl ConnectionTrait, players: &[i32]) -> Result<String> {
    let names = player_names(db, players.iter().copied()).await?;
    let names: Vec<String> = players.iter().map(|p| named(&names, *p).name).collect();
    Ok(names.join(", "))
}

pub async fn offer(db: &DatabaseConnection, id: i32, from: i32, new: NewOffer) -> Result<()> {
    let txn = begin(db).await?;
    let t = tournament(&txn, id).await?;
    require_member(&txn, id, from).await?;
    require_member(&txn, id, new.to).await?;
    crate::draft::require_none(&txn, id).await?;
    if new.to == from {
        return Err(GenericError::BadRequest("You cannot trade with yourself"));
    }
    if new.gives.is_empty() || new.gives.len() > MOST_PLAYERS {
        return Err(GenericError::BadRequest("Choose between 1 and 10 players each"));
    }
    for side in [&new.gives, &new.wants] {
        if side.iter().collect::<BTreeSet<_>>().len() != side.len() {
            return Err(GenericError::BadRequest("The same player is there twice"));
        }
    }
    let message = new.message.trim();
    if message.chars().count() > LONGEST {
        return Err(GenericError::BadRequest("The message is too long"));
    }
    pairs(&txn, &t, (from, &new.gives), (new.to, &new.wants)).await?;
    let open = trade_offer::Entity::find()
        .filter(trade_offer::Column::FantasyTournamentId.eq(id))
        .filter(trade_offer::Column::FromUser.eq(from))
        .filter(trade_offer::Column::Status.eq("open"))
        .all(&txn)
        .await
        .map_err(db_error)?;
    if open.len() >= MOST_OPEN {
        return Err(GenericError::Conflict("You can have at most 20 offers at a time"));
    }
    let json = |l: &[i32]| serde_json::to_string(l).unwrap_or_default();
    let row = trade_offer::ActiveModel {
        id: NotSet,
        fantasy_tournament_id: Set(id),
        from_user: Set(from),
        to_user: Set(new.to),
        gives: Set(json(&new.gives)),
        wants: Set(json(&new.wants)),
        message: Set(message.to_owned()),
        status: Set("open".into()),
        created_at: Set(Utc::now().fixed_offset()),
        decided_at: Set(None),
    }
    .insert(&txn)
    .await
    .map_err(db_error)?;
    let who = named(&user_names(&txn, [from]).await?, from).name;
    let mut body = format!(
        "{who} gives you {} for {}.",
        listed(&txn, &new.gives).await?,
        listed(&txn, &new.wants).await?
    );
    if !message.is_empty() {
        body += &format!(" \"{message}\"");
    }
    let title = format!("{who} offers you a trade in {}", full_name(&txn, &t).await?);
    news(&txn, &t, new.to, format!("trade:{}:new", row.id), title, body).await?;
    commit(txn).await
}

/// Accepted or declined by the one who got the offer.
pub async fn answer(db: &DatabaseConnection, id: i32, me: i32, offer_id: i32, accept: bool) -> Result<()> {
    let txn = begin(db).await?;
    let t = tournament(&txn, id).await?;
    let offer = take(&txn, id, offer_id, |o| o.to_user == me).await?;
    if accept {
        require_member(&txn, id, offer.from_user).await?;
        require_quiet(&txn, id).await?;
        let (gives, wants) = (list(&offer.gives), list(&offer.wants));
        let pairs = pairs(&txn, &t, (offer.from_user, &gives), (me, &wants)).await?;
        swap(&txn, pairs).await?;
    }
    let who = named(&user_names(&txn, [me]).await?, me).name;
    let what = if accept { "accepted" } else { "declined" };
    let title = format!("{who} {what} your trade in {}", full_name(&txn, &t).await?);
    let body = format!(
        "You offered {} for {}.",
        listed(&txn, &list(&offer.gives)).await?,
        listed(&txn, &list(&offer.wants)).await?
    );
    news(
        &txn,
        &t,
        offer.from_user,
        format!("trade:{offer_id}:{what}"),
        title,
        body,
    )
    .await?;
    close(&txn, offer, what).await?;
    commit(txn).await
}

/// Taken back by the one who made it.
pub async fn withdraw(db: &DatabaseConnection, id: i32, me: i32, offer_id: i32) -> Result<()> {
    let txn = begin(db).await?;
    let offer = take(&txn, id, offer_id, |o| o.from_user == me).await?;
    close(&txn, offer, "withdrawn").await?;
    commit(txn).await
}

async fn take(
    txn: &impl ConnectionTrait,
    id: i32,
    offer_id: i32,
    mine: impl Fn(&trade_offer::Model) -> bool,
) -> Result<trade_offer::Model> {
    // Locked, so that it cannot be both accepted and taken back
    trade_offer::Entity::find_by_id(offer_id)
        .filter(trade_offer::Column::FantasyTournamentId.eq(id))
        .filter(trade_offer::Column::Status.eq("open"))
        .lock_exclusive()
        .one(txn)
        .await
        .map_err(db_error)?
        .filter(|o| mine(o))
        .ok_or(GenericError::Conflict("There is no such offer any more"))
}

async fn close(txn: &impl ConnectionTrait, offer: trade_offer::Model, status: &str) -> Result<()> {
    let mut row: trade_offer::ActiveModel = offer.into();
    row.status = Set(status.to_owned());
    row.decided_at = Set(Some(Utc::now().fixed_offset()));
    row.update(txn).await.map_err(db_error)?;
    Ok(())
}
