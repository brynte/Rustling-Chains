//! What the owner has chosen for a tournament beside the points and the size of
//! the rosters. Nothing of it is on from the beginning.

use crate::admin::db_error;
use crate::error::GenericError;
use entity::fantasy_tournament;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::Set;
use sea_orm::{ActiveModelTrait, ConnectionTrait, EntityTrait, IntoActiveModel};
use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, GenericError>;

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Rules {
    /// What a captain's points are multiplied by, in percent; none without captains
    pub captain: Option<i32>,
    /// How many times in a season each can be played
    pub triple_captains: u32,
    pub bench_boosts: u32,
    /// Free players are won by secret bids instead of in the trading windows
    pub bids: Option<BidRules>,
    /// Participants can trade players with each other
    pub trades: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct BidRules {
    /// What each has to bid with during a season
    pub budget: i32,
    /// 0 for Monday; none for every day
    pub weekday: Option<u32>,
    /// In Sweden
    pub hour: u32,
}

impl Rules {
    fn check(&self) -> Result<()> {
        let bad = |why| Err(GenericError::BadRequest(why));
        if self.captain.is_some_and(|c| !(100..=1000).contains(&c)) {
            return bad("A captain's points can be multiplied by 1 to 10");
        }
        if self.captain.is_none() && self.triple_captains > 0 {
            return bad("The triple captain needs captains");
        }
        if self.triple_captains.max(self.bench_boosts) > 50 {
            return bad("A joker can be played at most 50 times");
        }
        if let Some(b) = &self.bids {
            if !(1..=1_000_000).contains(&b.budget) {
                return bad("The budget must be between 1 and 1000000");
            }
            if b.hour > 23 || b.weekday.is_some_and(|d| d > 6) {
                return bad("There is no such time");
            }
        }
        Ok(())
    }
}

pub(crate) fn of(tournament: &fantasy_tournament::Model) -> Rules {
    tournament
        .rules
        .as_deref()
        .and_then(|json| serde_json::from_str(json).ok())
        .unwrap_or_default()
}

pub(crate) async fn find(db: &impl ConnectionTrait, id: i32) -> Result<fantasy_tournament::Model> {
    fantasy_tournament::Entity::find_by_id(id)
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::NotFound("No such tournament"))
}

pub async fn show(db: &impl ConnectionTrait, id: i32) -> Result<Rules> {
    Ok(of(&find(db, id).await?))
}

pub async fn update(db: &impl ConnectionTrait, id: i32, new: Rules) -> Result<()> {
    new.check()?;
    let json = serde_json::to_string(&new)
        .map_err(|_| GenericError::UnknownError("The rules could not be saved"))?;
    let mut tournament = find(db, id).await?.into_active_model();
    tournament.rules = Set(Some(json));
    tournament.update(db).await.map_err(db_error)?;
    Ok(())
}
