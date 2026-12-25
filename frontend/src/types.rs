//! What the server sends and takes (see `service/src/dto`).

use chrono::{DateTime, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};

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
}

#[derive(Debug, Serialize)]
pub struct CreateTournament {
    pub name: String,
    pub max_picks_per_user: i32,
    pub divisions: Vec<Division>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Level {
    Major,
    Playoff,
    ElitePlus,
    Elite,
    Silver,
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
        Self::Silver,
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
            Self::Silver => "Silver",
            Self::ATier => "A-tier",
            Self::BTier => "B-tier",
            Self::CTier => "C-tier",
            Self::League => "League",
        }
    }

    /// Whether an event that PDGA has in the tier `listed` can be one of these.
    pub fn includes(self, listed: Self) -> bool {
        self == listed || (self == Self::Silver && listed == Self::ATier)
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
