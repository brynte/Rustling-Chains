//! What bids and trades have in common: who has which player, and moving them.

use crate::admin::db_error;
use crate::divisions::for_player;
use crate::dto::{Division, FantasyPick};
use crate::error::GenericError;
use crate::exchange_windows::any_competitions_running;
use crate::status::members;
use entity::{fantasy_pick, fantasy_tournament, player, player_trade, user};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, ModelTrait, QueryFilter};
use serde::Serialize;
use std::collections::HashMap;

type Result<T> = std::result::Result<T, GenericError>;

#[derive(Serialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct Named {
    pub id: i32,
    pub name: String,
}

pub(crate) async fn player_names(
    db: &impl ConnectionTrait,
    ids: impl IntoIterator<Item = i32>,
) -> Result<HashMap<i32, String>> {
    Ok(player::Entity::find()
        .filter(player::Column::PdgaNumber.is_in(ids))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|p| (p.pdga_number, format!("{} {}", p.first_name, p.last_name)))
        .collect())
}

pub(crate) async fn user_names(
    db: &impl ConnectionTrait,
    ids: impl IntoIterator<Item = i32>,
) -> Result<HashMap<i32, String>> {
    Ok(user::Entity::find()
        .filter(user::Column::Id.is_in(ids))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|u| (u.id, u.name))
        .collect())
}

pub(crate) fn named(names: &HashMap<i32, String>, id: i32) -> Named {
    Named {
        id,
        name: names.get(&id).cloned().unwrap_or_else(|| id.to_string()),
    }
}

/// A competition or a draft stops everything that changes the rosters.
pub(crate) async fn require_quiet(db: &impl ConnectionTrait, tournament_id: i32) -> Result<()> {
    crate::draft::require_none(db, tournament_id).await?;
    if any_competitions_running(db, tournament_id).await? {
        return Err(GenericError::Conflict("Not while a competition is on"));
    }
    Ok(())
}

pub(crate) async fn require_member(db: &impl ConnectionTrait, tournament_id: i32, user: i32) -> Result<()> {
    if members(db, tournament_id).await?.contains(&user) {
        Ok(())
    } else {
        Err(GenericError::NotPermitted(
            "You do not take part in the tournament",
        ))
    }
}

pub(crate) async fn picks_of(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    user: i32,
) -> Result<Vec<fantasy_pick::Model>> {
    let tournament_id = crate::whole::holder(db, tournament_id).await?.id;
    fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(tournament_id))
        .filter(fantasy_pick::Column::User.eq(user))
        .all(db)
        .await
        .map_err(db_error)
}

pub(crate) async fn owner_of(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    player: i32,
) -> Result<Option<i32>> {
    let tournament_id = crate::whole::holder(db, tournament_id).await?.id;
    Ok(fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(tournament_id))
        .filter(fantasy_pick::Column::Player.eq(player))
        .one(db)
        .await
        .map_err(db_error)?
        .map(|p| p.user))
}

/// The slot that a free player would get: that of the one who is dropped, or
/// the first that is empty.
pub(crate) async fn slot_for(
    db: &impl ConnectionTrait,
    t: &fantasy_tournament::Model,
    user: i32,
    player: i32,
    drops: Option<i32>,
) -> Result<(i32, Division)> {
    let can_be = for_player(db, player, t.id).await?;
    let picks = picks_of(db, t.id, user).await?;
    let same = |p: &fantasy_pick::Model, division: Division| {
        t.shared_slots || Division::from(p.division.clone()) == division
    };
    if let Some(drops) = drops {
        let pick = picks
            .iter()
            .find(|p| p.player == drops)
            .ok_or(GenericError::Conflict(
                "The player to drop is no longer in the roster",
            ))?;
        return can_be
            .into_iter()
            .find(|d| same(pick, *d))
            .map(|d| (pick.pick_number, d))
            .ok_or(GenericError::Conflict(
                "The player to drop must be in the same division",
            ));
    }
    can_be
        .into_iter()
        .find_map(|d| {
            let taken = |slot: &i32| picks.iter().any(|p| same(p, d) && p.pick_number == *slot);
            (1..=t.max_picks_per_user)
                .find(|slot| !taken(slot))
                .map(|slot| (slot, d))
        })
        .ok_or(GenericError::Conflict(
            "The roster is full. Choose a player to drop",
        ))
}

pub(crate) async fn give(
    db: &impl ConnectionTrait,
    t: &fantasy_tournament::Model,
    user: i32,
    player: i32,
    drops: Option<i32>,
) -> Result<()> {
    let (slot, division) = slot_for(db, t, user, player, drops).await?;
    FantasyPick {
        slot,
        pdga_number: player,
        name: None,
        benched: false,
        division: None,
    }
    .change_or_insert(db, user, t.id, division)
    .await
}

/// Which player goes to whose slot. Each goes to one in the same division unless
/// the slots are shared. None when they do not match.
fn matched(
    gives: &[(i32, Division)],
    wants: &[(i32, Division)],
    shared: bool,
) -> Option<Vec<(usize, usize)>> {
    if gives.len() != wants.len() {
        return None;
    }
    let mut left: Vec<usize> = (0..wants.len()).collect();
    let mut pairs = Vec::new();
    for (i, (_, division)) in gives.iter().enumerate() {
        let at = left.iter().position(|w| wants[*w].1 == *division);
        let at = if shared {
            at.or((!left.is_empty()).then_some(0))
        } else {
            at
        }?;
        pairs.push((i, left.remove(at)));
    }
    Some(pairs)
}

fn marked(picks: &[fantasy_pick::Model]) -> Vec<(i32, Division)> {
    picks
        .iter()
        .map(|p| (p.player, p.division.clone().into()))
        .collect()
}

/// Finds the picks that a trade is about, and how they go together.
pub(crate) async fn pairs(
    db: &impl ConnectionTrait,
    t: &fantasy_tournament::Model,
    (from, gives): (i32, &[i32]),
    (to, wants): (i32, &[i32]),
) -> Result<Vec<(fantasy_pick::Model, fantasy_pick::Model)>> {
    let mut both = Vec::new();
    for (user, players) in [(from, gives), (to, wants)] {
        let all = picks_of(db, t.id, user).await?;
        let mut found = Vec::new();
        for player in players {
            found.push(
                all.iter()
                    .find(|p| p.player == *player)
                    .cloned()
                    .ok_or(GenericError::Conflict(
                        "One of the players has left the roster since",
                    ))?,
            );
        }
        both.push(found);
    }
    let pairs = matched(&marked(&both[0]), &marked(&both[1]), t.shared_slots).ok_or(
        GenericError::BadRequest("As many players must go each way, in the same divisions"),
    )?;
    Ok(pairs
        .into_iter()
        .map(|(a, b)| (both[0][a].clone(), both[1][b].clone()))
        .collect())
}

pub(crate) async fn swap(
    db: &impl ConnectionTrait,
    pairs: Vec<(fantasy_pick::Model, fantasy_pick::Model)>,
) -> Result<()> {
    // All leave first, since a player can only be in one place
    for (a, b) in &pairs {
        for pick in [a, b] {
            pick.clone().delete(db).await.map_err(db_error)?;
        }
    }
    for (a, b) in pairs {
        for (slot, comes) in [(&a, &b), (&b, &a)] {
            fantasy_pick::ActiveModel {
                id: NotSet,
                user: Set(slot.user),
                pick_number: Set(slot.pick_number),
                player: Set(comes.player),
                fantasy_tournament_id: Set(slot.fantasy_tournament_id),
                division: Set(comes.division.clone()),
                benched: Set(slot.benched),
            }
            .insert(db)
            .await
            .map_err(db_error)?;
            player_trade::ActiveModel {
                id: NotSet,
                user: Set(slot.user),
                player: Set(comes.player),
                slot: Set(slot.pick_number),
                fantasy_tournament_id: Set(slot.fantasy_tournament_id),
                timestamp: Set(chrono::Utc::now().fixed_offset()),
                is_local_swap: Set(false),
                other_player: Set(Some(slot.player)),
                other_slot: Set(Some(slot.pick_number)),
            }
            .insert(db)
            .await
            .map_err(db_error)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::matched;
    use crate::dto::Division;

    #[test]
    fn matches() {
        let (m, w) = (Division::MPO, Division::FPO);
        assert_eq!(
            matched(&[(1, m), (2, w)], &[(3, w), (4, m)], false),
            Some(vec![(0, 1), (1, 0)])
        );
        assert_eq!(matched(&[(1, m)], &[(3, w)], false), None);
        assert_eq!(matched(&[(1, m)], &[(3, w)], true), Some(vec![(0, 0)]));
        assert_eq!(matched(&[(1, m)], &[], true), None);
    }
}
