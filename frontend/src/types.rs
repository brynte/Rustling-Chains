//! What the server sends and takes (see `service/src/dto`).

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Division {
    #[serde(rename = "MPO")]
    Mpo,
    #[serde(rename = "FPO")]
    Fpo,
    #[serde(other)]
    Unknown,
}

impl Division {
    pub const ALL: [Self; 2] = [Self::Mpo, Self::Fpo];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mpo => "MPO",
            Self::Fpo => "FPO",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InvitationStatus {
    Accepted,
    Pending,
    Declined,
}

impl InvitationStatus {
    pub const ALL: [Self; 3] = [Self::Accepted, Self::Pending, Self::Declined];

    pub fn label(self) -> &'static str {
        match self {
            Self::Accepted => "Accepted",
            Self::Pending => "Invited",
            Self::Declined => "Declined",
        }
    }
}

/// The logged in user.
#[derive(Clone, Debug, Deserialize)]
pub struct Me {
    pub id: i32,
    pub username: String,
    pub admin: bool,
    /// Missing for accounts from before addresses were required.
    pub email: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Tournament {
    pub id: i32,
    pub name: String,
    pub owner_id: i32,
    pub invitation_status: InvitationStatus,
    /// The main tournament, when this is a part of one.
    pub parent_id: Option<i32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Part {
    pub id: i32,
    pub name: String,
}

/// A tournament and its sub-tournaments.
#[derive(Debug, Deserialize)]
pub struct Parts {
    pub main: Part,
    pub subs: Vec<Part>,
}

#[derive(Debug, Serialize)]
pub struct CreateTournament {
    pub name: String,
    pub max_picks_per_user: i32,
    pub amount_in_bench: i32,
    pub divisions: Vec<Division>,
}

/// What the owner can change afterwards.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TournamentSettings {
    pub name: String,
    pub owner_id: i32,
    pub max_picks_per_user: i32,
    pub bench_size: i32,
    pub divisions: Vec<Division>,
    /// Whether to remove the picks whose slot or division disappears.
    pub remove_picks: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct User {
    pub id: i32,
    pub username: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Participant {
    pub user: User,
    pub score: i32,
}

/// What the places and tiers are worth in a tournament.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scoring {
    pub places: Vec<u32>,
    /// In percent.
    pub levels: BTreeMap<Level, u32>,
}

#[derive(Debug, Deserialize)]
pub struct Preset {
    pub name: String,
    pub about: String,
    pub scoring: Scoring,
}

#[derive(Debug, Deserialize)]
pub struct TournamentScoring {
    pub current: Scoring,
    pub presets: Vec<Preset>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Level {
    Major,
    Playoff,
    ElitePlus,
    Elite,
    Jomez,
    ATier,
    BTier,
    CTier,
    League,
}

impl Level {
    pub const ALL: [Self; 9] = [
        Self::Major,
        Self::Playoff,
        Self::ElitePlus,
        Self::Elite,
        Self::Jomez,
        Self::ATier,
        Self::BTier,
        Self::CTier,
        Self::League,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Major => "Major",
            Self::Playoff => "Playoff",
            Self::ElitePlus => "Elite+",
            Self::Elite => "Elite",
            Self::Jomez => "Jomez",
            Self::ATier => "A-tier",
            Self::BTier => "B-tier",
            Self::CTier => "C-tier",
            Self::League => "League",
        }
    }
}

/// An event in PDGA's calendar that has not been played yet.
#[derive(Clone, Debug, Deserialize)]
pub struct UpcomingEvent {
    pub id: u32,
    pub name: String,
    pub level: Level,
    pub dates: String,
    pub city: String,
    pub region: Option<String>,
    pub country: String,
}

impl UpcomingEvent {
    /// The year and month that it starts, from dates such as "May 27 - 30, 2027"
    /// or "November 6, 2026 - January 1, 2027".
    pub fn month(&self) -> Option<(i32, u32)> {
        let month: chrono::Month = self.dates.split_whitespace().next()?.parse().ok()?;
        let year = self
            .dates
            .split(|c: char| !c.is_ascii_digit())
            .find(|n| n.len() == 4)?;
        Some((year.parse().ok()?, month.number_from_month()))
    }

    pub fn place(&self) -> String {
        let parts = [
            self.city.as_str(),
            self.region.as_deref().unwrap_or(""),
            &self.country,
        ];
        let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        parts.join(", ")
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Calendar {
    pub events: Vec<UpcomingEvent>,
    /// The server is still collecting them.
    pub fetching: bool,
    pub failed: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Competition {
    pub name: String,
    pub competition_id: i32,
    pub level: Level,
    pub start_date: NaiveDate,
}

/// A competition that is not in PDGA's calendar yet has a negative id.
pub fn is_placeholder(competition: i32) -> bool {
    competition < 0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pick {
    pub slot: i32,
    pub pdga_number: i32,
    pub name: Option<String>,
    #[serde(default)]
    pub benched: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Picks {
    pub picks: Vec<Pick>,
    pub owner: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Player {
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PlayerScore {
    pub player: Player,
    pub score: i32,
    pub placement: u32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct CompetitionScores {
    pub scores: Vec<PlayerScore>,
    pub total_score: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct UserScores {
    pub user: User,
    pub competition_scores: CompetitionScores,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub enum ExchangeWindow {
    AllowedToExchange,
    AllowedToReorder {
        window_opens_at: DateTime<FixedOffset>,
    },
    Closed,
    /// No competition is planned or finished yet.
    NotScheduled,
}

#[derive(Clone, Debug, Deserialize)]
pub struct NextCompetition {
    pub name: String,
    pub start_date: NaiveDate,
    /// When that day begins (UTC).
    pub starts_at: DateTime<Utc>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Missing {
    pub division: Division,
    pub empty: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct DraftNow {
    pub paused: bool,
    pub my_turn: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DraftModel {
    Snake,
    ThirdRoundReversal,
    ThueMorse,
    Linear,
    RandomRounds,
    Auction,
}

impl DraftModel {
    pub const ALL: [Self; 6] = [
        Self::Snake,
        Self::ThirdRoundReversal,
        Self::ThueMorse,
        Self::Linear,
        Self::RandomRounds,
        Self::Auction,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Snake => "Snake",
            Self::ThirdRoundReversal => "Snake with third round reversal",
            Self::ThueMorse => "Thue-Morse",
            Self::Linear => "Fixed order",
            Self::RandomRounds => "New random order every round",
            Self::Auction => "Auction",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Self::Snake => "The order turns every round: 1-2-3, 3-2-1, 1-2-3.",
            Self::ThirdRoundReversal => {
                "As snake, but round 3 goes the same way as round 2. It evens out the advantage of picking \
                 first."
            }
            Self::ThueMorse => {
                "Takes turns at taking turns. With two: 1-2, 2-1, 2-1, 1-2. With more, another one starts \
                 each round: 1-2-3, 2-3-1, 3-1-2, 2-3-1."
            }
            Self::Linear => "The same order every round: 1-2-3, 1-2-3. Good with last place first.",
            Self::RandomRounds => "The order of every round is drawn when the draft starts.",
            Self::Auction => {
                "Take turns to put up a player. Everyone bids from the same budget, and the highest bid \
                 gets the player."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderBy {
    Random,
    WorstFirst,
    Manual,
}

impl OrderBy {
    pub const ALL: [Self; 3] = [Self::Random, Self::WorstFirst, Self::Manual];

    pub fn label(self) -> &'static str {
        match self {
            Self::Random => "Random",
            Self::WorstFirst => "Last in the standings first",
            Self::Manual => "I choose",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DraftSettings {
    pub model: DraftModel,
    pub order_by: OrderBy,
    pub order: Vec<i32>,
    /// None for no limit.
    pub seconds: Option<i64>,
    pub bid_seconds: i64,
    pub budget: i32,
}

#[derive(Serialize)]
pub struct StartDraft {
    #[serde(flatten)]
    pub settings: DraftSettings,
    pub remove_picks: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum DraftStatus {
    Running,
    Paused,
    Done,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Team {
    pub user_id: i32,
    pub name: String,
    pub empty: i32,
    /// Only in an auction.
    pub money: Option<i32>,
    pub highest_bid: Option<i32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Drafted {
    pub user_id: i32,
    pub pdga_number: i32,
    pub player: String,
    pub division: Division,
    pub price: Option<i32>,
}

/// The player that is being bid for.
#[derive(Clone, Debug, Deserialize)]
pub struct Lot {
    pub pdga_number: i32,
    pub player: String,
    pub division: Division,
    pub bid: i32,
    pub bidder: i32,
    pub can_bid: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Draft {
    pub status: DraftStatus,
    pub settings: DraftSettings,
    pub slots: i32,
    /// In the order of the first round.
    pub teams: Vec<Team>,
    pub picks: Vec<Drafted>,
    pub on_clock: Option<i32>,
    pub coming: Vec<i32>,
    pub lot: Option<Lot>,
    pub seconds_left: Option<f64>,
}

impl Draft {
    pub fn is_auction(&self) -> bool {
        self.settings.model == DraftModel::Auction
    }

    pub fn name(&self, user: i32) -> &str {
        self.teams
            .iter()
            .find(|t| t.user_id == user)
            .map_or("?", |t| &t.name)
    }

    /// Empty slots in a division.
    pub fn free(&self, user: i32, division: Division) -> i32 {
        let has = self
            .picks
            .iter()
            .filter(|p| p.user_id == user && p.division == division)
            .count();
        self.slots - has as i32
    }

    pub fn taken(&self) -> std::collections::HashSet<i32> {
        self.picks
            .iter()
            .map(|p| p.pdga_number)
            .chain(self.lot.iter().map(|l| l.pdga_number))
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct DraftPageData {
    /// The latest one, which may be over.
    pub draft: Option<Draft>,
    pub slots: i32,
    pub divisions: Vec<Division>,
    pub picks: u64,
    pub wishes: Vec<i32>,
}

/// Someone who can be picked.
#[derive(Clone, Debug, Deserialize)]
pub struct PoolPlayer {
    pub pdga_number: i32,
    pub name: String,
    pub division: Division,
    pub rating: Option<i32>,
}

impl PoolPlayer {
    pub fn about(&self) -> String {
        let rating = self.rating.map_or(String::new(), |r| format!(" · Rating {r}"));
        format!("{}{rating} · #{}", self.division.label(), self.pdga_number)
    }

    /// Whether the name or number has all of the words, given in lower case.
    pub fn matches(&self, words: &[String]) -> bool {
        let name = self.name.to_lowercase();
        let number = self.pdga_number.to_string();
        words
            .iter()
            .all(|w| name.contains(w.as_str()) || number.starts_with(w.as_str()))
    }
}

/// Where the user stands in a tournament before its next competition.
#[derive(Clone, Debug, Deserialize)]
pub struct TournamentStatus {
    pub tournament_id: i32,
    pub parent_id: Option<i32>,
    pub name: String,
    /// False for an admin who only looks.
    pub member: bool,
    /// Set while a draft is going on.
    pub draft: Option<DraftNow>,
    pub window: ExchangeWindow,
    pub running: Option<String>,
    pub next: Option<NextCompetition>,
    pub missing: Vec<Missing>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Notification {
    pub id: i32,
    pub tournament_id: i32,
    pub title: String,
    pub body: String,
    pub created_at: DateTime<FixedOffset>,
    pub read: bool,
}

#[derive(Debug, Deserialize)]
pub struct Inbox {
    pub unread: u64,
    /// The latest first.
    pub items: Vec<Notification>,
}

/// Which notifications also come by e-mail.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MailSettings {
    pub window: bool,
    pub roster: bool,
    pub draft: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompetitionStatus {
    NotStarted,
    Running,
    Finished,
}

impl CompetitionStatus {
    pub const ALL: [Self; 3] = [Self::NotStarted, Self::Running, Self::Finished];

    pub fn label(self) -> &'static str {
        match self {
            Self::NotStarted => "Not started",
            Self::Running => "Running",
            Self::Finished => "Finished",
        }
    }
}

/// Everything on the site, for admins (`service/src/admin.rs`).
#[derive(Clone, Debug, Deserialize)]
pub struct Overview {
    pub users: Vec<AdminUser>,
    pub tournaments: Vec<AdminTournament>,
    pub competitions: Vec<AdminCompetition>,
}

impl Overview {
    pub fn username(&self, id: i32) -> &str {
        self.users
            .iter()
            .find(|u| u.id == id)
            .map_or("Unknown user", |u| &u.username)
    }

    pub fn competition(&self, id: i32) -> Option<&AdminCompetition> {
        self.competitions.iter().find(|c| c.id == id)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct AdminUser {
    pub id: i32,
    pub username: String,
    pub email: Option<String>,
    pub admin: bool,
    pub tournaments: usize,
    pub sessions: usize,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AdminTournament {
    pub id: i32,
    pub name: String,
    pub owner_id: i32,
    pub max_picks_per_user: i32,
    pub bench_size: i32,
    pub parent_id: Option<i32>,
    pub divisions: Vec<Division>,
    pub participants: usize,
    pub competitions: Vec<i32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AdminCompetition {
    pub id: i32,
    pub name: String,
    pub level: Level,
    pub status: CompetitionStatus,
    pub start_date: NaiveDate,
    pub ended_at: Option<DateTime<FixedOffset>>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TournamentDetails {
    pub members: Vec<Member>,
    pub picks: Vec<AdminPick>,
    pub scores: Vec<AdminScore>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Member {
    pub user_id: i32,
    pub status: InvitationStatus,
    pub score: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AdminPick {
    pub id: i32,
    pub user_id: i32,
    pub division: Division,
    pub slot: i32,
    pub pdga_number: i32,
    pub name: String,
    pub benched: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct AdminScore {
    pub id: i32,
    pub user_id: i32,
    pub competition_id: i32,
    pub pdga_number: i32,
    pub name: String,
    pub score: i32,
    /// Set by an admin, so not touched by the automatic calculation.
    pub manual: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_server_sends() {
        let w: ExchangeWindow =
            serde_json::from_str(r#"{"AllowedToReorder":{"window_opens_at":"2024-07-01T08:00:00+02:00"}}"#)
                .unwrap();
        assert!(matches!(w, ExchangeWindow::AllowedToReorder { .. }));
        assert_eq!(
            serde_json::from_str::<ExchangeWindow>(r#""Closed""#).unwrap(),
            ExchangeWindow::Closed
        );
        let s: UserScores = serde_json::from_str(
            r#"{"user":{"id":1,"username":"a"},"competition_scores":{"scores":[{"player":{"name":"P","id":7},"score":100,"placement":1}],"total_score":100}}"#,
        )
        .unwrap();
        assert_eq!(s.competition_scores.total_score, 100);
        let d: Vec<Division> = serde_json::from_str(r#"["MPO","FPO","XYZ"]"#).unwrap();
        assert_eq!(d, [Division::Mpo, Division::Fpo, Division::Unknown]);
    }
}
