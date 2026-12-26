//! Free players that are won by secret bids. At a set time the highest bid for
//! each player wins; between equal ones, whoever is lowest in the standings.

use crate::admin::{begin, commit, db_error};
use crate::deals::{
    give, named, owner_of, player_names, require_member, require_quiet, slot_for, user_names, Named,
};
use crate::error::GenericError;
use crate::notify::{tell, News};
use crate::rules::{self, BidRules};
use crate::status::full_name;
use chrono::{DateTime, Datelike, Days, TimeZone, Utc};
use chrono_tz::Europe::Stockholm;
use entity::{bid, fantasy_tournament, user};
use log::error;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::Expr;
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

type Result<T> = std::result::Result<T, GenericError>;

const SHOWN: u64 = 60;
const MOST_OPEN: usize = 30;

/// The first time after `now`, or the last one up to it, that bids are decided.
fn time(rules: &BidRules, now: DateTime<Utc>, after: bool) -> Option<DateTime<Utc>> {
    let today = now.with_timezone(&Stockholm).date_naive();
    (0..=8)
        .filter_map(|n| {
            if after {
                today.checked_add_days(Days::new(n))
            } else {
                today.checked_sub_days(Days::new(n))
            }
        })
        .filter(|d| {
            rules
                .weekday
                .map_or(true, |w| d.weekday().num_days_from_monday() == w)
        })
        .filter_map(|d| {
            // An hour that is skipped in the spring becomes the next one
            [rules.hour, rules.hour + 1]
                .into_iter()
                .find_map(|h| Stockholm.from_local_datetime(&d.and_hms_opt(h, 0, 0)?).earliest())
        })
        .map(|t| t.with_timezone(&Utc))
        .find(|t| if after { *t > now } else { *t <= now })
}

pub(crate) fn next_time(rules: &BidRules) -> Option<DateTime<Utc>> {
    time(rules, Utc::now(), true)
}

async fn rules_of(db: &impl ConnectionTrait, id: i32) -> Result<(fantasy_tournament::Model, BidRules)> {
    crate::whole::require_own(db, id).await?;
    let t = rules::find(db, id).await?;
    let bids = rules::of(&t).bids.ok_or(GenericError::Conflict(
        "Free players are not won by bids in this tournament",
    ))?;
    Ok((t, bids))
}

/// What each has spent this season, by user.
async fn spent(db: &impl ConnectionTrait, id: i32) -> Result<HashMap<i32, i32>> {
    let mut all = HashMap::new();
    for b in bid::Entity::find()
        .filter(bid::Column::FantasyTournamentId.eq(id))
        .filter(bid::Column::SeasonId.is_null())
        .filter(bid::Column::Status.eq("won"))
        .all(db)
        .await
        .map_err(db_error)?
    {
        *all.entry(b.user_id).or_default() += b.amount;
    }
    Ok(all)
}

pub(crate) async fn left(db: &impl ConnectionTrait, id: i32, rules: &BidRules, user: i32) -> Result<i32> {
    Ok(rules.budget - spent(db, id).await?.get(&user).copied().unwrap_or(0))
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Bid {
    id: i32,
    user: Named,
    player: Named,
    drops: Option<Named>,
    amount: i32,
    /// open, won, lost
    status: String,
    reason: Option<String>,
    decided_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Money {
    user: Named,
    left: i32,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Bids {
    rules: BidRules,
    decided_next: Option<DateTime<Utc>>,
    /// The user's own open bids
    mine: Vec<Bid>,
    /// Everyone's bids that have been decided, the latest first
    decided: Vec<Bid>,
    money: Vec<Money>,
}

pub async fn show(db: &impl ConnectionTrait, id: i32, user: i32) -> Result<Bids> {
    let (_, rules) = rules_of(db, id).await?;
    let mine = bid::Entity::find()
        .filter(bid::Column::FantasyTournamentId.eq(id))
        .filter(bid::Column::UserId.eq(user))
        .filter(bid::Column::Status.eq("open"))
        .order_by_desc(bid::Column::Amount)
        .order_by_asc(bid::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?;
    let decided = bid::Entity::find()
        .filter(bid::Column::FantasyTournamentId.eq(id))
        .filter(bid::Column::SeasonId.is_null())
        .filter(bid::Column::Status.is_in(["won", "lost"]))
        .order_by_desc(bid::Column::DecidedAt)
        .order_by_desc(bid::Column::Amount)
        .limit(SHOWN)
        .all(db)
        .await
        .map_err(db_error)?;
    let everyone = crate::status::members(db, id).await?;
    let (mut user_ids, mut player_ids) = (everyone.clone(), Vec::new());
    for b in mine.iter().chain(&decided) {
        user_ids.push(b.user_id);
        player_ids.push(b.pdga_number);
        player_ids.extend(b.drops);
    }
    let users = user_names(db, user_ids).await?;
    let players = player_names(db, player_ids).await?;
    let shown = |b: &bid::Model| Bid {
        id: b.id,
        user: named(&users, b.user_id),
        player: named(&players, b.pdga_number),
        drops: b.drops.map(|d| named(&players, d)),
        amount: b.amount,
        status: b.status.clone(),
        reason: b.reason.clone(),
        decided_at: b.decided_at.map(|t| t.with_timezone(&Utc)),
    };
    let spent = spent(db, id).await?;
    let mut money: Vec<Money> = everyone
        .into_iter()
        .map(|u| Money {
            left: rules.budget - spent.get(&u).copied().unwrap_or(0),
            user: named(&users, u),
        })
        .collect();
    money.sort_by_key(|m| (-m.left, m.user.name.to_lowercase()));
    Ok(Bids {
        decided_next: next_time(&rules),
        mine: mine.iter().map(shown).collect(),
        decided: decided.iter().map(shown).collect(),
        money,
        rules,
    })
}

#[derive(Deserialize, JsonSchema, Debug)]
pub struct NewBid {
    pub pdga_number: i32,
    pub amount: i32,
    /// Who leaves the roster if the bid wins; needed when it is full
    pub drops: Option<i32>,
}

/// Replaces the user's earlier bid for the same player.
pub async fn place(db: &DatabaseConnection, id: i32, user: i32, new: NewBid) -> Result<()> {
    let txn = begin(db).await?;
    let (t, rules) = rules_of(&txn, id).await?;
    require_member(&txn, id, user).await?;
    crate::draft::require_none(&txn, id).await?;
    let left = rules.budget - spent(&txn, id).await?.get(&user).copied().unwrap_or(0);
    if !(0..=left).contains(&new.amount) {
        return Err(GenericError::BadRequest("You do not have that much left"));
    }
    if owner_of(&txn, id, new.pdga_number).await?.is_some() {
        return Err(GenericError::Conflict("Someone has the player already"));
    }
    slot_for(&txn, &t, user, new.pdga_number, new.drops).await?;
    let open = bid::Entity::find()
        .filter(bid::Column::FantasyTournamentId.eq(id))
        .filter(bid::Column::UserId.eq(user))
        .filter(bid::Column::Status.eq("open"))
        .all(&txn)
        .await
        .map_err(db_error)?;
    if let Some(old) = open.iter().find(|b| b.pdga_number == new.pdga_number) {
        bid::Entity::delete_by_id(old.id)
            .exec(&txn)
            .await
            .map_err(db_error)?;
    } else if open.len() >= MOST_OPEN {
        return Err(GenericError::Conflict("You can have at most 30 bids at a time"));
    }
    bid::ActiveModel {
        id: NotSet,
        fantasy_tournament_id: Set(id),
        user_id: Set(user),
        pdga_number: Set(new.pdga_number),
        drops: Set(new.drops),
        amount: Set(new.amount),
        status: Set("open".into()),
        reason: Set(None),
        created_at: Set(Utc::now().fixed_offset()),
        decided_at: Set(None),
        season_id: Set(None),
    }
    .insert(&txn)
    .await
    .map_err(db_error)?;
    commit(txn).await
}

pub async fn withdraw(db: &impl ConnectionTrait, id: i32, user: i32, bid_id: i32) -> Result<()> {
    let gone = bid::Entity::delete_many()
        .filter(bid::Column::Id.eq(bid_id))
        .filter(bid::Column::FantasyTournamentId.eq(id))
        .filter(bid::Column::UserId.eq(user))
        .filter(bid::Column::Status.eq("open"))
        .exec(db)
        .await
        .map_err(db_error)?;
    if gone.rows_affected == 0 {
        return Err(GenericError::Conflict("There is no such bid any more"));
    }
    Ok(())
}

/// Called every minute.
pub(crate) async fn look_at(db: &DatabaseConnection, t: &fantasy_tournament::Model) -> Result<()> {
    if crate::whole::is_elsewhere(db, t.id).await? {
        return Ok(());
    }
    let Some(rules) = rules::of(t).bids else {
        return Ok(());
    };
    let now = Utc::now();
    let last = t.bids_decided_at.map(|d| d.with_timezone(&Utc));
    let due = match last {
        Some(last) => time(&rules, now, false).is_some_and(|at| at > last),
        // Bids have just begun in the tournament
        None => false,
    };
    if last.is_some() && !due {
        return Ok(());
    }
    // It is done as soon as the competition is over
    if due && require_quiet(db, t.id).await.is_err() {
        return Ok(());
    }
    let txn = begin(db).await?;
    if due {
        decide(&txn, t, &rules, now).await?;
    }
    fantasy_tournament::Entity::update_many()
        .col_expr(
            fantasy_tournament::Column::BidsDecidedAt,
            Expr::value(now.fixed_offset()),
        )
        .filter(fantasy_tournament::Column::Id.eq(t.id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    commit(txn).await
}

async fn decide(
    txn: &sea_orm::DatabaseTransaction,
    t: &fantasy_tournament::Model,
    rules: &BidRules,
    now: DateTime<Utc>,
) -> Result<()> {
    let mut open = bid::Entity::find()
        .filter(bid::Column::FantasyTournamentId.eq(t.id))
        .filter(bid::Column::Status.eq("open"))
        .all(txn)
        .await
        .map_err(db_error)?;
    if open.is_empty() {
        return Ok(());
    }
    let standings: HashMap<i32, i32> = crate::get_user_participants_in_tournament(txn, t.id)
        .await?
        .into_iter()
        .map(|u| (u.user.id, u.score))
        .collect();
    open.sort_by_key(|b| {
        let score = standings.get(&b.user_id).copied().unwrap_or(0);
        (-b.amount, score, b.created_at, b.id)
    });
    let names = player_names(txn, open.iter().map(|b| b.pdga_number)).await?;
    let mut spent = spent(txn, t.id).await?;
    // Player to the winning amount
    let mut sold: HashMap<i32, i32> = HashMap::new();
    let mut news: HashMap<i32, Vec<String>> = HashMap::new();
    for b in open {
        let used = spent.entry(b.user_id).or_default();
        let result = if let Some(amount) = sold.get(&b.pdga_number) {
            Err(if *amount == b.amount {
                format!("Someone lower in the standings, or earlier, bid {amount} too")
            } else {
                format!("The winning bid was {amount}")
            })
        } else if !standings.contains_key(&b.user_id) {
            Err("No longer in the tournament".to_owned())
        } else if *used + b.amount > rules.budget {
            Err("The money had gone to other bids".to_owned())
        } else if owner_of(txn, t.id, b.pdga_number).await?.is_some() {
            Err("Someone had the player already".to_owned())
        } else {
            // Undone by itself when something is wrong
            let try_it = txn.begin().await.map_err(db_error)?;
            match give(&try_it, t, b.user_id, b.pdga_number, b.drops).await {
                Ok(()) => {
                    try_it.commit().await.map_err(db_error)?;
                    Ok(())
                }
                Err(e) => {
                    try_it.rollback().await.map_err(db_error)?;
                    error!("A bid was not carried out: {e:?}");
                    Err(e.text().to_owned())
                }
            }
        };
        let player = named(&names, b.pdga_number).name;
        let line = match &result {
            Ok(()) => {
                *used += b.amount;
                sold.insert(b.pdga_number, b.amount);
                format!("You got {player} for {}.", b.amount)
            }
            Err(why) => format!("You did not get {player}. {why}."),
        };
        news.entry(b.user_id).or_default().push(line);
        let mut row: bid::ActiveModel = b.into();
        row.status = Set(if result.is_ok() { "won" } else { "lost" }.into());
        row.reason = Set(result.err());
        row.decided_at = Set(Some(now.fixed_offset()));
        row.update(txn).await.map_err(db_error)?;
    }
    let name = full_name(txn, t).await?;
    for (id, lines) in news {
        let mail = user::Entity::find_by_id(id)
            .one(txn)
            .await
            .map_err(db_error)?
            .is_some_and(|u| u.email_deals);
        let news = News {
            key: format!("bids:{}:{}", t.id, now.timestamp()),
            title: format!("The bids are decided in {name}"),
            body: lines.join(" "),
        };
        tell(txn, id, t.id, news, mail).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        let mut rules = BidRules {
            budget: 100,
            weekday: Some(2),
            hour: 20,
        };
        // A Wednesday, in winter time and then in summer time
        let at = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        let now = at("2027-03-24T12:00:00Z");
        assert_eq!(time(&rules, now, true), Some(at("2027-03-24T19:00:00Z")));
        assert_eq!(time(&rules, now, false), Some(at("2027-03-17T19:00:00Z")));
        let now = at("2027-03-24T19:00:00Z");
        assert_eq!(time(&rules, now, true), Some(at("2027-03-31T18:00:00Z")));
        assert_eq!(time(&rules, now, false), Some(now));
        // Two o'clock is skipped that night
        rules.weekday = None;
        rules.hour = 2;
        let now = at("2027-03-27T12:00:00Z");
        assert_eq!(time(&rules, now, true), Some(at("2027-03-28T01:00:00Z")));
    }
}
