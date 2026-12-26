//! What the server sends about the total, side games, matches, the guillotine,
//! kept players and the computer.

use crate::league::{GroupRules, KeeperRules, Named, TipRules};
use crate::types::{Division, User};
use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Deserialize)]
pub struct Column {
    pub id: i32,
    pub name: String,
    /// In percent.
    pub weight: u32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TotalRow {
    pub user: User,
    /// In the order of the columns.
    pub scores: Vec<i32>,
    pub total: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Total {
    pub parts: Vec<Column>,
    pub rows: Vec<TotalRow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Game {
    OneAndDone,
    Tips,
    Groups,
}

impl Game {
    pub fn label(self) -> &'static str {
        match self {
            Self::OneAndDone => "One and done",
            Self::Tips => "Predictions",
            Self::Groups => "Rating groups",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Chosen {
    pub player: i32,
    pub division: Division,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub players: Vec<Chosen>,
    pub score: Option<i32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Entry {
    pub user: Named,
    pub game: Game,
    pub choice: Choice,
    pub score: Option<i32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SideCompetition {
    pub id: i32,
    pub name: String,
    pub start_date: NaiveDate,
    pub open: bool,
    pub over: bool,
    /// Only the user's own while it is open.
    pub entries: Vec<Entry>,
    /// Who can be chosen, while it is open.
    pub players: Vec<Chosen>,
    pub groups: Vec<Vec<Chosen>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SideRow {
    pub user: Named,
    pub score: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SideTable {
    pub game: Game,
    pub rows: Vec<SideRow>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Sides {
    pub one_and_done: bool,
    pub tips: Option<TipRules>,
    pub groups: Option<GroupRules>,
    pub divisions: Vec<Division>,
    pub competitions: Vec<SideCompetition>,
    pub used: Vec<i32>,
    pub tables: Vec<SideTable>,
    pub names: HashMap<i32, String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Side {
    pub user: Named,
    pub score: Option<i32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Round {
    pub competition_id: i32,
    pub competition: String,
    pub started: bool,
    pub over: bool,
    pub median: Option<f32>,
    pub matches: Vec<Vec<Side>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MatchRow {
    pub user: Named,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub score: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Matches {
    pub on: bool,
    pub median: bool,
    pub table: Vec<MatchRow>,
    pub rounds: Vec<Round>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Out {
    pub user: Named,
    pub competition: String,
    pub at: DateTime<FixedOffset>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Guillotine {
    pub on: bool,
    pub left: Vec<Named>,
    pub out: Vec<Out>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Keepers {
    pub rules: Option<KeeperRules>,
    pub players: Vec<i32>,
    pub rounds: HashMap<i32, i32>,
    pub settled: bool,
}

/// Both days are included.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Period {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Away {
    pub user: Named,
    pub period: Period,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Computers {
    pub computers: Vec<Named>,
    pub autopilot: bool,
    pub away: Vec<Away>,
}
