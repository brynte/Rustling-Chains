//! What a placement is worth. Each tournament has its own points for the places
//! and its own weight for each tier, starting from one of the ready-made systems.

use crate::admin::{begin, commit, db_error};
use crate::dto::CompetitionLevel::{self, *};
use crate::error::GenericError;
use crate::holes::{self, HoleCounts, HolePoints};
use entity::user_competition_score_in_fantasy_tournament as user_score;
use entity::{competition, competition_in_fantasy_tournament, fantasy_tournament};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::Set;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, IntoActiveModel,
    QueryFilter,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

type Result<T> = std::result::Result<T, GenericError>;

const MAX_PLACES: usize = 200;
const MAX_POINTS: u32 = 10_000;
const MAX_PERCENT: u32 = 1_000;

/// In the order they are shown.
const LEVELS: [(CompetitionLevel, u32); 9] = [
    (Major, 200),
    (Playoff, 150),
    (ElitePlus, 125),
    (Elite, 100),
    (Jomez, 50),
    (ATier, 50),
    (BTier, 25),
    (CTier, 10),
    (League, 10),
];

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct Scoring {
    /// The points for the first place, the second and so on. Later places give nothing.
    pub places: Vec<u32>,
    /// How much of the points each tier gives, in percent
    pub levels: HashMap<CompetitionLevel, u32>,
    /// None when only the placement gives points
    #[serde(default)]
    pub holes: Option<HolePoints>,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Preset {
    name: &'static str,
    about: &'static str,
    scoring: Scoring,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct TournamentScoring {
    current: Scoring,
    presets: Vec<Preset>,
}

impl Default for Scoring {
    fn default() -> Self {
        Self::with_places((1..=50).map(standard).collect())
    }
}

fn standard(place: u32) -> u32 {
    match place {
        1 => 100,
        2 => 85,
        3 => 75,
        4 => 69,
        5 => 64,
        6 => 60,
        7 => 57,
        8..=20 => 54 - (place - 8) * 2,
        21..=48 => 50 - place,
        49..=50 => 2,
        _ => 0,
    }
}

impl Scoring {
    fn with_places(places: Vec<u32>) -> Self {
        Self {
            places,
            levels: LEVELS.into_iter().collect(),
            holes: None,
        }
    }

    fn for_place(&self, place: u32) -> u32 {
        (place as usize)
            .checked_sub(1)
            .and_then(|i| self.places.get(i))
            .copied()
            .unwrap_or(0)
    }

    /// The points for a placement shared with `tied_with` others, who get the
    /// average of the places that they fill, and for the holes. `multiplier` is in
    /// percent. Those without a placement, as when they did not finish, have 0.
    pub fn points(
        &self,
        place: u32,
        tied_with: u32,
        level: &CompetitionLevel,
        holes: Option<&HoleCounts>,
        multiplier: i32,
    ) -> i32 {
        let placed = if place == 0 {
            0
        } else {
            let sum: u32 = (place..=place + tied_with).map(|p| self.for_place(p)).sum();
            sum / (tied_with + 1)
        };
        let holes = match (&self.holes, holes) {
            (Some(points), Some(counts)) => points.points(counts),
            _ => 0,
        };
        let percent = self.levels.get(level).copied().unwrap_or(0);
        let points = (f64::from(placed as i32 + holes) * f64::from(percent) / 100.0).round();
        (points * f64::from(multiplier) / 100.0).round() as i32
    }

    fn check(&self) -> Result<()> {
        let bad = |why| Err(GenericError::BadRequest(why));
        if self.places.is_empty() || self.places.len() > MAX_PLACES {
            return bad("Between 1 and 200 places can give points");
        }
        if self.places.iter().any(|p| *p > MAX_POINTS) {
            return bad("A place can give at most 10000 points");
        }
        if LEVELS.iter().any(|(l, _)| !self.levels.contains_key(l)) {
            return bad("Every tier needs a percentage");
        }
        if self.levels.values().any(|p| *p > MAX_PERCENT) {
            return bad("A tier can give at most 1000 %");
        }
        if let Some(holes) = &self.holes {
            holes.check()?;
        }
        Ok(())
    }
}

/// In percent.
pub(crate) fn with_bonus(score: i32, bonus: i32) -> i32 {
    (f64::from(score) * f64::from(100 + bonus) / 100.0).round() as i32
}

fn presets() -> Vec<Preset> {
    let preset = |name, about, places| Preset {
        name,
        about,
        scoring: Scoring::with_places(places),
    };
    vec![
        preset(
            "Standard",
            "100 for the win, and points down to place 50.",
            Scoring::default().places,
        ),
        preset(
            "Formula 1",
            "25, 18, 15 and so on for the first ten.",
            vec![25, 18, 15, 12, 10, 8, 6, 4, 2, 1],
        ),
        preset(
            "Top 10",
            "10 for the win and one less for each place.",
            (1..=10).rev().collect(),
        ),
        preset(
            "Top 50",
            "50 for the win and one less for each place.",
            (1..=50).rev().collect(),
        ),
    ]
}

async fn find(db: &impl ConnectionTrait, tournament_id: i32) -> Result<fantasy_tournament::Model> {
    fantasy_tournament::Entity::find_by_id(tournament_id)
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::NotFound("No such tournament"))
}

pub async fn of_tournament(db: &impl ConnectionTrait, tournament_id: i32) -> Result<Scoring> {
    match find(db, tournament_id).await?.scoring {
        None => Ok(Scoring::default()),
        Some(json) => serde_json::from_str(&json)
            .map_err(|_| GenericError::UnknownError("The tournament's points could not be read")),
    }
}

pub async fn show(db: &impl ConnectionTrait, tournament_id: i32) -> Result<TournamentScoring> {
    Ok(TournamentScoring {
        current: of_tournament(db, tournament_id).await?,
        presets: presets(),
    })
}

/// Changes the points, also for the results that are in already. Who had which
/// player then stays as it was, and so do the scores that an admin has set.
pub async fn update(db: &DatabaseConnection, tournament_id: i32, new: Scoring) -> Result<()> {
    new.check()?;
    let json = serde_json::to_string(&new)
        .map_err(|_| GenericError::UnknownError("The points could not be saved"))?;
    let txn = begin(db).await?;
    let mut tournament = find(&txn, tournament_id).await?.into_active_model();
    tournament.scoring = Set(Some(json));
    tournament.update(&txn).await.map_err(db_error)?;

    let scores = user_score::Entity::find()
        .filter(user_score::Column::FantasyTournamentId.eq(tournament_id))
        .filter(user_score::Column::Manual.eq(false))
        .find_also_related(competition::Entity)
        .all(&txn)
        .await
        .map_err(db_error)?;
    // What has been archived with an earlier season stays as it was
    let archived: Vec<i32> = competition_in_fantasy_tournament::Entity::find()
        .filter(competition_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
        .filter(competition_in_fantasy_tournament::Column::SeasonId.is_not_null())
        .all(&txn)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|c| c.competition_id)
        .collect();
    let competitions = scores.iter().map(|(s, _)| s.competition_id).collect();
    let counts = holes::of_competitions(&txn, competitions).await?;
    for (score, competition) in scores {
        let (Some(place), Some(tied), Some(competition)) = (score.placement, score.tied_with, competition)
        else {
            continue;
        };
        if archived.contains(&score.competition_id) {
            continue;
        }
        let points = new.points(
            place as u32,
            tied as u32,
            &competition.level.into(),
            counts.get(&(score.competition_id, score.pdga_number)),
            score.multiplier,
        );
        let points = with_bonus(points, score.bonus);
        if points != score.score {
            let mut score = score.into_active_model();
            score.score = Set(points);
            score.update(&txn).await.map_err(db_error)?;
        }
    }
    commit(txn).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_points() {
        let s = Scoring::default();
        for (place, tied, level, points) in [
            (1, 0, Elite, 100),
            (1, 0, Major, 200),
            (2, 0, ElitePlus, 106),
            (2, 0, ATier, 43),
            (20, 0, Elite, 30),
            (21, 0, Elite, 29),
            (50, 0, Elite, 2),
            (51, 0, Major, 0),
            (0, 0, Major, 0),
            // Several who did not finish
            (0, 3, Major, 0),
            // 85 and 75 are shared, and so are 2, 0 and 0
            (2, 1, Elite, 80),
            (50, 2, Elite, 0),
        ] {
            assert_eq!(
                s.points(place, tied, &level, None, 100),
                points,
                "{place} {tied} {level:?}"
            );
        }
    }

    #[test]
    fn holes_and_captains() {
        let mut s = Scoring::default();
        let counts = HoleCounts {
            birdies: 10,
            bogeys: 3,
            ..Default::default()
        };
        assert_eq!(s.points(1, 0, &Elite, Some(&counts), 200), 200);
        s.holes = Some(HolePoints {
            ace: 15,
            albatross: 24,
            eagle: 8,
            birdie: 3,
            par: 0,
            bogey: -2,
            double_bogey: -4,
            worse: -5,
            clean_round: 5,
            streak: 3,
        });
        assert_eq!(s.points(1, 0, &Elite, Some(&counts), 100), 124);
        assert_eq!(s.points(1, 0, &Major, Some(&counts), 200), 496);
        // Also without a placement
        assert_eq!(s.points(0, 5, &Elite, Some(&counts), 100), 24);
    }

    #[test]
    fn checks() {
        assert!(presets().iter().all(|p| p.scoring.check().is_ok()));
        let broken = |f: fn(&mut Scoring)| {
            let mut s = Scoring::default();
            f(&mut s);
            s.check().is_err()
        };
        assert!(broken(|s| s.places.clear()));
        assert!(broken(|s| s.places = vec![1; 201]));
        assert!(broken(|s| s.places[0] = 10_001));
        assert!(broken(|s| *s.levels.get_mut(&Major).unwrap() = 1_001));
        assert!(broken(|s| {
            s.levels.remove(&League);
        }));
    }

    #[test]
    fn survives_json() {
        let s = Scoring::default();
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Scoring>(&json).unwrap(), s);
    }
}
