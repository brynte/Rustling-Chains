//! Points for the holes that a player has played, beside those for the placement.

use crate::admin::db_error;
use crate::error::GenericError;
use entity::hole_result;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::OnConflict;
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

type Result<T> = std::result::Result<T, GenericError>;

/// How many birdies or better in a row that give the bonus.
const STREAK: u32 = 3;
const MOST: i32 = 1_000;

/// What each result is worth.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct HolePoints {
    /// A hole in one, whatever the par is
    pub ace: i32,
    pub albatross: i32,
    pub eagle: i32,
    pub birdie: i32,
    pub par: i32,
    pub bogey: i32,
    pub double_bogey: i32,
    pub worse: i32,
    /// A finished round without a bogey
    pub clean_round: i32,
    /// Three birdies or better in a row
    pub streak: i32,
}

/// How many of each a player has had in a competition.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Default)]
pub struct HoleCounts {
    pub aces: u32,
    pub albatrosses: u32,
    pub eagles: u32,
    pub birdies: u32,
    pub pars: u32,
    pub bogeys: u32,
    pub double_bogeys: u32,
    pub worse: u32,
    pub clean_rounds: u32,
    pub streaks: u32,
}

impl HoleCounts {
    /// Adds a round, given as the throws and the par of each hole played.
    pub fn add_round(&mut self, holes: &[(u8, u8)], finished: bool) {
        let mut row = 0;
        let mut clean = true;
        for (throws, par) in holes {
            let to_par = i32::from(*throws) - i32::from(*par);
            let count = match to_par {
                _ if *throws == 1 => &mut self.aces,
                ..=-3 => &mut self.albatrosses,
                -2 => &mut self.eagles,
                -1 => &mut self.birdies,
                0 => &mut self.pars,
                1 => &mut self.bogeys,
                2 => &mut self.double_bogeys,
                _ => &mut self.worse,
            };
            *count += 1;
            clean &= to_par <= 0;
            row = if to_par < 0 { row + 1 } else { 0 };
            if row == STREAK {
                self.streaks += 1;
                row = 0;
            }
        }
        if finished && clean && !holes.is_empty() {
            self.clean_rounds += 1;
        }
    }
}

impl HolePoints {
    pub fn points(&self, c: &HoleCounts) -> i32 {
        [
            (self.ace, c.aces),
            (self.albatross, c.albatrosses),
            (self.eagle, c.eagles),
            (self.birdie, c.birdies),
            (self.par, c.pars),
            (self.bogey, c.bogeys),
            (self.double_bogey, c.double_bogeys),
            (self.worse, c.worse),
            (self.clean_round, c.clean_rounds),
            (self.streak, c.streaks),
        ]
        .into_iter()
        .map(|(points, count)| points * count as i32)
        .sum()
    }

    pub fn check(&self) -> Result<()> {
        let all = [
            self.ace,
            self.albatross,
            self.eagle,
            self.birdie,
            self.par,
            self.bogey,
            self.double_bogey,
            self.worse,
            self.clean_round,
            self.streak,
        ];
        if all.iter().any(|p| !(-MOST..=MOST).contains(p)) {
            return Err(GenericError::BadRequest(
                "A hole can give between -1000 and 1000 points",
            ));
        }
        Ok(())
    }
}

pub(crate) async fn save(
    db: &impl ConnectionTrait,
    competition_id: i32,
    counts: HashMap<i32, HoleCounts>,
) -> Result<()> {
    if counts.is_empty() {
        return Ok(());
    }
    let rows = counts.into_iter().map(|(player, c)| hole_result::ActiveModel {
        competition_id: Set(competition_id),
        pdga_number: Set(player),
        counts: Set(serde_json::to_string(&c).unwrap_or_default()),
    });
    hole_result::Entity::insert_many(rows)
        .on_conflict(
            OnConflict::columns([
                hole_result::Column::CompetitionId,
                hole_result::Column::PdgaNumber,
            ])
            .update_column(hole_result::Column::Counts)
            .to_owned(),
        )
        .exec_without_returning(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

/// By (competition, PDGA number).
pub(crate) async fn of_competitions(
    db: &impl ConnectionTrait,
    competitions: Vec<i32>,
) -> Result<HashMap<(i32, i32), HoleCounts>> {
    Ok(hole_result::Entity::find()
        .filter(hole_result::Column::CompetitionId.is_in(competitions))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .filter_map(|r| {
            let counts = serde_json::from_str(&r.counts).ok()?;
            Some(((r.competition_id, r.pdga_number), counts))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_rounds() {
        let mut c = HoleCounts::default();
        // An ace, two birdies, a par, an eagle on a par 5 and an albatross on a par 5
        c.add_round(&[(1, 3), (2, 3), (3, 4), (3, 3), (3, 5), (2, 5)], true);
        assert_eq!(
            (c.aces, c.birdies, c.pars, c.eagles, c.albatrosses),
            (1, 2, 1, 1, 1)
        );
        assert_eq!((c.clean_rounds, c.streaks), (1, 1));
        c.add_round(&[(4, 3), (5, 3), (9, 3)], true);
        assert_eq!((c.bogeys, c.double_bogeys, c.worse, c.clean_rounds), (1, 1, 1, 1));
        // Six in a row are two streaks, and an unfinished round is not clean yet
        c.add_round(&[(2, 3); 6], false);
        assert_eq!((c.streaks, c.clean_rounds), (3, 1));
        c.add_round(&[], true);
        assert_eq!(c.clean_rounds, 1);
    }
}
