//! How the computer thinks in a draft: for those in a tournament that it plays
//! for, and in the web app's practice drafts, which have this file too.

use crate::draft_rules::{Draft, Lot, Made};
use crate::dto::Division;
use rand::Rng;

/// Someone who can be picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub player: i32,
    pub division: Division,
    /// How likely it is that they play, from 0 to 1
    pub plays: f32,
}

/// Someone with a place to fill, in which roster, and how good they are for it.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    value: f32,
    pub candidate: Candidate,
    pub roster: usize,
}

/// The players that somebody can get and has room for: the best first. Points
/// come from the place in the own division, so ratings are only compared within
/// it, and with those who are likely to play. The one that is being bid for is
/// among them. `players` are best first.
pub fn fits(d: &Draft, user: i32, players: &[Candidate]) -> Vec<Fit> {
    let mut fits = Vec::new();
    for r in 0..=d.subs.len() {
        let has = |division: Division| {
            let own = |p: &&Made| p.user == user && p.roster == r && p.division == division;
            d.picks.iter().filter(own).count()
        };
        let divisions = d.divisions_of(r);
        let fewest = divisions.iter().map(|d| has(*d)).min().unwrap_or(0);
        for &division in divisions {
            let free = d.free(user, r, division);
            if free <= 0 {
                continue;
            }
            // About as many in each division, and in every roster
            let even = 0.5_f32.powi((has(division) - fewest) as i32) * (1.0 + 0.01 * free as f32);
            // How many better ones to expect in a competition
            let mut better = 0.0;
            for p in players.iter().filter(|p| p.division == division) {
                let up = |l: &Lot| l.player == p.player && l.roster == r;
                let plays = p.plays.max(0.01);
                if !d.is_taken(p.player, r) || d.lot.as_ref().is_some_and(up) {
                    fits.push(Fit {
                        value: even * plays / (1.0 + better / 6.0),
                        candidate: *p,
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
fn price(d: &Draft, user: i32, fits: &[Fit], player: i32, roster: usize) -> i32 {
    let (mut money, mut empty) = (0, 0);
    for u in d.order.iter().filter(|u| d.empty(**u) > 0) {
        money += d.money(*u);
        empty += d.empty(*u);
    }
    let worth = |f: &Fit| f.value.powf(1.5);
    let all: f32 = fits.iter().take(empty.max(1) as usize).map(worth).sum();
    let Some(fit) = fits
        .iter()
        .find(|f| f.candidate.player == player && f.roster == roster)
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
pub fn choose(d: &mut Draft, user: i32, players: &[Candidate], rng: &mut impl Rng) {
    let fits = fits(d, user, players);
    let Some(best) = fits.first().map(|f| f.value) else {
        // Nobody is left. The same happens as when the time is up.
        let _ = d.time_up(&[], &[]);
        return;
    };
    let near = fits.iter().take(5).filter(|f| f.value >= best * 0.8).count();
    let mut i = 0;
    while i + 1 < near && rng.gen_bool(0.45) {
        i += 1;
    }
    let Fit {
        candidate, roster, ..
    } = fits[i];
    let bid = if d.is_auction() {
        (price(d, user, &fits, candidate.player, roster) / 3).max(1)
    } else {
        0
    };
    let _ = d.choose(user, candidate.player, roster, candidate.division, bid);
}

/// Somebody of these bids, if anybody wants to. False when nobody does.
pub fn bid(d: &mut Draft, users: &[i32], players: &[Candidate], rng: &mut impl Rng) -> bool {
    let Some(lot) = d.lot.clone() else {
        return false;
    };
    let mut eager = Vec::new();
    for &user in users {
        if d.can_outbid(user) {
            let price = price(d, user, &fits(d, user, players), lot.player, lot.roster);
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
    d.bid(user, lot.player, lot.bid + more).is_ok()
}
