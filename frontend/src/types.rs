//! What the server sends and takes (see `service/src/dto`).

use crate::league::{Named, Rules};
use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// PDGA's divisions for pros and amateurs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Division {
    Mpo,
    Fpo,
    Mp40,
    Mp50,
    Mp55,
    Mp60,
    Mp65,
    Mp70,
    Mp75,
    Mp80,
    Fp40,
    Fp50,
    Fp55,
    Fp60,
    Fp65,
    Fp70,
    Fp75,
    Fp80,
    Ma1,
    Ma2,
    Ma3,
    Ma4,
    Fa1,
    Fa2,
    Fa3,
    Fa4,
    Ma40,
    Ma50,
    Ma55,
    Ma60,
    Ma65,
    Ma70,
    Ma75,
    Ma80,
    Fa40,
    Fa50,
    Fa55,
    Fa60,
    Fa65,
    Fa70,
    Fa75,
    Fa80,
    #[serde(other)]
    Unknown,
}

impl Division {
    /// In the order they are shown.
    pub const ALL: [Self; 42] = [
        Self::Mpo,
        Self::Fpo,
        Self::Mp40,
        Self::Mp50,
        Self::Mp55,
        Self::Mp60,
        Self::Mp65,
        Self::Mp70,
        Self::Mp75,
        Self::Mp80,
        Self::Fp40,
        Self::Fp50,
        Self::Fp55,
        Self::Fp60,
        Self::Fp65,
        Self::Fp70,
        Self::Fp75,
        Self::Fp80,
        Self::Ma1,
        Self::Ma2,
        Self::Ma3,
        Self::Ma4,
        Self::Fa1,
        Self::Fa2,
        Self::Fa3,
        Self::Fa4,
        Self::Ma40,
        Self::Ma50,
        Self::Ma55,
        Self::Ma60,
        Self::Ma65,
        Self::Ma70,
        Self::Ma75,
        Self::Ma80,
        Self::Fa40,
        Self::Fa50,
        Self::Fa55,
        Self::Fa60,
        Self::Fa65,
        Self::Fa70,
        Self::Fa75,
        Self::Fa80,
    ];

    /// What a new tournament has.
    pub const OPEN: [Self; 2] = [Self::Mpo, Self::Fpo];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mpo => "MPO",
            Self::Fpo => "FPO",
            Self::Mp40 => "MP40",
            Self::Mp50 => "MP50",
            Self::Mp55 => "MP55",
            Self::Mp60 => "MP60",
            Self::Mp65 => "MP65",
            Self::Mp70 => "MP70",
            Self::Mp75 => "MP75",
            Self::Mp80 => "MP80",
            Self::Fp40 => "FP40",
            Self::Fp50 => "FP50",
            Self::Fp55 => "FP55",
            Self::Fp60 => "FP60",
            Self::Fp65 => "FP65",
            Self::Fp70 => "FP70",
            Self::Fp75 => "FP75",
            Self::Fp80 => "FP80",
            Self::Ma1 => "MA1",
            Self::Ma2 => "MA2",
            Self::Ma3 => "MA3",
            Self::Ma4 => "MA4",
            Self::Fa1 => "FA1",
            Self::Fa2 => "FA2",
            Self::Fa3 => "FA3",
            Self::Fa4 => "FA4",
            Self::Ma40 => "MA40",
            Self::Ma50 => "MA50",
            Self::Ma55 => "MA55",
            Self::Ma60 => "MA60",
            Self::Ma65 => "MA65",
            Self::Ma70 => "MA70",
            Self::Ma75 => "MA75",
            Self::Ma80 => "MA80",
            Self::Fa40 => "FA40",
            Self::Fa50 => "FA50",
            Self::Fa55 => "FA55",
            Self::Fa60 => "FA60",
            Self::Fa65 => "FA65",
            Self::Fa70 => "FA70",
            Self::Fa75 => "FA75",
            Self::Fa80 => "FA80",
            Self::Unknown => "Unknown",
        }
    }

    /// Amateurs can also have divisions by age, such as MA40.
    pub fn is_amateur(self) -> bool {
        self.label()[1..].starts_with('A')
    }
}

/// For example "MPO, FPO and MP40".
pub fn division_names(divisions: &[Division]) -> String {
    let names: Vec<&str> = divisions.iter().map(|d| d.label()).collect();
    match names.split_last() {
        Some((last, others)) if !others.is_empty() => format!("{} and {last}", others.join(", ")),
        Some((last, _)) => (*last).to_owned(),
        None => String::new(),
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
    /// The look that was chosen.
    pub theme: Option<String>,
    /// The last day whose results are shown; none for all.
    pub results_until: Option<NaiveDate>,
    /// Results open before the first hole, and not live.
    pub results_from_start: bool,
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
    /// The main tournament's roster is for all of them.
    pub whole_roster: bool,
}

/// How many from a division that count in a competition.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Places {
    pub division: Division,
    pub count: i32,
}

/// The main tournament or a sub-tournament, with its own competitions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub tournament_id: i32,
    pub name: String,
    pub places: Vec<Places>,
}

#[derive(Debug, Serialize)]
pub struct CreateTournament {
    pub name: String,
    pub max_picks_per_user: i32,
    pub amount_in_bench: i32,
    pub shared_slots: bool,
    pub divisions: Vec<Division>,
    /// How many count, in a sub-tournament without a roster of its own.
    pub places: Vec<Places>,
}

/// What the owner can change afterwards.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TournamentSettings {
    pub name: String,
    pub owner_id: i32,
    pub max_picks_per_user: i32,
    pub bench_size: i32,
    /// The picks are for all divisions together, not for each.
    pub shared_slots: bool,
    pub divisions: Vec<Division>,
    /// One roster for the sub-tournaments too, in order of priority.
    pub whole_roster: bool,
    /// This and the sub-tournaments; empty in a sub-tournament.
    pub groups: Vec<Group>,
    /// The roster is that of the main tournament.
    pub in_main: bool,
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
    /// None when only the placement gives points.
    #[serde(default)]
    pub holes: Option<HolePoints>,
}

impl Scoring {
    /// Whether the places and tiers are the same.
    pub fn same_places(&self, other: &Self) -> bool {
        self.places == other.places && self.levels == other.levels
    }
}

/// Points for the holes, beside those for the placement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HolePoints {
    pub ace: i32,
    pub albatross: i32,
    pub eagle: i32,
    pub birdie: i32,
    pub par: i32,
    pub bogey: i32,
    pub double_bogey: i32,
    pub worse: i32,
    pub clean_round: i32,
    pub streak: i32,
}

impl Default for HolePoints {
    /// As in DGPT's own fantasy game.
    fn default() -> Self {
        Self {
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
        }
    }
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

/// Competitions that an admin has put together for owners to add in one go.
#[derive(Clone, Debug, Deserialize)]
pub struct CompetitionList {
    pub id: i32,
    pub name: String,
    pub competitions: Vec<ListedCompetition>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ListedCompetition {
    pub id: i32,
    /// None when it is not in PDGA's calendar yet.
    pub event_id: Option<i32>,
    pub name: String,
    pub level: Level,
    pub start_date: NaiveDate,
    pub end_date: Option<NaiveDate>,
}

impl ListedCompetition {
    pub fn about(&self) -> String {
        let end = if self.event_id.is_none() {
            " · Placeholder"
        } else {
            ""
        };
        format!(
            "{} · {}{end}",
            days(self.start_date, self.end_date),
            self.level.label()
        )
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
    /// Has no pro divisions.
    #[serde(default)]
    pub amateur: bool,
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
    /// The last day, when it is known.
    pub end_date: Option<NaiveDate>,
}

impl Competition {
    pub fn dates(&self) -> String {
        days(self.start_date, self.end_date)
    }

    /// The user has paused the results before its week.
    pub fn is_hidden(&self, until: Option<NaiveDate>) -> bool {
        until.is_some_and(|u| self.end_date.unwrap_or(self.start_date).max(self.start_date) > u)
    }

    /// Its page at PDGA, which a placeholder does not have.
    pub fn page(&self) -> Option<String> {
        (!is_placeholder(self.competition_id))
            .then(|| format!("https://www.pdga.com/tour/event/{}", self.competition_id))
    }
}

/// "9–11 April 2027", with only what is the same said once.
fn days(start: NaiveDate, end: Option<NaiveDate>) -> String {
    let last = end.filter(|e| *e > start).unwrap_or(start);
    let whole = last.format("%-d %B %Y");
    if last == start {
        whole.to_string()
    } else if start.year() != last.year() {
        format!("{} – {whole}", start.format("%-d %B %Y"))
    } else if start.month() != last.month() {
        format!("{} – {whole}", start.format("%-d %B"))
    } else {
        format!("{}–{whole}", start.day())
    }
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
    #[serde(default)]
    pub division: Option<Division>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Picks {
    pub picks: Vec<Pick>,
    pub owner: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Player {
    pub id: i32,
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

/// To share with anyone. None until the owner makes one.
#[derive(Clone, Debug, Deserialize)]
pub struct InviteLink {
    pub url: Option<String>,
}

/// An invitation that was sent by e-mail.
#[derive(Clone, Debug, Deserialize)]
pub struct Invitation {
    pub id: i32,
    pub email: String,
    pub sent: DateTime<FixedOffset>,
}

/// The competitions that are on, and what has changed in the scores.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Live {
    pub competitions: Vec<LiveCompetition>,
    pub recent_minutes: i64,
    pub recent: Vec<RecentChange>,
    /// Newest first.
    pub latest: Vec<LatestChange>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LiveCompetition {
    pub id: i32,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct RecentChange {
    pub competition_id: i32,
    pub user_id: i32,
    pub pdga_number: i32,
    pub change: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LatestChange {
    pub at: DateTime<FixedOffset>,
    pub competition_id: i32,
    pub user_id: i32,
    pub pdga_number: i32,
    pub player: String,
    pub before: i32,
    pub after: i32,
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
    /// There are no windows: free players are won by bids.
    Bids {
        decided_next: Option<DateTime<Utc>>,
    },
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
    /// None when any division will do.
    pub division: Option<Division>,
    pub empty: i32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct DraftNow {
    /// Where the draft is: a sub-tournament can be in its main tournament's.
    pub tournament_id: i32,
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
                "Take turns to put up a player that everyone can bid on. The highest bid wins when the time \
                 is up. Everyone has the same budget for the whole draft."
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
    /// Also fill the rosters of the sub-tournaments.
    pub all_rosters: bool,
    /// Then a player can be picked once for each of them.
    pub share_players: bool,
}

/// One of the tournaments that a draft can fill the rosters of.
#[derive(Clone, Debug, Deserialize)]
pub struct Roster {
    pub name: String,
    /// In every division, or in all when they are shared.
    pub slots: i32,
    pub shared: bool,
    pub divisions: Vec<Division>,
    /// Those that exist now.
    pub picks: u64,
}

impl Roster {
    /// How many players each participant gets.
    pub fn size(&self) -> i32 {
        if self.shared {
            self.slots
        } else {
            self.slots * self.divisions.len() as i32
        }
    }

    /// How many of them have to be from these divisions.
    pub fn needs(&self, divisions: &[Division]) -> usize {
        let within = self.divisions.iter().filter(|d| divisions.contains(d)).count();
        if !self.shared {
            self.slots as usize * within
        } else if within == self.divisions.len() {
            self.slots as usize
        } else {
            0
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StartDraft {
    #[serde(flatten)]
    pub settings: DraftSettings,
    pub remove_picks: bool,
}

/// A draft that starts by itself.
#[derive(Clone, Debug, Deserialize)]
pub struct PlannedDraft {
    pub starts_at: DateTime<Utc>,
    /// Otherwise it waits for the owner.
    pub automatic: bool,
    pub draft: StartDraft,
    /// Why it did not start.
    pub problem: Option<String>,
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
    /// Its place in the draft's list.
    pub roster: usize,
    pub price: Option<i32>,
}

/// The player that is being bid for.
#[derive(Clone, Debug, Deserialize)]
pub struct Lot {
    pub pdga_number: i32,
    pub player: String,
    pub division: Division,
    pub roster: usize,
    pub bid: i32,
    pub bidder: i32,
    pub can_bid: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Draft {
    pub status: DraftStatus,
    pub settings: DraftSettings,
    /// The tournament itself first, and then its sub-tournaments if they are in it.
    pub rosters: Vec<Roster>,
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

    /// Empty slots in a division of a roster.
    fn free(&self, user: i32, roster: usize, division: Division) -> i32 {
        let Some(r) = self
            .rosters
            .get(roster)
            .filter(|r| r.divisions.contains(&division))
        else {
            return 0;
        };
        let has = self
            .picks
            .iter()
            .filter(|p| p.user_id == user && p.roster == roster && (r.shared || p.division == division))
            .count();
        r.slots - has as i32
    }

    fn is_taken(&self, player: i32, roster: usize) -> bool {
        let same = |p: i32, r: usize| p == player && (r == roster || !self.settings.share_players);
        self.picks.iter().any(|p| same(p.pdga_number, p.roster))
            || self.lot.iter().any(|l| same(l.pdga_number, l.roster))
    }

    /// Who has the player, or that there is bidding. None if nobody has.
    pub fn taken_by(&self, player: i32, me: i32) -> Option<String> {
        if self.lot.as_ref().is_some_and(|l| l.pdga_number == player) {
            return Some("Being bid for".to_owned());
        }
        let who: Vec<String> = self
            .picks
            .iter()
            .filter(|p| p.pdga_number == player)
            .map(|p| {
                let name = if p.user_id == me {
                    "you"
                } else {
                    self.name(p.user_id)
                };
                let to = self
                    .roster_name(p.roster)
                    .map_or(String::new(), |r| format!(" ({r})"));
                format!("{name}{to}")
            })
            .collect();
        (!who.is_empty()).then(|| format!("Taken by {}", who.join(", ")))
    }

    /// Whether anyone can still get the player.
    pub fn is_gone(&self, player: i32, division: Division) -> bool {
        !(0..self.rosters.len())
            .any(|r| self.rosters[r].divisions.contains(&division) && !self.is_taken(player, r))
    }

    /// The rosters that the user can pick the player to.
    pub fn open_rosters(&self, user: i32, player: i32, division: Division) -> Vec<usize> {
        (0..self.rosters.len())
            .filter(|r| self.free(user, *r, division) > 0 && !self.is_taken(player, *r))
            .collect()
    }

    /// Named only when there are several.
    pub fn roster_name(&self, roster: usize) -> Option<&str> {
        let r = self.rosters.get(roster).filter(|_| self.rosters.len() > 1)?;
        Some(&r.name)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct DraftPageData {
    /// The latest one, which may be over.
    pub draft: Option<Draft>,
    /// The main tournament, when its draft is filling this roster too.
    pub going_on_in: Option<i32>,
    /// As they are now: the tournament itself, and then its sub-tournaments.
    pub rosters: Vec<Roster>,
    pub planned: Option<PlannedDraft>,
    pub wishes: Vec<i32>,
    pub notes: Vec<DraftNote>,
}

/// The user's own comment on a player.
#[derive(Clone, Debug, Deserialize)]
pub struct DraftNote {
    pub pdga_number: i32,
    pub text: String,
}

/// Someone who can be picked.
#[derive(Clone, Debug, Deserialize)]
pub struct PoolPlayer {
    pub pdga_number: i32,
    pub name: String,
    pub division: Division,
    pub rating: Option<i32>,
    /// How likely the player is to be in the tournament's coming competitions,
    /// from 0 to 1.
    pub plays: f32,
    /// On how many of the lists of who is registered, for the coming competitions.
    pub registered: usize,
    pub lists: usize,
    /// Two letters.
    pub country: Option<String>,
    /// By standings or ranking, see `player_order`.
    pub places: BTreeMap<String, i32>,
}

impl PoolPlayer {
    pub fn about(&self) -> String {
        format!("{} · PDGA {}", self.about_without_number(), self.pdga_number)
    }

    pub fn about_without_number(&self) -> String {
        let rating = self.rating.map_or(String::new(), |r| format!(" · Rating {r}"));
        let registered = match (self.registered, self.lists) {
            (_, 0) => String::new(),
            (0, 1) => " · Not registered".to_owned(),
            (1, 1) => " · Registered".to_owned(),
            (n, of) => format!(" · Registered for {n} of {of}"),
        };
        let from = self.country.as_ref().map_or(String::new(), |c| format!(" · {c}"));
        format!("{}{rating}{from}{registered}", self.division.label())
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
/// A draft that will start by itself.
#[derive(Clone, Debug, Deserialize)]
pub struct DraftSoon {
    /// The main tournament, when its draft fills the roster of this one too.
    pub tournament_id: i32,
    pub starts_at: DateTime<Utc>,
    /// Otherwise it waits for the owner.
    pub automatic: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TournamentStatus {
    pub tournament_id: i32,
    pub parent_id: Option<i32>,
    pub name: String,
    /// False for an admin who only looks.
    pub member: bool,
    /// Set while a draft is going on.
    pub draft: Option<DraftNow>,
    pub draft_soon: Option<DraftSoon>,
    pub window: ExchangeWindow,
    /// A draft would open the window.
    pub opens_after_draft: bool,
    /// The divisions share the slots of a roster.
    pub shared_slots: bool,
    pub running: Option<String>,
    pub next: Option<NextCompetition>,
    pub missing: Vec<Missing>,
    /// Those in the roster who are not registered for the next competition.
    pub not_playing: Vec<Named>,
    pub rules: Rules,
    /// Here or in the main tournament.
    pub roster_in: i32,
    /// How many count in each tournament's competitions, when there is one
    /// roster for all.
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Notification {
    pub id: i32,
    pub tournament_id: i32,
    /// What it is about, within the tournament's address.
    pub page: String,
    pub title: String,
    pub body: String,
    pub created_at: DateTime<FixedOffset>,
    pub read: bool,
    /// Tells how a competition went.
    pub result: bool,
}

#[derive(Debug, Deserialize)]
pub struct Inbox {
    pub unread: u64,
    /// New posts and answers on the bulletin board.
    pub forum: i64,
    /// From the admins, to pop up.
    pub message: Option<crate::broadcast::Broadcast>,
    /// The latest first.
    pub items: Vec<Notification>,
}

/// Which notifications also come by e-mail.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MailSettings {
    pub window: bool,
    pub roster: bool,
    pub draft: bool,
    /// Bids and trades.
    pub deals: bool,
    pub report: bool,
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
    pub shared_slots: bool,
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
    fn dates_of_competitions() {
        let day = |d: &str| d.parse::<NaiveDate>().unwrap();
        for (start, end, expected) in [
            ("2027-04-09", Some("2027-04-11"), "9–11 April 2027"),
            ("2027-04-30", Some("2027-05-02"), "30 April – 2 May 2027"),
            (
                "2026-12-31",
                Some("2027-01-02"),
                "31 December 2026 – 2 January 2027",
            ),
            ("2027-01-03", Some("2027-01-03"), "3 January 2027"),
            ("2027-01-03", None, "3 January 2027"),
        ] {
            assert_eq!(days(day(start), end.map(day)), expected);
        }
    }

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
        for d in Division::ALL {
            assert_eq!(serde_json::to_value(d).unwrap(), d.label());
        }
        assert!(
            Division::Fa1.is_amateur() && !Division::Mp40.is_amateur() && !Division::Unknown.is_amateur()
        );
        assert_eq!(division_names(&d[..2]), "MPO and FPO");
        assert_eq!(division_names(&Division::ALL[..3]), "MPO, FPO and MP40");
    }
}
