//! PDGA's divisions for pros and amateurs, and which of them the tournaments
//! and the players have. Someone can play in one division one week and in
//! another the next, and is then in the lists of both.

use crate::admin::db_error;
use crate::error::GenericError;
use entity::sea_orm_active_enums::Division as Stored;
use entity::{
    competition_in_fantasy_tournament, fantasy_pick, fantasy_tournament_division, known_player,
    player_division_in_fantasy_tournament, player_in_competition,
};
use rocket::request::FromParam;
use rocket::FromFormField;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

type Result<T> = std::result::Result<T, GenericError>;

#[derive(
    Serialize,
    Deserialize,
    JsonSchema,
    FromFormField,
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Default,
    PartialOrd,
    Ord,
)]
pub enum Division {
    MPO,
    FPO,
    MP40,
    MP50,
    MP55,
    MP60,
    MP65,
    MP70,
    MP75,
    MP80,
    FP40,
    FP50,
    FP55,
    FP60,
    FP65,
    FP70,
    FP75,
    FP80,
    MA1,
    MA2,
    MA3,
    MA4,
    FA1,
    FA2,
    FA3,
    FA4,
    MA40,
    MA50,
    MA55,
    MA60,
    MA65,
    MA70,
    MA75,
    MA80,
    FA40,
    FA50,
    FA55,
    FA60,
    FA65,
    FA70,
    FA75,
    FA80,
    /// For example the juniors', which cannot be used
    #[default]
    #[serde(other)]
    Unknown,
}

/// The names, and those in the database.
macro_rules! divisions {
    ($($name:ident $stored:ident),* $(,)?) => {
        impl Division {
            /// In the order they are shown.
            pub const ALL: &'static [Self] = &[$(Self::$name),*];

            fn name(self) -> &'static str {
                match self {
                    $(Self::$name => stringify!($name),)*
                    Self::Unknown => "Unknown",
                }
            }
        }

        impl From<Division> for Stored {
            fn from(division: Division) -> Self {
                match division {
                    $(Division::$name => Self::$stored,)*
                    Division::Unknown => Self::Mpo,
                }
            }
        }

        impl From<Stored> for Division {
            fn from(division: Stored) -> Self {
                match division {
                    $(Stored::$stored => Self::$name,)*
                }
            }
        }
    };
}

divisions! {
    MPO Mpo, FPO Fpo, MP40 Mp40, MP50 Mp50, MP55 Mp55, MP60 Mp60,
    MP65 Mp65, MP70 Mp70, MP75 Mp75, MP80 Mp80, FP40 Fp40, FP50 Fp50,
    FP55 Fp55, FP60 Fp60, FP65 Fp65, FP70 Fp70, FP75 Fp75, FP80 Fp80,
    MA1 Ma1, MA2 Ma2, MA3 Ma3, MA4 Ma4, FA1 Fa1, FA2 Fa2,
    FA3 Fa3, FA4 Fa4, MA40 Ma40, MA50 Ma50, MA55 Ma55, MA60 Ma60,
    MA65 Ma65, MA70 Ma70, MA75 Ma75, MA80 Ma80, FA40 Fa40, FA50 Fa50,
    FA55 Fa55, FA60 Fa60, FA65 Fa65, FA70 Fa70, FA75 Fa75, FA80 Fa80,
}

impl From<&Division> for Stored {
    fn from(division: &Division) -> Self {
        (*division).into()
    }
}

impl From<&str> for Division {
    fn from(name: &str) -> Self {
        let found = Self::ALL.iter().find(|d| d.name() == name);
        found.copied().unwrap_or(Self::Unknown)
    }
}

impl<'r> FromParam<'r> for Division {
    type Error = &'r str;

    fn from_param(param: &'r str) -> std::result::Result<Self, Self::Error> {
        match Self::from(param) {
            Self::Unknown => Err(param),
            division => Ok(division),
        }
    }
}

impl std::fmt::Display for Division {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// Without those that cannot be used, each once, in the order they are shown.
pub(crate) fn checked(given: &[Division]) -> Result<Vec<Division>> {
    let divisions: Vec<Division> = Division::ALL
        .iter()
        .copied()
        .filter(|d| given.contains(d))
        .collect();
    if divisions.is_empty() {
        return Err(GenericError::BadRequest("Choose at least one division"));
    }
    Ok(divisions)
}

fn sorted(rows: Vec<fantasy_tournament_division::Model>) -> Vec<Division> {
    let mut divisions: Vec<Division> = rows.into_iter().map(|d| d.division.into()).collect();
    divisions.sort_unstable();
    divisions.dedup();
    divisions
}

pub(crate) async fn of_tournaments(db: &impl ConnectionTrait, ids: Vec<i32>) -> Result<Vec<Division>> {
    fantasy_tournament_division::Entity::find()
        .filter(fantasy_tournament_division::Column::FantasyTournamentId.is_in(ids))
        .all(db)
        .await
        .map_err(db_error)
        .map(sorted)
}

/// Those that some tournament has.
pub(crate) async fn in_use(db: &impl ConnectionTrait) -> Result<Vec<Division>> {
    fantasy_tournament_division::Entity::find()
        .all(db)
        .await
        .map_err(db_error)
        .map(sorted)
}

/// Those that the tournaments with a competition have, so that no others are
/// fetched from PDGA. `also` is a tournament that is about to get it.
pub async fn of_competition(
    db: &impl ConnectionTrait,
    competition: i32,
    also: Option<i32>,
) -> Result<Vec<Division>> {
    let ids = competition_in_fantasy_tournament::Entity::find()
        .filter(competition_in_fantasy_tournament::Column::CompetitionId.eq(competition))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|c| c.fantasy_tournament_id)
        .chain(also)
        .collect();
    of_tournaments(db, ids).await
}

/// The divisions that a player is known in, the one they play the most first.
async fn of_player(db: &impl ConnectionTrait, player: i32) -> Result<Vec<Division>> {
    let mut starts: HashMap<Division, i32> = HashMap::new();
    for k in known_player::Entity::find()
        .filter(known_player::Column::PdgaNumber.eq(player))
        .all(db)
        .await
        .map_err(db_error)?
    {
        starts.insert(k.division.into(), k.starts);
    }
    for p in player_in_competition::Entity::find()
        .filter(player_in_competition::Column::PdgaNumber.eq(player))
        .all(db)
        .await
        .map_err(db_error)?
    {
        starts.entry(p.division.into()).or_default();
    }
    if starts.is_empty() {
        for p in player_division_in_fantasy_tournament::Entity::find()
            .filter(player_division_in_fantasy_tournament::Column::PlayerPdgaNumber.eq(player))
            .order_by_asc(player_division_in_fantasy_tournament::Column::FantasyTournamentId)
            .all(db)
            .await
            .map_err(db_error)?
        {
            starts.entry(p.division.into()).or_default();
        }
    }
    let mut known: Vec<(Division, i32)> = starts.into_iter().collect();
    known.sort_unstable_by_key(|(d, starts)| (std::cmp::Reverse(*starts), *d));
    Ok(known.into_iter().map(|(d, _)| d).collect())
}

/// Those of the tournament's divisions that a player can be picked in, the one
/// they play the most first. There is at least one.
pub(crate) async fn for_player(
    db: &impl ConnectionTrait,
    player: i32,
    tournament_id: i32,
) -> Result<Vec<Division>> {
    if !crate::player_exists(db, player).await {
        return Err(crate::error::PlayerError::NotFound.into());
    }
    let has = of_tournaments(db, crate::whole::ids(db, tournament_id).await?).await?;
    let mut found = of_player(db, player).await?;
    // Whoever is in a roster stays in the division they were picked in
    let picked = fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(tournament_id))
        .filter(fantasy_pick::Column::Player.eq(player))
        .one(db)
        .await
        .map_err(db_error)?;
    if let Some(division) = picked.map(|p| Division::from(p.division)) {
        found.retain(|d| *d != division);
        found.insert(0, division);
    }
    found.retain(|d| has.contains(d));
    if found.is_empty() {
        return Err(GenericError::Conflict(
            "The tournament does not have the player's division",
        ));
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(Division::ALL.len(), 42);
        for d in Division::ALL {
            assert_eq!(Division::from(d.to_string().as_str()), *d);
            assert_eq!(Division::from(Stored::from(*d)), *d);
            assert_eq!(serde_json::to_value(d).unwrap(), d.to_string());
        }
        assert_eq!(Division::from("MJ18"), Division::Unknown);
        let read: Vec<Division> = serde_json::from_str(r#"["MP40","MJ18"]"#).unwrap();
        assert_eq!(read, [Division::MP40, Division::Unknown]);
        assert!(Division::from_param("RAD").is_err());
    }

    #[test]
    fn checks() {
        use Division::*;
        assert_eq!(checked(&[FA1, Unknown, MPO, FA1]).unwrap(), [MPO, FA1]);
        assert!(checked(&[Unknown]).is_err());
    }
}
