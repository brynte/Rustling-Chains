//! What the server sends and takes about captains, seasons, bids, trades, chat
//! and players.

use crate::types::{Division, Level, User};
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

/// A user or a disc golfer.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Named {
    pub id: i32,
    pub name: String,
}

/// "A, B and C"
pub fn names(all: &[Named]) -> String {
    match all {
        [] => String::new(),
        [one] => one.name.clone(),
        [first @ .., last] => {
            let first: Vec<_> = first.iter().map(|n| n.name.as_str()).collect();
            format!("{} and {}", first.join(", "), last.name)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rules {
    /// In percent. None without captains.
    pub captain: Option<i32>,
    pub triple_captains: u32,
    pub bench_boosts: u32,
    pub bids: Option<BidRules>,
    pub trades: bool,
    /// What the points are worth in the total, in percent.
    pub weight: Option<u32>,
    pub best_ball: bool,
    pub hard_course: Option<HardCourse>,
    pub keepers: Option<KeeperRules>,
    pub one_and_done: bool,
    pub tips: Option<TipRules>,
    pub groups: Option<GroupRules>,
    pub matches: Option<MatchRules>,
    pub guillotine: bool,
    /// Participants may let the computer play for them.
    pub autopilot: bool,
}

/// In percent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HardCourse {
    pub per_throw: u32,
    pub most: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeeperRules {
    pub count: u32,
    pub cost_round: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TipRules {
    pub winner: i32,
    pub closest: i32,
    pub in_standings: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupRules {
    pub groups: u32,
    pub counting: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MatchRules {
    pub median: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BidRules {
    pub budget: i32,
    /// 0 for Monday, None for every day.
    pub weekday: Option<u32>,
    /// In Sweden.
    pub hour: u32,
}

pub const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

impl BidRules {
    pub fn when(&self) -> String {
        let day = match self.weekday {
            Some(d) => format!("{}s", DAYS[d as usize % 7]),
            None => "Every day".to_owned(),
        };
        format!("{day} at {:02}:00 Swedish time", self.hour)
    }
}

/// 200 is "×2".
pub fn times(percent: i32) -> String {
    format!("×{}", f64::from(percent) / 100.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Joker {
    TripleCaptain,
    BenchBoost,
}

impl Joker {
    pub fn label(self) -> &'static str {
        match self {
            Self::TripleCaptain => "Triple captain",
            Self::BenchBoost => "Bench boost",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Lineup {
    pub rules: Rules,
    pub captain: Option<i32>,
    pub joker: Option<Joker>,
    pub triple_captains_left: u32,
    pub bench_boosts_left: u32,
    pub locked_for: Option<String>,
}

/// What someone had in a competition that has started.
#[derive(Clone, Debug, Deserialize)]
pub struct Played {
    pub user_id: i32,
    pub captain: Option<i32>,
    pub joker: Option<Joker>,
}

/// Who plays in the next competition.
#[derive(Clone, Debug, Deserialize)]
pub struct Registered {
    pub competition: String,
    /// False when PDGA has no list yet.
    pub known: bool,
    pub players: Vec<InDivision>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct InDivision {
    pub pdga_number: i32,
    pub division: Division,
}

impl Registered {
    /// In the division that the player was picked in. None when it is not known.
    pub fn plays(&self, player: i32, division: Option<Division>) -> Option<bool> {
        self.known.then(|| {
            self.players
                .iter()
                .any(|p| p.pdga_number == player && division.is_none_or(|d| d == p.division))
        })
    }

    /// For the line under a player's name.
    pub fn mark(&self, player: i32, division: Option<Division>) -> &'static str {
        match self.plays(player, division) {
            Some(true) => " · Plays next",
            Some(false) => " · ⚠ Not registered",
            None => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartSettings {
    pub name: String,
    pub starts_on: NaiveDate,
    /// None when everyone is in it.
    pub qualifiers: Option<i32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Standing {
    pub user: User,
    pub score: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Part {
    #[serde(flatten)]
    pub settings: PartSettings,
    pub competitions: Vec<String>,
    pub over: bool,
    /// Whether it is known who is in it.
    pub settled: bool,
    pub standings: Vec<Standing>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Season {
    pub parts: Vec<Part>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PastSeason {
    pub name: String,
    pub ended_at: DateTime<FixedOffset>,
    pub standings: Vec<Standing>,
    pub parts: Vec<(String, Vec<Standing>)>,
    pub competitions: Vec<Named>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Record {
    pub user: String,
    pub score: i32,
    pub competition: String,
    pub player: Option<Named>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct History {
    pub seasons: Vec<PastSeason>,
    pub best_competitions: Vec<Record>,
    pub best_players: Vec<Record>,
    pub wins: Vec<(String, u32)>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Bid {
    pub id: i32,
    pub user: Named,
    pub player: Named,
    pub drops: Option<Named>,
    pub amount: i32,
    pub status: String,
    pub reason: Option<String>,
    pub decided_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Money {
    pub user: Named,
    pub left: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Bids {
    pub rules: BidRules,
    pub decided_next: Option<DateTime<Utc>>,
    pub mine: Vec<Bid>,
    pub decided: Vec<Bid>,
    pub money: Vec<Money>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Offer {
    pub id: i32,
    pub from: Named,
    pub to: Named,
    pub gives: Vec<Named>,
    pub wants: Vec<Named>,
    pub message: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Message {
    pub id: i32,
    pub user: Named,
    pub text: String,
    pub at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Chat {
    /// The oldest first.
    pub messages: Vec<Message>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Board {
    pub notice: Option<String>,
    pub notice_at: Option<DateTime<Utc>>,
    pub unread: u64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Line {
    pub user: Named,
    pub score: i32,
    pub total: i32,
    pub rank: usize,
    /// Places up, or down when negative.
    pub climb: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Star {
    pub user: Named,
    pub player: Named,
    pub score: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Report {
    pub competition: String,
    pub lines: Vec<Line>,
    pub best_pick: Option<Star>,
    pub best_on_bench: Option<Star>,
    pub best_captain: Option<Star>,
    pub biggest_climb: Option<Line>,
}

/// How a disc golfer did hole by hole.
#[derive(Clone, Debug, Deserialize)]
pub struct HoleCounts {
    pub aces: u32,
    pub albatrosses: u32,
    pub eagles: u32,
    pub birdies: u32,
    pub bogeys: u32,
    pub double_bogeys: u32,
    pub worse: u32,
}

impl HoleCounts {
    /// "1 ace · 12 birdies · 3 bogeys"
    pub fn text(&self) -> String {
        [
            (self.aces, "ace", "aces"),
            (self.albatrosses, "albatross", "albatrosses"),
            (self.eagles, "eagle", "eagles"),
            (self.birdies, "birdie", "birdies"),
            (self.bogeys, "bogey", "bogeys"),
            (
                self.double_bogeys + self.worse,
                "double bogey or worse",
                "double bogeys or worse",
            ),
        ]
        .into_iter()
        .filter(|(n, ..)| *n > 0)
        .map(|(n, one, many)| format!("{n} {}", if n == 1 { one } else { many }))
        .collect::<Vec<_>>()
        .join(" · ")
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct PlayerResult {
    pub competition_id: i32,
    pub competition: String,
    pub level: Level,
    pub start_date: NaiveDate,
    pub placement: i32,
    pub rounds: usize,
    pub throws: i32,
    pub holes: Option<HoleCounts>,
    pub points: Option<i32>,
    pub points_to: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Profile {
    pub player: Named,
    pub division: Option<Division>,
    pub rating: Option<i32>,
    pub owner: Option<Named>,
    /// The tournament's coming competitions
    pub coming: Vec<Coming>,
    pub results: Vec<PlayerResult>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Coming {
    pub name: String,
    pub start_date: NaiveDate,
    /// None when PDGA has no list yet.
    pub registered: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts() {
        let n = |name: &str| Named {
            id: 1,
            name: name.into(),
        };
        assert_eq!(names(&[n("A"), n("B"), n("C")]), "A, B and C");
        assert_eq!(names(&[n("A")]), "A");
        assert_eq!((times(200), times(150)), ("×2".into(), "×1.5".into()));
        let bids = BidRules {
            budget: 100,
            weekday: Some(1),
            hour: 9,
        };
        assert_eq!(bids.when(), "Tuesdays at 09:00 Swedish time");
    }

    #[test]
    fn who_plays() {
        let mut r = Registered {
            competition: "Open".into(),
            known: true,
            players: vec![InDivision {
                pdga_number: 7,
                division: Division::Mp40,
            }],
        };
        assert_eq!((r.plays(7, None), r.plays(8, None)), (Some(true), Some(false)));
        assert_eq!(r.plays(7, Some(Division::Mp40)), Some(true));
        assert_eq!(r.plays(7, Some(Division::Mpo)), Some(false));
        r.known = false;
        assert_eq!((r.plays(7, None), r.mark(8, None)), (None, ""));
    }
}
