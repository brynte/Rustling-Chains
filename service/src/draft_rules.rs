//! The rules of a draft, without the database: whose turn it is, who may take
//! whom, and what an auction costs. The web app has this file too, for its practice
//! drafts, and gives it a `Division` and a `GenericError` of its own.

use crate::dto::Division;
use crate::error::GenericError;
use rand::seq::SliceRandom;
use rand::Rng;
#[cfg(feature = "schema")]
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, GenericError>;

const LONGEST: i64 = 7 * 24 * 3600;

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum DraftModel {
    /// Every other round backwards
    Snake,
    /// As snake, but the third round goes the same way as the second
    ThirdRoundReversal,
    /// The Thue-Morse sequence, for any number of participants: pick k goes to
    /// the digit sum of k in base n, modulo n
    ThueMorse,
    /// The same order every round
    Linear,
    /// A new random order every round
    RandomRounds,
    /// Take turns to put up a player, who goes to the highest bid
    Auction,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum OrderBy {
    Random,
    /// Last in the standings first
    WorstFirst,
    /// As given in `order`
    Manual,
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DraftSettings {
    pub model: DraftModel,
    pub order_by: OrderBy,
    #[serde(default)]
    pub order: Vec<i32>,
    /// To pick or put up a player; none for no limit
    pub seconds: Option<i64>,
    /// After the latest bid in an auction
    pub bid_seconds: i64,
    /// For each participant in an auction
    pub budget: i32,
    /// Also fill the rosters of the sub-tournaments
    #[serde(default)]
    pub all_rosters: bool,
    /// Then a player can be picked once for each of them, or only once in all
    #[serde(default)]
    pub share_players: bool,
}

/// What each participant fills in one of the tournaments of the draft.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Roster {
    pub tournament: i32,
    /// In every division, or in all when they are shared
    pub slots: i32,
    #[serde(default)]
    pub shared: bool,
    pub divisions: Vec<Division>,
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
    fn needs(&self, divisions: &[Division]) -> usize {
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

/// Whether there are players for everyone: in each division, for each roster and
/// in all. `count` tells how many there are in some divisions together.
pub fn enough(
    rosters: &[&Roster],
    participants: usize,
    share: bool,
    count: impl Fn(&[Division]) -> usize,
) -> bool {
    let mut all: Vec<Division> = rosters.iter().flat_map(|r| r.divisions.clone()).collect();
    all.sort_unstable();
    all.dedup();
    let mut groups = all
        .iter()
        .map(std::slice::from_ref)
        .chain(rosters.iter().map(|r| &r.divisions[..]))
        .chain([&all[..]]);
    groups.all(|divisions| {
        let needs = rosters.iter().map(|r| r.needs(divisions));
        let each: usize = if share {
            needs.max().unwrap_or(0)
        } else {
            needs.sum()
        };
        participants * each <= count(divisions)
    })
}

impl DraftSettings {
    /// `slots` is how many players each participant gets.
    pub fn check(&self, slots: i32) -> Result<()> {
        if self.seconds.is_some_and(|s| !(5..=LONGEST).contains(&s)) {
            return Err(GenericError::BadRequest(
                "The time for a pick must be between 5 seconds and 7 days",
            ));
        }
        if self.model == DraftModel::Auction {
            if !(5..=LONGEST).contains(&self.bid_seconds) {
                return Err(GenericError::BadRequest(
                    "The time for a bid must be between 5 seconds and 7 days",
                ));
            }
            if !(slots..=1_000_000).contains(&self.budget) {
                return Err(GenericError::BadRequest(
                    "The budget must be at least 1 for each pick, and at most 1000000",
                ));
            }
        }
        Ok(())
    }
}

#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum DraftStatus {
    Running,
    Paused,
    Done,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Made {
    pub user: i32,
    pub player: i32,
    pub division: Division,
    /// 0 is the tournament of the draft, and then come its `subs`
    #[serde(default)]
    pub roster: usize,
    pub slot: i32,
    /// Only in an auction
    pub price: Option<i32>,
    /// Where in the order this was, to return to when it is undone
    turn: usize,
    /// Stayed from last season, for the pick of this round
    #[serde(default)]
    pub kept: Option<i32>,
}

/// A player who stays with a participant from last season.
#[derive(Clone, Debug, PartialEq)]
pub struct Keep {
    pub user: i32,
    pub player: i32,
    pub division: Division,
    /// From 1. None gives up the last rounds.
    pub round: Option<i32>,
    /// In an auction
    pub price: Option<i32>,
}

/// The player that is being bid for.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Lot {
    pub player: i32,
    pub division: Division,
    #[serde(default)]
    pub roster: usize,
    pub bid: i32,
    pub bidder: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Draft {
    /// When it started, which tells drafts of the same tournament apart
    pub started: i64,
    pub settings: DraftSettings,
    /// The tournament's own roster, as in `Roster`
    pub slots: i32,
    #[serde(default)]
    pub shared: bool,
    pub divisions: Vec<Division>,
    /// The other rosters that are filled in the same draft
    #[serde(default)]
    pub subs: Vec<Roster>,
    pub status: DraftStatus,
    /// The first round
    pub order: Vec<i32>,
    /// All rounds. Those who are done are passed over.
    turns: Vec<i32>,
    turn: usize,
    pub picks: Vec<Made>,
    pub lot: Option<Lot>,
    /// What was left of the time when it was paused
    pub seconds_left: Option<i64>,
    /// Those who have left the tournament
    #[serde(skip)]
    pub gone: Vec<i32>,
}

/// `base` is at least 2.
fn digit_sum(mut number: usize, base: usize) -> usize {
    let mut sum = 0;
    while number > 0 {
        sum += number % base;
        number /= base;
    }
    sum
}

fn turns(model: DraftModel, order: &[i32], rounds: usize, rng: &mut impl Rng) -> Vec<i32> {
    (0..rounds)
        .flat_map(|round| {
            let mut order = order.to_vec();
            let backwards = match model {
                DraftModel::Snake => round % 2 == 1,
                DraftModel::ThirdRoundReversal => round == 1 || (round >= 2 && round % 2 == 0),
                DraftModel::ThueMorse
                | DraftModel::Linear
                | DraftModel::RandomRounds
                | DraftModel::Auction => false,
            };
            if backwards {
                order.reverse();
            }
            // Within a round only the last digit changes, so it is the same order
            // with another one first
            if model == DraftModel::ThueMorse && order.len() > 1 {
                let n = order.len();
                order.rotate_left(digit_sum(round, n) % n);
            }
            if model == DraftModel::RandomRounds && round > 0 {
                order.shuffle(rng);
            }
            order
        })
        .collect()
}

impl Draft {
    pub fn new(
        settings: DraftSettings,
        order: Vec<i32>,
        main: Roster,
        subs: Vec<Roster>,
        started: i64,
        rng: &mut impl Rng,
    ) -> Self {
        let rounds = std::iter::once(&main)
            .chain(&subs)
            .map(|r| r.size() as usize)
            .sum();
        Self {
            started,
            turns: turns(settings.model, &order, rounds, rng),
            settings,
            slots: main.slots,
            shared: main.shared,
            divisions: main.divisions,
            subs,
            status: DraftStatus::Running,
            order,
            turn: 0,
            picks: Vec::new(),
            lot: None,
            seconds_left: None,
            gone: Vec::new(),
        }
    }

    /// Before anyone has picked: these are in the rosters already. Those that there
    /// is no room for are left out.
    pub fn keep(&mut self, keeps: &[Keep]) {
        let people = self.order.len();
        let rounds = (self.turns.len() / people.max(1)) as i32;
        let mut given_up: Vec<(i32, i32)> = Vec::new();
        for k in keeps {
            if !self.order.contains(&k.user) || self.free(k.user, 0, k.division) <= 0 {
                continue;
            }
            let free = |r: &i32| !given_up.contains(&(k.user, *r));
            let wanted = k.round.unwrap_or(rounds).clamp(1, rounds);
            // Two from the same round cost an earlier one too
            let round = (1..=wanted)
                .rev()
                .find(free)
                .or_else(|| (wanted..=rounds).find(free))
                .unwrap_or(rounds);
            given_up.push((k.user, round));
            self.give(k.user, k.player, 0, k.division, None);
            let price = self.is_auction().then(|| k.price.unwrap_or(0));
            // One must be left for each empty slot
            let most = (self.money(k.user) - self.empty(k.user)).max(0);
            if let Some(made) = self.picks.last_mut() {
                made.kept = Some(round);
                made.price = price.map(|p| p.min(most));
            }
        }
        if self.is_auction() {
            // Everyone is passed over when they are full
            given_up.clear();
        }
        let mut at = 0;
        self.turns.retain(|u| {
            at += 1;
            !given_up.contains(&(*u, ((at - 1) / people.max(1)) as i32 + 1))
        });
        self.turn = 0;
        if self.turns.is_empty() {
            self.status = DraftStatus::Done;
        } else {
            self.settle();
        }
    }

    /// The round that each player was picked in, and what they cost.
    pub fn rounds(&self) -> Vec<(i32, i32, Option<i32>)> {
        let mut used: Vec<(i32, i32)> = self
            .picks
            .iter()
            .filter_map(|p| Some((p.user, p.kept?)))
            .collect();
        self.picks
            .iter()
            .map(|p| {
                let round = p.kept.unwrap_or_else(|| {
                    let free = (1..).find(|r| !used.contains(&(p.user, *r))).unwrap_or(1);
                    used.push((p.user, free));
                    free
                });
                (p.player, round, p.price)
            })
            .collect()
    }

    pub fn is_auction(&self) -> bool {
        self.settings.model == DraftModel::Auction
    }

    /// Whether the divisions share the slots of the roster.
    fn is_shared(&self, roster: usize) -> bool {
        match roster {
            0 => self.shared,
            n => self.subs.get(n - 1).is_some_and(|r| r.shared),
        }
    }

    pub(crate) fn divisions_of(&self, roster: usize) -> &[Division] {
        match roster {
            0 => &self.divisions,
            n => self.subs.get(n - 1).map_or(&[], |r| &r.divisions),
        }
    }

    /// Every division of every roster.
    fn places(&self) -> Vec<(usize, Division)> {
        (0..=self.subs.len())
            .flat_map(|r| self.divisions_of(r).iter().map(move |d| (r, *d)))
            .collect()
    }

    /// Whether a player in this division has a place in the draft.
    pub fn has_division(&self, division: Division) -> bool {
        self.places().iter().any(|(_, d)| *d == division)
    }

    /// Empty slots of a participant in a division of a roster.
    pub fn free(&self, user: i32, roster: usize, division: Division) -> i32 {
        if !self.divisions_of(roster).contains(&division) {
            return 0;
        }
        let slots = match roster {
            0 => self.slots,
            n => self.subs[n - 1].slots,
        };
        let shared = self.is_shared(roster);
        let has = self
            .picks
            .iter()
            .filter(|p| p.user == user && p.roster == roster && (shared || p.division == division))
            .count();
        slots - has as i32
    }

    pub fn empty(&self, user: i32) -> i32 {
        (0..=self.subs.len())
            .map(|r| {
                let mut free = self.divisions_of(r).iter().map(|d| self.free(user, r, *d));
                if self.is_shared(r) {
                    // The same slots for each of them
                    free.next().unwrap_or(0)
                } else {
                    free.sum()
                }
            })
            .sum()
    }

    fn active(&self, user: i32) -> bool {
        !self.gone.contains(&user) && self.empty(user) > 0
    }

    /// Who is to pick or put up a player. None when everyone is done, and while
    /// a player is being bid for.
    pub fn on_clock(&self) -> Option<i32> {
        if self.status == DraftStatus::Done || self.lot.is_some() {
            return None;
        }
        self.turns.get(self.turn).copied()
    }

    /// Those who follow the one on the clock, or who put up the current player.
    pub fn coming(&self, count: usize) -> Vec<i32> {
        if self.status == DraftStatus::Done {
            return Vec::new();
        }
        // How many more turns each has
        let mut left: Vec<(i32, i32)> = self.order.iter().map(|u| (*u, self.empty(*u))).collect();
        let first = self.turn + 1;
        if let Some((_, n)) = left.iter_mut().find(|(u, _)| Some(*u) == self.on_clock()) {
            *n -= 1;
        }
        (first..first + self.turns.len())
            .map(|i| self.turns[i % self.turns.len()])
            .filter(|u| !self.gone.contains(u))
            .filter(|u| match left.iter_mut().find(|(l, _)| l == u) {
                Some((_, n)) if *n > 0 => {
                    // An auction does not say who will be full when
                    *n -= i32::from(!self.is_auction());
                    true
                }
                _ => false,
            })
            .take(count)
            .collect()
    }

    /// What a participant has left to spend.
    pub fn money(&self, user: i32) -> i32 {
        let spent: i32 = self
            .picks
            .iter()
            .filter(|p| p.user == user)
            .filter_map(|p| p.price)
            .sum();
        self.settings.budget - spent
    }

    /// One must be kept for each of the other empty slots.
    pub fn highest_bid(&self, user: i32) -> i32 {
        (self.money(user) - (self.empty(user) - 1).max(0)).max(0)
    }

    pub fn is_taken(&self, player: i32, roster: usize) -> bool {
        let same = |p: i32, r: usize| p == player && (r == roster || !self.settings.share_players);
        self.picks.iter().any(|p| same(p.player, p.roster))
            || self.lot.as_ref().is_some_and(|l| same(l.player, l.roster))
    }

    fn require_running(&self) -> Result<()> {
        match self.status {
            DraftStatus::Running => Ok(()),
            DraftStatus::Paused => Err(GenericError::Conflict("The draft is paused")),
            DraftStatus::Done => Err(GenericError::Conflict("The draft is over")),
        }
    }

    /// Goes to the next one with an empty slot, or ends the draft.
    fn settle(&mut self) {
        if self.lot.is_some() {
            return;
        }
        if !self.order.iter().any(|u| self.active(*u)) {
            self.status = DraftStatus::Done;
            return;
        }
        self.turn %= self.turns.len();
        while !self.active(self.turns[self.turn]) {
            self.turn = (self.turn + 1) % self.turns.len();
        }
    }

    /// Someone may have left since the last time. True when that gives the turn
    /// to someone else, whose time starts now.
    pub fn without(&mut self, gone: Vec<i32>) -> bool {
        self.gone = gone;
        if self.status == DraftStatus::Done {
            return false;
        }
        let before = self.on_clock();
        if self.lot.as_ref().is_some_and(|l| self.gone.contains(&l.bidder)) {
            self.lot = None;
        }
        self.settle();
        before != self.on_clock()
    }

    fn give(&mut self, user: i32, player: i32, roster: usize, division: Division, price: Option<i32>) {
        let shared = self.is_shared(roster);
        let slot = (1..)
            .find(|s| {
                !self.picks.iter().any(|p| {
                    p.user == user && p.roster == roster && (shared || p.division == division) && p.slot == *s
                })
            })
            .unwrap_or(1);
        self.picks.push(Made {
            user,
            player,
            division,
            roster,
            slot,
            price,
            turn: self.turn,
            kept: None,
        });
        self.lot = None;
        self.turn += 1;
        self.settle();
    }

    /// Picks the player, or puts them up with a first bid in an auction.
    pub fn choose(
        &mut self,
        user: i32,
        player: i32,
        roster: usize,
        division: Division,
        bid: i32,
    ) -> Result<()> {
        self.require_running()?;
        if self.lot.is_some() {
            return Err(GenericError::Conflict("A player is being bid for already"));
        }
        if self.on_clock() != Some(user) {
            return Err(GenericError::Conflict("It is not your turn"));
        }
        if self.is_taken(player, roster) {
            return Err(GenericError::Conflict("That player is taken"));
        }
        if self.free(user, roster, division) <= 0 {
            return Err(GenericError::Conflict(
                "You have no empty slot in that division of the roster",
            ));
        }
        if !self.is_auction() {
            self.give(user, player, roster, division, None);
            return Ok(());
        }
        if !(1..=self.highest_bid(user)).contains(&bid) {
            return Err(GenericError::BadRequest("You cannot bid that much"));
        }
        self.lot = Some(Lot {
            player,
            division,
            roster,
            bid,
            bidder: user,
        });
        self.sell_if_nobody_can_bid();
        Ok(())
    }

    pub fn can_outbid(&self, user: i32) -> bool {
        self.lot.as_ref().is_some_and(|lot| {
            lot.bidder != user
                && self.order.contains(&user)
                && !self.gone.contains(&user)
                && self.free(user, lot.roster, lot.division) > 0
                && self.highest_bid(user) > lot.bid
        })
    }

    fn sell_if_nobody_can_bid(&mut self) {
        if !self.order.iter().any(|u| self.can_outbid(*u)) {
            self.sell();
        }
    }

    fn sell(&mut self) {
        if let Some(lot) = self.lot.take() {
            self.give(lot.bidder, lot.player, lot.roster, lot.division, Some(lot.bid));
        }
    }

    /// `player` is who the bidder saw, so that a late bid is not for the next one.
    pub fn bid(&mut self, user: i32, player: i32, amount: i32) -> Result<()> {
        self.require_running()?;
        let lot = match &self.lot {
            Some(lot) if lot.player == player => lot,
            _ => return Err(GenericError::Conflict("The bidding for that player is over")),
        };
        if lot.bidder == user {
            return Err(GenericError::Conflict("You have the highest bid already"));
        }
        if amount <= lot.bid {
            return Err(GenericError::Conflict("Someone has bid as much already"));
        }
        if !self.can_outbid(user) || amount > self.highest_bid(user) {
            return Err(GenericError::BadRequest("You cannot bid that much"));
        }
        if let Some(lot) = &mut self.lot {
            lot.bid = amount;
            lot.bidder = user;
        }
        self.sell_if_nobody_can_bid();
        Ok(())
    }

    /// When the time is up: the highest bid wins, or a player is chosen for the
    /// one on the clock. `wishes` are theirs, and `pool` is best first.
    pub fn time_up(&mut self, wishes: &[i32], pool: &[(i32, Division)]) -> Result<()> {
        self.require_running()?;
        if self.lot.is_some() {
            self.sell();
            return Ok(());
        }
        let Some(user) = self.on_clock() else {
            return Ok(());
        };
        // Where there are the most empty slots first, and among shared slots the
        // division with the fewest players
        let mut places = self.places();
        places.sort_by_key(|(r, d)| {
            let has = self
                .picks
                .iter()
                .filter(|p| p.user == user && p.roster == *r && p.division == *d)
                .count();
            (std::cmp::Reverse(self.free(user, *r, *d)), has)
        });
        places.retain(|(r, d)| self.free(user, *r, *d) > 0);
        let wished = wishes.iter().find_map(|w| {
            places
                .iter()
                .find(|(r, d)| pool.contains(&(*w, *d)) && !self.is_taken(*w, *r))
                .map(|(r, d)| (*w, *r, *d))
        });
        let best = || {
            places.iter().find_map(|(r, d)| {
                pool.iter()
                    .find(|(p, division)| division == d && !self.is_taken(*p, *r))
                    .map(|(p, _)| (*p, *r, *d))
            })
        };
        let Some((player, roster, division)) = wished.or_else(best) else {
            // Nobody is left to pick. The owner has to add players.
            self.status = DraftStatus::Paused;
            return Ok(());
        };
        self.choose(user, player, roster, division, 1)
    }

    /// Takes back the bidding, or else the latest pick.
    pub fn undo(&mut self) -> Result<()> {
        if self.status == DraftStatus::Done {
            return Err(GenericError::Conflict("The draft is over"));
        }
        if self.lot.take().is_none() {
            let last = self
                .picks
                .pop_if(|p| p.kept.is_none())
                .ok_or(GenericError::Conflict("There is nothing to undo"))?;
            self.turn = last.turn;
        }
        self.settle();
        Ok(())
    }

    /// How long the one on the clock, or the bidding, has from the start.
    pub fn time(&self) -> Option<i64> {
        if self.lot.is_some() {
            Some(self.settings.bid_seconds)
        } else {
            self.settings.seconds
        }
    }
}

#[cfg(all(test, feature = "schema"))]
mod tests {
    use super::*;
    use Division::{FPO, MPO};

    fn draft(model: DraftModel, users: i32, slots: i32, divisions: &[Division]) -> Draft {
        let settings = DraftSettings {
            model,
            order_by: OrderBy::Manual,
            order: vec![],
            seconds: Some(60),
            bid_seconds: 10,
            budget: 10,
            all_rosters: false,
            share_players: false,
        };
        let order = (1..=users).collect();
        Draft::new(
            settings,
            order,
            Roster {
                tournament: 1,
                slots,
                shared: false,
                divisions: divisions.to_vec(),
            },
            vec![],
            0,
            &mut rand::thread_rng(),
        )
    }

    fn sequence(mut d: Draft) -> Vec<i32> {
        let mut order = vec![];
        while let Some(user) = d.on_clock() {
            let coming = d.coming(1);
            order.push(user);
            d.choose(user, order.len() as i32, 0, MPO, 1).unwrap();
            assert_eq!(coming.first().copied(), d.on_clock());
        }
        assert!(d.status == DraftStatus::Done);
        order
    }

    #[test]
    fn orders() {
        use DraftModel::*;
        assert_eq!(sequence(draft(Snake, 3, 3, &[MPO])), [1, 2, 3, 3, 2, 1, 1, 2, 3]);
        assert_eq!(sequence(draft(Linear, 3, 2, &[MPO])), [1, 2, 3, 1, 2, 3]);
        assert_eq!(
            sequence(draft(ThirdRoundReversal, 2, 5, &[MPO])),
            [1, 2, 2, 1, 2, 1, 1, 2, 2, 1]
        );
        assert_eq!(
            sequence(draft(ThueMorse, 2, 8, &[MPO])),
            [1, 2, 2, 1, 2, 1, 1, 2, 2, 1, 1, 2, 1, 2, 2, 1]
        );
        assert_eq!(
            sequence(draft(ThueMorse, 3, 4, &[MPO])),
            [1, 2, 3, 2, 3, 1, 3, 1, 2, 2, 3, 1]
        );
        for round in sequence(draft(RandomRounds, 5, 4, &[MPO])).chunks(5) {
            let mut round = round.to_vec();
            round.sort();
            assert_eq!(round, [1, 2, 3, 4, 5]);
        }
    }

    #[test]
    fn refuses() {
        let mut d = draft(DraftModel::Snake, 2, 1, &[MPO, FPO]);
        assert!(d.choose(2, 9, 0, MPO, 1).is_err());
        d.choose(1, 9, 0, MPO, 1).unwrap();
        assert!(d.choose(2, 9, 0, MPO, 1).is_err());
        d.choose(2, 8, 0, MPO, 1).unwrap();
        // The division is full
        assert!(d.choose(2, 7, 0, MPO, 1).is_err());
        d.status = DraftStatus::Paused;
        assert!(d.choose(2, 7, 0, FPO, 1).is_err());
    }

    #[test]
    fn undoes() {
        let mut d = draft(DraftModel::Snake, 2, 2, &[MPO]);
        assert!(d.undo().is_err());
        for (user, player) in [(1, 1), (2, 2), (2, 3)] {
            d.choose(user, player, 0, MPO, 1).unwrap();
        }
        d.undo().unwrap();
        assert_eq!(d.on_clock(), Some(2));
        assert_eq!(d.picks.len(), 2);
        d.choose(2, 5, 0, MPO, 1).unwrap();
        assert_eq!(d.picks[2].slot, 2);
    }

    #[test]
    fn time_runs_out() {
        let pool = [(10, MPO), (11, MPO), (12, FPO), (13, MPO)];
        let mut d = draft(DraftModel::Snake, 2, 1, &[MPO, FPO]);
        d.time_up(&[99, 13], &pool).unwrap();
        assert_eq!((d.picks[0].user, d.picks[0].player), (1, 13));
        d.time_up(&[13], &pool).unwrap();
        assert_eq!(d.picks[1].player, 10);
        // 2 has a man already
        d.time_up(&[11], &pool).unwrap();
        assert_eq!(d.picks[2].player, 12);
        // No woman is left for 1
        d.time_up(&[], &pool).unwrap();
        assert!(d.status == DraftStatus::Paused);
    }

    #[test]
    fn auction() {
        let mut d = draft(DraftModel::Auction, 3, 2, &[MPO]);
        // 10, with one kept for the other slot
        assert_eq!(d.highest_bid(1), 9);
        assert!(d.choose(1, 1, 0, MPO, 10).is_err());
        d.choose(1, 1, 0, MPO, 3).unwrap();
        assert_eq!(d.on_clock(), None);
        assert_eq!(d.coming(2), [2, 3]);
        assert!(d.bid(1, 1, 4).is_err());
        assert!(d.bid(2, 1, 3).is_err());
        assert!(d.bid(2, 7, 5).is_err());
        assert!(d.bid(2, 1, 10).is_err());
        d.bid(2, 1, 5).unwrap();
        d.time_up(&[], &[]).unwrap();
        assert_eq!((d.picks[0].user, d.picks[0].price), (2, Some(5)));
        assert_eq!(d.money(2), 5);
        assert_eq!(d.on_clock(), Some(2));
        // Nobody can bid more than 9
        d.choose(2, 2, 0, MPO, 1).unwrap();
        d.bid(3, 2, 9).unwrap();
        assert!(d.lot.is_none());
        assert_eq!(d.picks[1].user, 3);
        d.undo().unwrap();
        assert_eq!((d.money(3), d.on_clock()), (10, Some(2)));
        // Goes on until everyone is full
        let pool: Vec<_> = (20..40).map(|p| (p, MPO)).collect();
        for _ in 0..20 {
            if d.status == DraftStatus::Running {
                d.time_up(&[], &pool).unwrap();
            }
        }
        assert!(d.status == DraftStatus::Done);
        assert_eq!(d.picks.len(), 6);
    }

    #[test]
    fn someone_leaves() {
        let mut d = draft(DraftModel::Snake, 3, 1, &[MPO]);
        assert!(d.without(vec![1]));
        assert!(!d.without(vec![1]));
        assert_eq!(d.on_clock(), Some(2));
        assert_eq!(d.coming(9), [3]);
        d.choose(2, 1, 0, MPO, 1).unwrap();
        d.choose(3, 2, 0, MPO, 1).unwrap();
        assert!(d.status == DraftStatus::Done);
    }

    fn with_sub(share: bool) -> Draft {
        let mut settings = draft(DraftModel::Snake, 2, 1, &[MPO]).settings;
        settings.share_players = share;
        settings.all_rosters = true;
        let sub = Roster {
            tournament: 7,
            slots: 2,
            shared: false,
            divisions: vec![MPO, FPO],
        };
        {
            let main = Roster {
                tournament: 1,
                slots: 1,
                shared: false,
                divisions: vec![MPO],
            };
            Draft::new(settings, vec![1, 2], main, vec![sub], 0, &mut rand::thread_rng())
        }
    }

    #[test]
    fn several_rosters() {
        for share in [false, true] {
            let mut d = with_sub(share);
            assert_eq!(d.empty(1), 5);
            // The main roster has no women
            assert!(d.choose(1, 9, 0, FPO, 1).is_err());
            assert!(d.choose(1, 9, 2, MPO, 1).is_err());
            d.choose(1, 9, 0, MPO, 1).unwrap();
            // Never twice in the same roster
            assert!(d.choose(2, 9, 0, MPO, 1).is_err());
            assert_eq!(d.choose(2, 9, 1, MPO, 1).is_ok(), share);
            if share {
                // The same participant can have him in both
                assert!(d.choose(2, 9, 0, MPO, 1).is_err());
                d.choose(2, 8, 0, MPO, 1).unwrap();
                assert!(d.choose(1, 9, 1, MPO, 1).is_err());
                d.choose(1, 8, 1, MPO, 1).unwrap();
                assert_eq!((d.picks[3].roster, d.picks[3].slot), (1, 1));
            }
            // Fills everything by itself
            let pool: Vec<_> = (20..40)
                .map(|p| (p, if p % 2 == 0 { MPO } else { FPO }))
                .collect();
            while d.status == DraftStatus::Running {
                d.time_up(&[21, 22], &pool).unwrap();
            }
            assert!(d.status == DraftStatus::Done);
            assert_eq!(d.picks.len(), 10);
            for (i, p) in d.picks.iter().enumerate() {
                assert!(d.picks[..i]
                    .iter()
                    .all(|o| o.player != p.player || (share && o.roster != p.roster)));
            }
        }
    }

    #[test]
    fn bids_are_for_one_roster() {
        let mut d = with_sub(true);
        d.settings.model = DraftModel::Auction;
        d.settings.budget = 20;
        d.choose(1, 9, 0, MPO, 1).unwrap();
        d.time_up(&[], &[]).unwrap();
        d.choose(2, 9, 1, MPO, 1).unwrap();
        d.bid(1, 9, 2).unwrap();
        d.time_up(&[], &[]).unwrap();
        assert_eq!((d.picks[1].user, d.picks[1].roster), (1, 1));
        // 1 has no room in the main roster, so nobody can bid
        d.choose(2, 7, 0, MPO, 1).unwrap();
        assert!(d.lot.is_none());
    }

    #[test]
    fn reads_drafts_from_before_there_were_several_rosters() {
        let mut d = draft(DraftModel::Snake, 2, 2, &[MPO]);
        d.choose(1, 9, 0, MPO, 1).unwrap();
        let mut old = serde_json::to_value(&d).unwrap();
        old.as_object_mut().unwrap().remove("subs");
        old.as_object_mut().unwrap().remove("shared");
        old["picks"][0].as_object_mut().unwrap().remove("roster");
        for new in ["all_rosters", "share_players"] {
            old["settings"].as_object_mut().unwrap().remove(new);
        }
        let read: Draft = serde_json::from_value(old).unwrap();
        assert_eq!(read.picks, d.picks);
        assert_eq!(read.empty(1), 1);
    }

    fn shared(model: DraftModel, slots: i32) -> Draft {
        let settings = draft(model, 2, 1, &[MPO]).settings;
        let main = Roster {
            tournament: 1,
            slots,
            shared: true,
            divisions: vec![MPO, FPO],
        };
        Draft::new(settings, vec![1, 2], main, vec![], 0, &mut rand::thread_rng())
    }

    #[test]
    fn shared_slots() {
        let mut d = shared(DraftModel::Snake, 3);
        assert_eq!((d.empty(1), d.free(1, 0, MPO), d.free(1, 0, FPO)), (3, 3, 3));
        // 1 takes only men and 2 only women
        for (user, player, division) in [
            (1, 10, MPO),
            (2, 20, FPO),
            (2, 21, FPO),
            (1, 11, MPO),
            (1, 12, MPO),
        ] {
            d.choose(user, player, 0, division, 1).unwrap();
        }
        assert_eq!((d.empty(1), d.free(1, 0, FPO)), (0, 0));
        d.choose(2, 13, 0, MPO, 1).unwrap();
        assert!(d.status == DraftStatus::Done);
        // The slots are numbered through the divisions
        let slots: Vec<i32> = d.picks.iter().filter(|p| p.user == 2).map(|p| p.slot).collect();
        assert_eq!(slots, [1, 2, 3]);
        // An auction keeps money for the total
        assert_eq!(shared(DraftModel::Auction, 3).highest_bid(1), 8);
    }

    #[test]
    fn time_runs_out_with_shared_slots() {
        let pool: Vec<_> = (10..20)
            .map(|p| (p, MPO))
            .chain((20..30).map(|p| (p, FPO)))
            .collect();
        let mut d = shared(DraftModel::Snake, 4);
        while d.status == DraftStatus::Running {
            d.time_up(&[], &pool).unwrap();
        }
        assert_eq!(d.picks.len(), 8);
        let men = d
            .picks
            .iter()
            .filter(|p| p.user == 1 && p.division == MPO)
            .count();
        assert_eq!(men, 2);
    }

    #[test]
    fn enough_players() {
        let roster = |slots, shared| Roster {
            tournament: 1,
            slots,
            shared,
            divisions: vec![MPO, FPO],
        };
        let (own, common) = (roster(2, false), roster(4, true));
        let count = |mpo, fpo| {
            move |divisions: &[Division]| {
                divisions
                    .iter()
                    .map(|d| if *d == MPO { mpo } else { fpo })
                    .sum::<usize>()
            }
        };
        assert!(enough(&[&own], 2, false, count(4, 4)));
        assert!(!enough(&[&own], 2, false, count(5, 3)));
        // Then it does not matter which they are
        assert!(enough(&[&common], 2, false, count(8, 0)));
        assert!(!enough(&[&common], 2, false, count(4, 3)));
        assert!(!enough(&[&own, &common], 2, false, count(8, 7)));
        assert!(enough(&[&own, &common], 2, false, count(12, 4)));
        assert!(enough(&[&own, &common], 2, true, count(4, 4)));
    }

    #[test]
    fn kept_players_cost_their_round() {
        let keep = |user, player, round| Keep {
            user,
            player,
            division: MPO,
            round,
            price: Some(150),
        };
        let mut d = draft(DraftModel::Snake, 2, 3, &[MPO]);
        let (a, b) = (d.order[0], d.order[1]);
        d.keep(&[keep(a, 90, Some(1)), keep(b, 91, None), keep(99, 92, None)]);
        assert_eq!(d.picks.len(), 2);
        // Rounds of 2: a b, b a, a b, without a's first and b's last
        assert_eq!(d.turns, [b, b, a, a]);
        assert!(d.undo().is_err());
        for player in 1..=4 {
            let user = d.on_clock().unwrap();
            d.choose(user, player, 0, MPO, 0).unwrap();
        }
        assert_eq!(d.status, DraftStatus::Done);
        let rounds: Vec<_> = d.rounds().into_iter().map(|(p, r, _)| (p, r)).collect();
        assert_eq!(rounds, [(90, 1), (91, 3), (1, 1), (2, 2), (3, 2), (4, 3)]);

        let mut d = draft(DraftModel::Auction, 2, 3, &[MPO]);
        let budget = d.settings.budget;
        d.keep(&[keep(a, 90, Some(1))]);
        assert_eq!(d.money(a), budget - 150.min(budget - 2));
        assert_eq!(d.empty(a), 2);
    }
}
