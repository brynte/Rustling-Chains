//! A draft against the computer, on the same page and by the same rules as a real
//! one. It is only in the browser, and nothing of it is saved.

use crate::draft_rules::{self as rules, DraftStatus as State};
use crate::types::{
    Division, Draft, DraftSettings, DraftStatus, Drafted, Lot, Participant, PoolPlayer, Roster, Team, User,
};
use rand::rngs::SmallRng;
use rand::{Rng, SeedableRng};

/// How long the computer thinks, in seconds.
const THINKS: std::ops::Range<f64> = 1.0..2.2;

/// What can be done in a draft, for real or not.
#[derive(Clone, Copy, Debug)]
pub enum Act {
    Choose {
        player: i32,
        division: Division,
        roster: usize,
        bid: i32,
    },
    Bid {
        player: i32,
        amount: i32,
    },
    Pause,
    Resume,
    Undo,
    Hurry,
    Cancel,
}

/// What there is to know apart from the draft itself.
pub struct Table<'a> {
    pub me: i32,
    /// The user's own list.
    pub wishes: &'a [i32],
    /// Best first.
    pub players: &'a [PoolPlayer],
    /// In seconds.
    pub now: f64,
}

struct Game {
    draft: rules::Draft,
    settings: DraftSettings,
    rosters: Vec<Roster>,
    names: Vec<User>,
    /// When the time is up.
    deadline: Option<f64>,
    /// When the computer does something next.
    computer_at: f64,
}

pub struct Practice {
    game: Option<Game>,
    rng: SmallRng,
    /// As the server would show it.
    pub view: Option<Draft>,
    /// Those who take part without being in the tournament. None until it is known
    /// how many are needed.
    pub computers: Option<i32>,
}

/// Someone with a roster to fill, a division there, and how good a player is for it.
struct Fit<'a> {
    value: f32,
    player: &'a PoolPlayer,
    roster: usize,
}

impl Game {
    /// The players that somebody can get and has room for: the best first. Points
    /// come from the place in the own division, so ratings are only compared within
    /// it, and with those who are likely to play. The one that is being bid for is
    /// among them.
    fn fits<'a>(&self, user: i32, players: &'a [PoolPlayer]) -> Vec<Fit<'a>> {
        let mut fits = Vec::new();
        for (r, roster) in self.rosters.iter().enumerate() {
            let has = |d: Division| {
                let own = |p: &&rules::Made| p.user == user && p.roster == r && p.division == d;
                self.draft.picks.iter().filter(own).count()
            };
            let fewest = roster.divisions.iter().map(|d| has(*d)).min().unwrap_or(0);
            for &d in &roster.divisions {
                let free = self.draft.free(user, r, d);
                if free <= 0 {
                    continue;
                }
                // About as many in each division, and in every roster
                let even = 0.5_f32.powi((has(d) - fewest) as i32) * (1.0 + 0.01 * free as f32);
                // How many better ones to expect in a competition
                let mut better = 0.0;
                for p in players.iter().filter(|p| p.division == d) {
                    let up = |l: &rules::Lot| l.player == p.pdga_number && l.roster == r;
                    let plays = p.plays.max(0.01);
                    if !self.draft.is_taken(p.pdga_number, r) || self.draft.lot.as_ref().is_some_and(up) {
                        fits.push(Fit {
                            value: even * plays / (1.0 + better / 6.0),
                            player: p,
                            roster: r,
                        });
                    }
                    better += plays;
                }
            }
        }
        fits.sort_by(|a, b| b.value.total_cmp(&a.value));
        fits
    }

    /// What a player is worth to somebody in an auction: a share of all the money
    /// that is left, as large as the player's share of the value of all who will be
    /// bought. Everybody sees it a little differently.
    fn price(&self, user: i32, fits: &[Fit], player: i32, roster: usize) -> i32 {
        let d = &self.draft;
        let (mut money, mut empty) = (0, 0);
        for u in d.order.iter().filter(|u| d.empty(**u) > 0) {
            money += d.money(*u);
            empty += d.empty(*u);
        }
        let worth = |f: &Fit| f.value.powf(1.5);
        let all: f32 = fits.iter().take(empty.max(1) as usize).map(worth).sum();
        let Some(fit) = fits
            .iter()
            .find(|f| f.player.pdga_number == player && f.roster == roster)
        else {
            return 0;
        };
        // More from those who have much left for each empty slot
        let mean = money as f32 / empty.max(1) as f32;
        let own = d.money(user) as f32 / d.empty(user).max(1) as f32;
        let rich = (own / mean.max(0.1)).clamp(0.6, 1.8);
        let taste = 0.8 + (user.wrapping_mul(31) ^ player.wrapping_mul(17)).rem_euclid(41) as f32 / 100.0;
        let price = money as f32 * worth(fit) / all.max(0.001) * rich * taste;
        (price as i32).clamp(1, d.highest_bid(user).max(1))
    }

    /// Mostly the very best, and otherwise one who is nearly as good.
    fn choose(&mut self, user: i32, players: &[PoolPlayer], rng: &mut SmallRng) {
        let fits = self.fits(user, players);
        let Some(best) = fits.first().map(|f| f.value) else {
            // Nobody is left. The same happens as when the time is up.
            let _ = self.draft.time_up(&[], &[]);
            return;
        };
        let near = fits.iter().take(5).filter(|f| f.value >= best * 0.8).count();
        let mut i = 0;
        while i + 1 < near && rng.gen_bool(0.45) {
            i += 1;
        }
        let (player, roster) = (fits[i].player, fits[i].roster);
        let bid = if self.draft.is_auction() {
            let price = self.price(user, &fits, player.pdga_number, roster);
            (price / 3).max(1)
        } else {
            0
        };
        let _ = self
            .draft
            .choose(user, player.pdga_number, roster, player.division, bid);
    }

    /// Somebody bids, if anybody wants to. False when nobody does.
    fn bid(&mut self, me: i32, players: &[PoolPlayer], rng: &mut SmallRng) -> bool {
        let Some(lot) = self.draft.lot.clone() else {
            return false;
        };
        let mut eager = Vec::new();
        for &user in self.draft.order.iter().filter(|u| **u != me) {
            if self.draft.can_outbid(user) {
                let price = self.price(user, &self.fits(user, players), lot.player, lot.roster);
                if price > lot.bid {
                    eager.push((user, price));
                }
            }
        }
        if eager.is_empty() {
            return false;
        }
        let (user, price) = eager[rng.gen_range(0..eager.len())];
        let more = rng.gen_range(1..=((price - lot.bid) / 4).max(1));
        self.draft.bid(user, lot.player, lot.bid + more).is_ok()
    }

    /// The clock starts again, with what is left or else from the beginning.
    fn restart(&mut self, now: f64, left: Option<i64>, rng: &mut SmallRng) {
        self.deadline = (self.draft.status == State::Running)
            .then(|| left.or_else(|| self.draft.time()))
            .flatten()
            .map(|s| now + s as f64);
        self.computer_at = now + rng.gen_range(THINKS);
    }

    fn time_up(&mut self, t: &Table) -> Result<(), String> {
        let pool: Vec<_> = t.players.iter().map(|p| (p.pdga_number, p.division)).collect();
        let wishes = if self.draft.on_clock() == Some(t.me) {
            t.wishes
        } else {
            &[]
        };
        self.draft.time_up(wishes, &pool).map_err(|e| e.text())
    }

    fn view(&self, t: &Table) -> Draft {
        let d = &self.draft;
        let name = |n: i32| {
            let found = t.players.iter().find(|p| p.pdga_number == n);
            found.map_or_else(|| format!("#{n}"), |p| p.name.clone())
        };
        let auction = d.is_auction();
        Draft {
            status: match d.status {
                State::Running => DraftStatus::Running,
                State::Paused => DraftStatus::Paused,
                State::Done => DraftStatus::Done,
            },
            settings: self.settings.clone(),
            rosters: self.rosters.clone(),
            teams: d
                .order
                .iter()
                .map(|&u| Team {
                    user_id: u,
                    name: self
                        .names
                        .iter()
                        .find(|n| n.id == u)
                        .map_or_else(String::new, |n| n.username.clone()),
                    empty: d.empty(u),
                    money: auction.then(|| d.money(u)),
                    highest_bid: auction.then(|| d.highest_bid(u)),
                })
                .collect(),
            picks: d
                .picks
                .iter()
                .map(|p| Drafted {
                    user_id: p.user,
                    pdga_number: p.player,
                    player: name(p.player),
                    division: p.division,
                    roster: p.roster,
                    price: p.price,
                })
                .collect(),
            on_clock: d.on_clock(),
            coming: d.coming(2 * d.order.len()),
            lot: d.lot.as_ref().map(|l| Lot {
                pdga_number: l.player,
                player: name(l.player),
                division: l.division,
                roster: l.roster,
                bid: l.bid,
                bidder: l.bidder,
                can_bid: d.can_outbid(t.me),
            }),
            seconds_left: match d.status {
                State::Running => self.deadline.map(|at| at - t.now),
                State::Paused => d.seconds_left.or_else(|| d.time()).map(|s| s as f64),
                State::Done => None,
            },
        }
    }
}

impl Practice {
    pub fn new(seed: u64) -> Self {
        Self {
            game: None,
            rng: SmallRng::seed_from_u64(seed),
            view: None,
            computers: None,
        }
    }

    /// Everyone in the tournament, the user, and the extra ones.
    pub fn participants(&mut self, real: &[Participant], me: User) -> Vec<Participant> {
        let mut all = real.to_vec();
        // Their names are theirs, but they do not play themselves
        for p in all.iter_mut().filter(|p| p.user.id != me.id) {
            p.user.username.push_str(" (computer)");
        }
        if !all.iter().any(|p| p.user.id == me.id) {
            all.push(Participant { user: me, score: 0 });
        }
        let extra = *self.computers.get_or_insert(if all.len() < 2 { 3 } else { 0 });
        all.extend((1..=extra).map(|i| Participant {
            user: User {
                id: -i,
                username: format!("Computer {i}"),
            },
            score: 0,
        }));
        all
    }

    /// `rosters` are those of the tournament and all of its sub-tournaments.
    pub fn start(
        &mut self,
        settings: DraftSettings,
        rosters: &[Roster],
        participants: Vec<Participant>,
        now: f64,
    ) -> Result<(), String> {
        let count = if settings.all_rosters { rosters.len() } else { 1 };
        let rosters = rosters[..count.min(rosters.len())].to_vec();
        let broken = |e: serde_json::Error| e.to_string();
        let ruled: rules::DraftSettings =
            serde_json::from_value(serde_json::to_value(&settings).map_err(broken)?).map_err(broken)?;
        ruled
            .check(rosters.iter().map(Roster::size).sum())
            .map_err(|e| e.text())?;
        let mut order: Vec<&Participant> = participants.iter().collect();
        use rand::seq::SliceRandom;
        order.shuffle(&mut self.rng);
        if ruled.order_by == rules::OrderBy::WorstFirst {
            order.sort_by_key(|p| p.score);
        }
        let mut order: Vec<i32> = order.into_iter().map(|p| p.user.id).collect();
        if ruled.order_by == rules::OrderBy::Manual {
            order.sort_by_key(|u| ruled.order.iter().position(|o| o == u).unwrap_or(usize::MAX));
        }
        let mut each = rosters.iter().enumerate().map(|(i, r)| rules::Roster {
            tournament: i as i32,
            slots: r.slots,
            shared: r.shared,
            divisions: r.divisions.clone(),
        });
        let main = each.next().ok_or("There is no roster to fill")?;
        let subs = each.collect();
        let mut game = Game {
            draft: rules::Draft::new(ruled, order, main, subs, 0, &mut self.rng),
            settings,
            rosters,
            names: participants.into_iter().map(|p| p.user).collect(),
            deadline: None,
            computer_at: 0.0,
        };
        game.restart(now, None, &mut self.rng);
        self.game = Some(game);
        Ok(())
    }

    /// As the server does it.
    pub fn act(&mut self, act: Act, t: &Table) -> Result<(), String> {
        let Some(game) = &mut self.game else {
            return Err("The draft has not started".into());
        };
        let d = &mut game.draft;
        let mut left = None;
        match act {
            Act::Choose {
                player,
                division,
                roster,
                bid,
            } => d
                .choose(t.me, player, roster, division, bid)
                .map_err(|e| e.text())?,
            Act::Bid { player, amount } => d.bid(t.me, player, amount).map_err(|e| e.text())?,
            Act::Pause => {
                if d.status != State::Running {
                    return Err("The draft is not running".into());
                }
                d.status = State::Paused;
                d.seconds_left = game.deadline.map(|at| (at - t.now).max(1.0) as i64);
            }
            Act::Resume => {
                if d.status != State::Paused {
                    return Err("The draft is not paused".into());
                }
                d.status = State::Running;
                left = d.seconds_left.take();
            }
            Act::Undo => {
                d.undo().map_err(|e| e.text())?;
                d.seconds_left = None;
            }
            Act::Hurry => game.time_up(t)?,
            Act::Cancel => {
                self.game = None;
                self.view = None;
                return Ok(());
            }
        }
        game.restart(t.now, left, &mut self.rng);
        self.view = Some(game.view(t));
        Ok(())
    }

    /// The computer's picks and bids, and the clock.
    pub fn go_on(&mut self, t: &Table) {
        let Some(game) = &mut self.game else { return };
        if game.draft.status == State::Running && !t.players.is_empty() {
            let mut changed = false;
            if game.deadline.is_some_and(|at| t.now >= at) {
                changed = game.time_up(t).is_ok();
            } else if t.now >= game.computer_at {
                if game.draft.lot.is_some() {
                    changed = game.bid(t.me, t.players, &mut self.rng);
                } else if let Some(user) = game.draft.on_clock().filter(|u| *u != t.me) {
                    game.choose(user, t.players, &mut self.rng);
                    changed = true;
                }
                // They have thought about it, until something happens
                game.computer_at = f64::INFINITY;
            }
            if changed {
                game.restart(t.now, None, &mut self.rng);
            }
        }
        self.view = Some(game.view(t));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{DraftModel, OrderBy};

    const ME: i32 = 1;

    /// Every woman has a lower rating than every man, and the best man never plays.
    fn players() -> Vec<PoolPlayer> {
        (0..120)
            .map(|i| PoolPlayer {
                pdga_number: i,
                name: i.to_string(),
                division: Division::OPEN[i as usize / 60],
                rating: Some(1050 - 2 * i),
                plays: if i == 0 { 0.0 } else { 1.0 },
                registered: usize::from(i != 0),
                lists: 1,
                country: None,
                places: Default::default(),
            })
            .collect()
    }

    fn settings(model: DraftModel) -> DraftSettings {
        DraftSettings {
            model,
            order_by: OrderBy::Random,
            order: Vec::new(),
            seconds: Some(30),
            bid_seconds: 10,
            budget: 200,
            all_rosters: false,
            share_players: false,
        }
    }

    fn roster(slots: i32, shared: bool, divisions: &[Division]) -> Roster {
        Roster {
            name: "R".into(),
            slots,
            shared,
            divisions: divisions.to_vec(),
            picks: 0,
        }
    }

    fn me() -> User {
        User {
            id: ME,
            username: "me".into(),
        }
    }

    /// Plays it to the end, where the user never does anything.
    fn play(seed: u64, settings: DraftSettings, rosters: &[Roster]) -> Draft {
        let players = players();
        let mut p = Practice::new(seed);
        let all = p.participants(&[], me());
        assert_eq!(all.len(), 4);
        p.start(settings, rosters, all, 0.0).unwrap();
        let mut now = 0.0;
        loop {
            let table = Table {
                me: ME,
                wishes: &[77, 5],
                players: &players,
                now,
            };
            p.go_on(&table);
            let view = p.view.clone().unwrap();
            if view.status == DraftStatus::Done {
                return view;
            }
            assert!(view.status == DraftStatus::Running && now < 20_000.0);
            now += 0.5;
        }
    }

    #[test]
    fn every_model_fills_every_roster() {
        let open = Division::OPEN;
        let rosters = [roster(2, false, &open), roster(3, true, &open)];
        for (i, model) in DraftModel::ALL.into_iter().enumerate() {
            for share in [false, true] {
                let mut s = settings(model);
                (s.all_rosters, s.share_players) = (true, share);
                let d = play(i as u64 + 1, s, &rosters);
                assert_eq!(d.picks.len(), 4 * 7);
                assert!(d.teams.iter().all(|t| t.empty == 0));
                let mut seen: Vec<_> = d
                    .picks
                    .iter()
                    .map(|p| (p.pdga_number, if share { p.roster } else { 0 }))
                    .collect();
                seen.sort_unstable();
                seen.dedup();
                assert_eq!(seen.len(), d.picks.len());
                assert_eq!(d.is_auction(), d.picks.iter().all(|p| p.price.is_some()));
                assert!(d.teams.iter().all(|t| t.money.is_none_or(|m| m >= 0)));
            }
        }
    }

    #[test]
    fn the_computer_knows_more_than_ratings() {
        for seed in 1..30 {
            let d = play(
                seed,
                settings(DraftModel::Snake),
                &[roster(6, true, &Division::OPEN)],
            );
            for t in d.teams.iter().filter(|t| t.user_id != ME) {
                let picks: Vec<_> = d.picks.iter().filter(|p| p.user_id == t.user_id).collect();
                assert!(picks.iter().all(|p| p.pdga_number != 0));
                let women = picks.iter().filter(|p| p.division == Division::Fpo).count();
                assert!((2..=4).contains(&women), "{women} of 6");
            }
            // The user's own list was used when the time was up
            assert!(d.picks.iter().any(|p| p.user_id == ME && p.pdga_number == 77));
        }
    }

    #[test]
    fn good_players_cost_more() {
        let d = play(
            3,
            settings(DraftModel::Auction),
            &[roster(4, true, &Division::OPEN)],
        );
        let price = |range: std::ops::Range<i32>| {
            let of: Vec<i32> = d
                .picks
                .iter()
                .filter(|p| range.contains(&(p.pdga_number % 60)))
                .filter_map(|p| p.price)
                .collect();
            of.iter().sum::<i32>() as f32 / of.len().max(1) as f32
        };
        assert!(price(1..4) > price(6..60), "{} {}", price(1..4), price(6..60));
    }

    #[test]
    fn tells_who_the_computer_plays_for() {
        let other = User {
            id: 2,
            username: "björn".into(),
        };
        let real = [me(), other].map(|user| Participant { user, score: 0 });
        let mut p = Practice::new(1);
        p.computers = Some(1);
        let all = p.participants(&real, me());
        let names: Vec<&str> = all.iter().map(|p| p.user.username.as_str()).collect();
        assert_eq!(names, ["me", "björn (computer)", "Computer 1"]);
    }

    #[test]
    fn pauses_and_undoes() {
        let players = players();
        let mut p = Practice::new(5);
        let all = p.participants(&[], me());
        let mut s = settings(DraftModel::Linear);
        s.order_by = OrderBy::Manual;
        s.order = vec![ME, -1, -2, -3];
        p.start(s, &[roster(2, false, &Division::OPEN)], all, 0.0)
            .unwrap();
        let at = |now| Table {
            me: ME,
            wishes: &[],
            players: &players,
            now,
        };
        p.act(Act::Pause, &at(10.0)).unwrap();
        // Time stands still
        p.go_on(&at(500.0));
        let view = p.view.clone().unwrap();
        assert_eq!((view.on_clock, view.seconds_left), (Some(ME), Some(20.0)));
        p.act(Act::Resume, &at(500.0)).unwrap();
        let choose = |player| Act::Choose {
            player,
            division: Division::Mpo,
            roster: 0,
            bid: 0,
        };
        p.act(choose(3), &at(501.0)).unwrap();
        assert!(p.act(choose(4), &at(501.0)).is_err());
        p.act(Act::Undo, &at(501.5)).unwrap();
        let view = p.view.clone().unwrap();
        assert_eq!((view.on_clock, view.picks.len()), (Some(ME), 0));
        p.act(Act::Cancel, &at(502.0)).unwrap();
        assert!(p.view.is_none());
    }
}
