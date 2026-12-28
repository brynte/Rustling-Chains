//! What a round looks like after some of its holes.

use crate::types::{Division, User};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
pub struct Board {
    pub name: String,
    /// The user has paused the results, and this is of a later week.
    pub paused: bool,
    pub running: bool,
    pub cards: Vec<Card>,
    pub owned: Vec<Owned>,
}

/// A disc golfer in the tournament, and who has them.
#[derive(Clone, Debug, Deserialize)]
pub struct Owned {
    pub player: i32,
    pub users: Vec<Owner>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Owner {
    pub id: i32,
    pub name: String,
}

/// A round in a division.
#[derive(Clone, Debug, Deserialize)]
pub struct Card {
    pub round: usize,
    pub label: String,
    pub division: Division,
    pub course: String,
    pub holes: Vec<Hole>,
    pub players: Vec<Player>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Hole {
    pub label: String,
    pub par: i32,
    /// In metres.
    pub length: Option<i32>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Player {
    pub id: Option<i32>,
    pub name: String,
    /// Over or under par before the round.
    pub before: i32,
    pub scores: Vec<Option<u8>>,
    /// The hole that they begin on, counted from 0.
    pub start: usize,
    pub tee_time: Option<String>,
    pub finished: bool,
    /// Gave up, or was disqualified.
    pub out: bool,
    /// According to PDGA, which knows of playoffs.
    pub place: Option<i32>,
}

/// A player as far as is shown.
pub struct Row<'a> {
    pub player: &'a Player,
    /// None for a hole that is not played or not shown yet.
    pub scores: Vec<Option<u8>>,
    pub thru: usize,
    /// Over or under par, in the round and in all.
    pub round: i32,
    pub total: i32,
    pub out: bool,
    pub place: String,
}

impl Player {
    pub fn played(&self) -> usize {
        self.scores.iter().flatten().count()
    }

    /// The first holes that they played, wherever they began.
    fn after(&self, holes: Option<usize>) -> Vec<Option<u8>> {
        let n = self.scores.len();
        let Some(holes) = holes.filter(|h| *h < n) else {
            return self.scores.clone();
        };
        let mut shown = vec![None; n];
        for i in (0..holes).map(|i| (self.start + i) % n) {
            shown[i] = self.scores[i];
        }
        shown
    }
}

impl Card {
    /// The most holes that anybody has played.
    pub fn played(&self) -> usize {
        self.players.iter().map(Player::played).max().unwrap_or(0)
    }

    /// The standings after so many holes of the round, or as they are now.
    pub fn rows(&self, after: Option<usize>) -> Vec<Row<'_>> {
        let mut rows: Vec<Row> = self
            .players
            .iter()
            .map(|player| {
                let scores = player.after(after);
                let thru = scores.iter().flatten().count();
                let round = scores
                    .iter()
                    .zip(&self.holes)
                    .filter_map(|(s, h)| Some(i32::from((*s)?) - h.par))
                    .sum();
                Row {
                    out: player.out && after.is_none_or(|a| a > thru || a >= self.holes.len()),
                    total: player.before + round,
                    player,
                    scores,
                    thru,
                    round,
                    place: String::new(),
                }
            })
            .collect();
        // PDGA knows who won a playoff, once everything is shown
        let settled = rows
            .iter()
            .all(|r| r.out || (r.player.finished && r.thru == r.player.played() && r.player.place.is_some()));
        rows.sort_by_key(|r| {
            let place = r.player.place.filter(|_| settled && !r.out);
            (r.out, r.total, place, r.player.name.clone())
        });
        let totals: Vec<i32> = rows.iter().filter(|r| !r.out).map(|r| r.total).collect();
        for r in &mut rows {
            r.place = match r.player.place.filter(|_| settled) {
                _ if r.out => "DNF".to_owned(),
                Some(place) => place.to_string(),
                None => (1 + totals.iter().filter(|t| **t < r.total).count()).to_string(),
            };
        }
        rows
    }
}

/// "E", "+2" or "−3".
pub fn to_par(score: i32) -> String {
    match score {
        0 => "E".to_owned(),
        1.. => format!("+{score}"),
        // A real minus sign
        _ => format!("−{}", -score),
    }
}

impl Board {
    pub fn divisions(&self) -> Vec<Division> {
        let mut all: Vec<Division> = self.cards.iter().map(|c| c.division).collect();
        all.sort();
        all.dedup();
        all
    }

    pub fn rounds(&self, division: Division) -> Vec<&Card> {
        let mut all: Vec<&Card> = self.cards.iter().filter(|c| c.division == division).collect();
        all.sort_by_key(|c| c.round);
        all
    }

    pub fn owners(&self, player: Option<i32>) -> &[Owner] {
        player
            .and_then(|p| self.owned.iter().find(|o| o.player == p))
            .map_or(&[], |o| o.users.as_slice())
    }
}

/// How far the user wants to see.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    /// None for the latest that has begun.
    pub round: Option<usize>,
    /// How many holes; none for all that there is.
    pub after: Option<usize>,
}

impl Position {
    pub const LIVE: Self = Self {
        round: None,
        after: None,
    };

    pub fn start(rounds: &[&Card]) -> Self {
        Self {
            round: rounds.first().map(|c| c.round),
            after: Some(0),
        }
    }

    /// The round that is shown.
    pub fn index(self, rounds: &[&Card]) -> usize {
        self.round
            .and_then(|r| rounds.iter().position(|c| c.round == r))
            .or_else(|| rounds.iter().rposition(|c| c.played() > 0))
            .unwrap_or(0)
    }

    /// Stops at what is shown now.
    pub fn paused(self, rounds: &[&Card]) -> Self {
        let card = rounds[self.index(rounds)];
        Self {
            round: Some(card.round),
            after: Some(self.after.unwrap_or(card.played())),
        }
    }

    pub fn back(self, rounds: &[&Card]) -> Option<Self> {
        let i = self.index(rounds);
        let now = self.after.unwrap_or(rounds[i].played());
        let (i, after) = match now.checked_sub(1) {
            Some(after) => (i, after),
            None => {
                let before = i.checked_sub(1)?;
                (before, rounds[before].holes.len())
            }
        };
        Some(Self {
            round: Some(rounds[i].round),
            after: Some(after),
        })
    }

    /// None when there is no more to show, so far.
    pub fn forward(self, rounds: &[&Card]) -> Option<Self> {
        let i = self.index(rounds);
        let after = self.after?;
        let (i, after) = if after < rounds[i].played() {
            (i, after + 1)
        } else {
            rounds.get(i + 1).filter(|c| c.played() > 0)?;
            (i + 1, 0)
        };
        Some(Self {
            round: Some(rounds[i].round),
            after: Some(after),
        })
    }
}

/// The users that have the disc golfer, in a few words.
pub fn owner_names(owners: &[Owner], me: &User) -> String {
    owners
        .iter()
        .map(|o| if o.id == me.id { "You" } else { o.name.as_str() })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(name: &str, before: i32, start: usize, scores: &[u8]) -> Player {
        Player {
            id: None,
            name: name.into(),
            before,
            scores: scores.iter().map(|s| Some(*s).filter(|s| *s > 0)).collect(),
            start,
            tee_time: None,
            finished: !scores.contains(&0),
            out: false,
            place: None,
        }
    }

    fn card(round: usize, players: Vec<Player>) -> Card {
        let hole = |i: usize| Hole {
            label: i.to_string(),
            par: 3,
            length: None,
        };
        Card {
            round,
            label: format!("Round {round}"),
            division: Division::Mpo,
            course: String::new(),
            holes: (1..=4).map(hole).collect(),
            players,
        }
    }

    fn places<'a>(rows: &'a [Row]) -> Vec<(&'a str, &'a str, i32, usize)> {
        rows.iter()
            .map(|r| (r.player.name.as_str(), r.place.as_str(), r.total, r.thru))
            .collect()
    }

    #[test]
    fn standings_after_each_hole() {
        // B begins on the third hole
        let c = card(
            2,
            vec![
                player("A", -2, 0, &[2, 3, 5, 3]),
                player("B", 0, 2, &[2, 2, 2, 3]),
            ],
        );
        assert_eq!(places(&c.rows(Some(0))), [("A", "1", -2, 0), ("B", "2", 0, 0)]);
        assert_eq!(places(&c.rows(Some(1))), [("A", "1", -3, 1), ("B", "2", -1, 1)]);
        let rows = c.rows(Some(3));
        assert_eq!(places(&rows), [("B", "1", -2, 3), ("A", "2", -1, 3)]);
        assert_eq!(rows[0].scores, [Some(2), None, Some(2), Some(3)]);
        assert_eq!(places(&c.rows(None)), [("B", "1", -3, 4), ("A", "2", -1, 4)]);
    }

    #[test]
    fn playoffs_and_those_who_gave_up() {
        let (mut a, mut b) = (player("A", 0, 0, &[3; 4]), player("B", 0, 0, &[3; 4]));
        (a.place, b.place) = (Some(2), Some(1));
        let mut c = player("C", 0, 0, &[2, 0, 0, 0]);
        c.out = true;
        let c = card(1, vec![a, b, c]);
        assert_eq!(
            places(&c.rows(None)),
            [("B", "1", 0, 4), ("A", "2", 0, 4), ("C", "DNF", -1, 1)]
        );
        // Not told before it happens
        assert_eq!(
            places(&c.rows(Some(1))),
            [("C", "1", -1, 1), ("A", "2", 0, 1), ("B", "2", 0, 1)]
        );
    }

    #[test]
    fn steps_through_the_rounds() {
        let one = card(1, vec![player("A", 0, 0, &[3; 4])]);
        let two = card(2, vec![player("A", 0, 0, &[3, 3, 0, 0])]);
        let three = card(3, vec![player("A", 0, 0, &[0; 4])]);
        let all = [&one, &two, &three];
        let at = |round, after| Position {
            round: Some(round),
            after: Some(after),
        };
        assert_eq!(Position::start(&all), at(1, 0));
        assert_eq!(at(1, 0).back(&all), None);
        assert_eq!(at(1, 3).forward(&all), Some(at(1, 4)));
        assert_eq!(at(1, 4).forward(&all), Some(at(2, 0)));
        assert_eq!(at(2, 0).back(&all), Some(at(1, 4)));
        // No further than what has been played
        assert_eq!(at(2, 2).forward(&all), None);
        assert_eq!(Position::LIVE.index(&all), 1);
        assert_eq!(Position::LIVE.paused(&all), at(2, 2));
        assert_eq!(Position::LIVE.back(&all), Some(at(2, 1)));
        assert_eq!(Position::LIVE.forward(&all), None);
    }

    #[test]
    fn par() {
        assert_eq!([to_par(0), to_par(2), to_par(-3)], ["E", "+2", "−3"]);
    }
}
