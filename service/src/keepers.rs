//! Players who stay when a season ends. Each participant marks theirs before it
//! does; then they are the only ones left when the rosters are emptied, and they
//! are in the rosters from the start of the next draft.

use crate::admin::db_error;
use crate::deals::{picks_of, require_member};
use crate::draft_rules::{Draft, Keep};
use crate::error::GenericError;
use crate::rules::{self, KeeperRules};
use entity::{draft, fantasy_pick, keeper};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use serde::Serialize;
use std::collections::HashMap;

type Result<T> = std::result::Result<T, GenericError>;

#[derive(Serialize, JsonSchema, Debug)]
pub struct Keepers {
    rules: Option<KeeperRules>,
    /// The PDGA numbers of those that the user keeps
    players: Vec<i32>,
    /// The round that each player in the user's roster would cost
    rounds: HashMap<i32, i32>,
    /// The season has ended, so they are decided until the draft
    settled: bool,
}

async fn all(db: &impl ConnectionTrait, id: i32) -> Result<Vec<keeper::Model>> {
    keeper::Entity::find()
        .filter(keeper::Column::FantasyTournamentId.eq(id))
        .all(db)
        .await
        .map_err(db_error)
}

/// From the latest draft: the round and the price of each player.
async fn costs(db: &impl ConnectionTrait, id: i32) -> Result<HashMap<i32, (i32, Option<i32>)>> {
    let row = draft::Entity::find_by_id(id).one(db).await.map_err(db_error)?;
    let state = row.and_then(|r| serde_json::from_str::<Draft>(&r.state).ok());
    let rounds = state.map(|d| d.rounds()).unwrap_or_default();
    Ok(rounds
        .into_iter()
        .map(|(p, round, price)| (p, (round, price)))
        .collect())
}

pub async fn show(db: &impl ConnectionTrait, id: i32, user: i32) -> Result<Keepers> {
    let rules = rules::show(db, id).await?.keepers;
    let mine: Vec<_> = all(db, id)
        .await?
        .into_iter()
        .filter(|k| k.user_id == user)
        .collect();
    let mut rounds = HashMap::new();
    if rules.as_ref().is_some_and(|r| r.cost_round) {
        let costs = costs(db, id).await?;
        for p in picks_of(db, id, user).await? {
            let own = mine
                .iter()
                .find(|k| k.pdga_number == p.player)
                .and_then(|k| k.round);
            if let Some(round) = own.or_else(|| costs.get(&p.player).map(|c| c.0)) {
                rounds.insert(p.player, round);
            }
        }
    }
    Ok(Keepers {
        rules,
        settled: mine.iter().any(|k| k.settled),
        players: mine.into_iter().map(|k| k.pdga_number).collect(),
        rounds,
    })
}

pub async fn choose(db: &impl ConnectionTrait, id: i32, user: i32, players: Vec<i32>) -> Result<()> {
    let Some(rules) = rules::show(db, id).await?.keepers else {
        return Err(GenericError::Conflict("Nobody is kept in this tournament"));
    };
    require_member(db, id, user).await?;
    crate::draft::require_none(db, id).await?;
    if all(db, id).await?.iter().any(|k| k.settled) {
        return Err(GenericError::Conflict(
            "The season has ended, so it can no longer be changed",
        ));
    }
    let mut players = players;
    players.sort_unstable();
    players.dedup();
    if players.len() > rules.count as usize {
        return Err(GenericError::BadRequest("That is more players than you can keep"));
    }
    let picks = picks_of(db, id, user).await?;
    if !players.iter().all(|p| picks.iter().any(|o| o.player == *p)) {
        return Err(GenericError::BadRequest(
            "You can only keep players in your roster",
        ));
    }
    keeper::Entity::delete_many()
        .filter(keeper::Column::FantasyTournamentId.eq(id))
        .filter(
            keeper::Column::UserId
                .eq(user)
                .or(keeper::Column::PdgaNumber.is_in(players.clone())),
        )
        .exec(db)
        .await
        .map_err(db_error)?;
    if !players.is_empty() {
        keeper::Entity::insert_many(players.into_iter().map(|p| keeper::ActiveModel {
            fantasy_tournament_id: Set(id),
            user_id: Set(user),
            pdga_number: Set(p),
            settled: Set(false),
            round: Set(None),
            price: Set(None),
        }))
        .exec_without_returning(db)
        .await
        .map_err(db_error)?;
    }
    Ok(())
}

/// When the season ends and the rosters are emptied: the picks that stay, which
/// are those that were marked and are still with the same participant.
pub(crate) async fn settle(db: &impl ConnectionTrait, id: i32, clear: bool) -> Result<Vec<i32>> {
    let marked = all(db, id).await?;
    keeper::Entity::delete_many()
        .filter(keeper::Column::FantasyTournamentId.eq(id))
        .exec(db)
        .await
        .map_err(db_error)?;
    let Some(rules) = rules::show(db, id).await?.keepers.filter(|_| clear) else {
        return Ok(Vec::new());
    };
    let costs = costs(db, id).await?;
    let mut stay = Vec::new();
    let mut count: HashMap<i32, u32> = HashMap::new();
    for pick in fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(id))
        .all(db)
        .await
        .map_err(db_error)?
    {
        let kept = count.entry(pick.user).or_default();
        let is = |k: &keeper::Model| k.user_id == pick.user && k.pdga_number == pick.player;
        if !marked.iter().any(is) || *kept >= rules.count {
            continue;
        }
        *kept += 1;
        let cost = costs.get(&pick.player);
        keeper::Entity::insert(keeper::ActiveModel {
            fantasy_tournament_id: Set(id),
            user_id: Set(pick.user),
            pdga_number: Set(pick.player),
            settled: Set(true),
            // A player who was not drafted costs the last round
            round: Set(cost.filter(|_| rules.cost_round).map(|c| c.0)),
            price: Set(cost.filter(|_| rules.cost_round).and_then(|c| c.1)),
        })
        .exec_without_returning(db)
        .await
        .map_err(db_error)?;
        stay.push(pick.id);
    }
    Ok(stay)
}

/// Those who are in the rosters when a draft starts.
pub(crate) async fn for_draft(db: &impl ConnectionTrait, id: i32) -> Result<Vec<Keep>> {
    let settled: Vec<_> = all(db, id).await?.into_iter().filter(|k| k.settled).collect();
    if settled.is_empty() {
        return Ok(Vec::new());
    }
    let picks = fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(id))
        .all(db)
        .await
        .map_err(db_error)?;
    let mut keeps: Vec<Keep> = settled
        .into_iter()
        .filter_map(|k| {
            let pick = picks
                .iter()
                .find(|p| p.player == k.pdga_number && p.user == k.user_id)?;
            Some(Keep {
                user: k.user_id,
                player: k.pdga_number,
                division: pick.division.clone().into(),
                round: k.round,
                price: k.price,
            })
        })
        .collect();
    keeps.sort_by_key(|k| (k.user, k.round));
    Ok(keeps)
}

/// The draft is done, so they can be marked anew.
pub(crate) async fn forget(db: &impl ConnectionTrait, id: i32) -> Result<()> {
    keeper::Entity::delete_many()
        .filter(keeper::Column::FantasyTournamentId.eq(id))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}
