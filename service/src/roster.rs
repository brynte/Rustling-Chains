//! Rosters whose slots are shared by the divisions: the participants decide how
//! many players they want from each, within the total. The slots are then
//! numbered through the whole roster, and the last ones are the bench. Otherwise
//! every division has slots of its own, numbered from 1.

use crate::admin::{begin, commit, db_error};
use crate::dto::{Division, FantasyPick, FantasyPicks};
use crate::error::GenericError;
use crate::status::members;
use crate::whole;
use entity::prelude::Player;
use entity::{fantasy_pick, fantasy_tournament};
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, GenericError>;

async fn require_shared(db: &impl ConnectionTrait, tournament_id: i32) -> Result<()> {
    let tournament = fantasy_tournament::Entity::find_by_id(tournament_id)
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::NotFound("No such tournament"))?;
    if tournament.shared_slots {
        Ok(())
    } else {
        Err(GenericError::Conflict(
            "The divisions have slots of their own in this tournament. Reload the page",
        ))
    }
}

/// All picks of a participant, whatever division they are in.
pub async fn show(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    user_id: i32,
    requester: i32,
) -> Result<FantasyPicks> {
    let tournament_id = whole::holder(db, tournament_id).await?.id;
    let picks = fantasy_pick::Entity::find()
        .find_also_related(Player)
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(tournament_id))
        .filter(fantasy_pick::Column::User.eq(user_id))
        .order_by_asc(fantasy_pick::Column::PickNumber)
        .order_by_asc(fantasy_pick::Column::Division)
        .all(db)
        .await
        .map_err(db_error)?;
    Ok(FantasyPicks {
        picks: picks
            .into_iter()
            .map(|(p, player)| FantasyPick {
                slot: p.pick_number,
                pdga_number: p.player,
                name: player.map(|p| format!("{} {}", p.first_name, p.last_name)),
                benched: p.benched,
                division: Some(p.division.into()),
            })
            .collect(),
        owner: requester == user_id,
        fantasy_tournament_id: tournament_id,
    })
}

/// Puts the picks in their slots. `may_trade` is whether new players are allowed,
/// and `may_move` whether those that the participant has can change places.
pub async fn save(
    db: &DatabaseConnection,
    tournament_id: i32,
    user_id: i32,
    picks: Vec<FantasyPick>,
    may_trade: bool,
    may_move: bool,
) -> Result<()> {
    let txn = begin(db).await?;
    let tournament_id = whole::holder(&txn, tournament_id).await?.id;
    require_shared(&txn, tournament_id).await?;
    crate::draft::require_none(&txn, tournament_id).await?;
    if !members(&txn, tournament_id).await?.contains(&user_id) {
        return Err(GenericError::NotPermitted(
            "You do not take part in the tournament",
        ));
    }
    let own = show(&txn, tournament_id, user_id, user_id).await?.picks;
    let same = picks
        .iter()
        .all(|p| own.iter().any(|o| o.pdga_number == p.pdga_number));
    if !(may_trade || (may_move && same)) {
        return Err(GenericError::NotPermitted(
            "You are not allowed to exchange picks at this time",
        ));
    }
    for pick in picks {
        // Those who are there already stay in their division
        let has = own.iter().find(|o| o.pdga_number == pick.pdga_number);
        let division = match has.map_or(pick.division, |o| o.division) {
            Some(division) => division,
            None => crate::divisions::for_player(&txn, pick.pdga_number, tournament_id).await?[0],
        };
        pick.change_or_insert(&txn, user_id, tournament_id, division)
            .await?;
    }
    commit(txn).await
}

/// New slot numbers for one participant's picks, in one division unless the
/// divisions share the slots. Those on the bench stay there as far as there is
/// room. The picks are given in order, with whether they are benched; None is
/// for those without room.
fn places(benched: &[bool], max: i32, bench: i32) -> Vec<Option<i32>> {
    let limit = max - bench;
    let (mut starting, mut on_bench) = ((1..=limit).peekable(), (limit + 1..=max).peekable());
    let mut found = vec![None; benched.len()];
    for turn in [false, true] {
        for (i, _) in benched.iter().enumerate().filter(|(_, b)| **b == turn) {
            found[i] = if turn {
                on_bench.next().or_else(|| starting.next())
            } else {
                starting.next().or_else(|| on_bench.next())
            };
        }
    }
    found
}

/// Numbers the picks anew when the divisions begin or cease to share the slots.
/// Returns those that have no room, for the caller to remove or refuse.
pub(crate) async fn renumber(
    db: &impl ConnectionTrait,
    mut picks: Vec<fantasy_pick::Model>,
    shared: bool,
    max: i32,
    bench: i32,
) -> Result<Vec<i32>> {
    picks.sort_by_key(|p| (p.pick_number, Division::from(p.division.clone())));
    let all: Vec<i32> = picks.iter().map(|p| p.id).collect();
    let mut groups: BTreeMap<(i32, Option<Division>), Vec<fantasy_pick::Model>> = BTreeMap::new();
    for p in picks {
        let division = (!shared).then(|| p.division.clone().into());
        groups.entry((p.user, division)).or_default().push(p);
    }
    let (mut moved, mut gone) = (Vec::new(), Vec::new());
    for group in groups.values() {
        let benched: Vec<bool> = group.iter().map(|p| p.benched).collect();
        for (p, slot) in group.iter().zip(places(&benched, max, bench)) {
            match slot {
                Some(slot) => moved.push((p.id, slot)),
                None => gone.push(p.id),
            }
        }
    }
    // First out of the way, since two picks cannot have the same number at any time
    fantasy_pick::Entity::update_many()
        .col_expr(
            fantasy_pick::Column::PickNumber,
            Expr::value(0).sub(Expr::col(fantasy_pick::Column::Id)),
        )
        .filter(fantasy_pick::Column::Id.is_in(all))
        .exec(db)
        .await
        .map_err(db_error)?;
    for (id, slot) in moved {
        fantasy_pick::Entity::update_many()
            .col_expr(fantasy_pick::Column::PickNumber, Expr::value(slot))
            .filter(fantasy_pick::Column::Id.eq(id))
            .exec(db)
            .await
            .map_err(db_error)?;
    }
    Ok(gone)
}

/// Whether a pick gives points, when `played` of those it shares slots with take
/// part in the competition. The bench fills in for those who do not.
pub(crate) fn counts(slot: i32, max: i32, bench: i32, played: i32) -> bool {
    slot <= max - (bench - (max - played))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_places() {
        // Two divisions with 2 + 1 each become 4 + 2
        assert_eq!(
            places(&[false, false, false, false, true, true], 6, 2),
            [Some(1), Some(2), Some(3), Some(4), Some(5), Some(6)]
        );
        // An empty slot does not bring anyone in from the bench
        assert_eq!(places(&[false, true], 4, 1), [Some(1), Some(4)]);
        // Too many starting, and too many on the bench
        assert_eq!(places(&[false, false, false], 3, 1), [Some(1), Some(2), Some(3)]);
        assert_eq!(places(&[true, true], 3, 1), [Some(3), Some(1)]);
        // Those who start go first
        assert_eq!(places(&[true, false, false], 2, 1), [None, Some(1), Some(2)]);
    }

    #[test]
    fn bench_fills_in() {
        let who = |played| (1..=4).filter(|s| counts(*s, 4, 1, played)).count();
        assert_eq!((who(4), who(3)), (3, 4));
    }
}
