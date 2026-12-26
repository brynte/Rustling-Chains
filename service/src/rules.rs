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
    /// What the points here are worth in the total of a main tournament and its
    /// parts, in percent; none for all of them
    pub weight: Option<u32>,
    /// Those who did best count, instead of the first in the roster
    pub best_ball: bool,
    pub hard_course: Option<HardCourse>,
    pub keepers: Option<KeeperRules>,
    /// Pick one player for each competition, never the same again
    pub one_and_done: bool,
    /// Guess who wins each division
    pub tips: Option<TipRules>,
    /// Pick one player from each group, made by rating
    pub groups: Option<GroupRules>,
    /// Meet another participant in each competition
    pub matches: Option<MatchRules>,
    /// The last in each competition is out
    pub guillotine: bool,
    /// Participants can let the computer play for them for a while
    pub autopilot: bool,
}

/// More points when a course plays harder than usual.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct HardCourse {
    /// In percent, for each throw in a round
    pub per_throw: u32,
    pub most: u32,
}

impl HardCourse {
    /// `over` is as in `CompetitionInfo::hardness`. An easy course takes nothing.
    pub(crate) fn percent(&self, over: f64) -> i32 {
        let bonus = over.max(0.0) * f64::from(self.per_throw);
        bonus.round().min(f64::from(self.most)) as i32
    }
}

/// Players who stay when a season ends.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct KeeperRules {
    pub count: u32,
    /// They cost the pick of the round that they were drafted in
    pub cost_round: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct TipRules {
    /// For each winner that is right
    pub winner: i32,
    /// For the closest guess of the winning score
    pub closest: i32,
    /// They are added to the standings, instead of only having their own
    pub in_standings: bool,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct GroupRules {
    pub groups: u32,
    /// How many of the players that count, best first
    pub counting: u32,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct MatchRules {
    /// Also a win for being in the better half
    pub median: bool,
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
        if self.weight.is_some_and(|w| w > 1_000) {
            return bad("The weight must be between 0 and 1000 %");
        }
        if let Some(h) = &self.hard_course {
            if !(1..=50).contains(&h.per_throw) || !(1..=200).contains(&h.most) {
                return bad("The bonus must be 1 to 50 % for each throw, and at most 200 %");
            }
        }
        if self
            .keepers
            .as_ref()
            .is_some_and(|k| !(1..=50).contains(&k.count))
        {
            return bad("Between 1 and 50 players can be kept");
        }
        if let Some(t) = &self.tips {
            if ![t.winner, t.closest].iter().all(|p| (0..=1_000).contains(p)) {
                return bad("A tip can give at most 1000 points");
            }
        }
        if let Some(g) = &self.groups {
            if !(2..=10).contains(&g.groups) || !(1..=g.groups).contains(&g.counting) {
                return bad("There can be 2 to 10 groups, and no more players can count");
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

/// What a new sub-tournament starts with.
pub(crate) fn for_sub(main: &fantasy_tournament::Model) -> Result<Option<String>> {
    if main.rules.is_none() {
        return Ok(None);
    }
    let rules = Rules {
        weight: None,
        keepers: None,
        guillotine: false,
        ..of(main)
    };
    serde_json::to_string(&rules)
        .map(Some)
        .map_err(|_| GenericError::UnknownError("The rules could not be saved"))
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
    let before = find(db, id).await?;
    let mut tournament = before.clone().into_active_model();
    if new.guillotine != before.guillotine_since.is_some() {
        // What has been played already does not eliminate anyone
        let since = new.guillotine.then(|| chrono::Utc::now().fixed_offset());
        tournament.guillotine_since = Set(since);
    }
    tournament.rules = Set(Some(json));
    tournament.update(db).await.map_err(db_error)?;
    Ok(())
}
