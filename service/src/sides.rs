//! Games beside the rosters, which need no draft: one player for each
//! competition, tips of who wins, and one player from each group. Everyone
//! chooses before a competition starts, and sees the others' choices after that.

use crate::admin::db_error;
use crate::deals::{named, player_names, user_names, Named};
use crate::dto::{CompetitionInfo, Division};
use crate::error::GenericError;
use crate::pool::PoolPlayer;
use crate::rules::{self, GroupRules, TipRules};
use crate::status::everyone;
use chrono::{NaiveDate, Utc};
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::{competition, registration, side_entry, side_score};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::OnConflict;
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, GenericError>;

/// So far ahead one can choose.
const AHEAD: usize = 3;

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Game {
    OneAndDone,
    Tips,
    Groups,
}

impl Game {
    pub(crate) const ALL: [Self; 3] = [Self::OneAndDone, Self::Tips, Self::Groups];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::OneAndDone => "OneAndDone",
            Self::Tips => "Tips",
            Self::Groups => "Groups",
        }
    }

    fn read(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.name() == name)
    }

    pub(crate) fn is_on(self, rules: &rules::Rules) -> bool {
        match self {
            Self::OneAndDone => rules.one_and_done,
            Self::Tips => rules.tips.is_some(),
            Self::Groups => rules.groups.is_some(),
        }
    }
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chosen {
    pub player: i32,
    pub division: Division,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct Choice {
    /// One, or one from each division or group
    pub players: Vec<Chosen>,
    /// With tips: the winning score in the first division, over or under par
    #[serde(default)]
    pub score: Option<i32>,
}

#[derive(Serialize, JsonSchema, Debug)]
struct Entry {
    user: Named,
    game: Game,
    choice: Choice,
    /// None until there are results
    score: Option<i32>,
}

#[derive(Serialize, JsonSchema, Debug)]
struct SideCompetition {
    id: i32,
    name: String,
    start_date: NaiveDate,
    /// One can still choose
    open: bool,
    over: bool,
    /// Only the user's own while it is open
    entries: Vec<Entry>,
    /// Who can be chosen, while it is open
    players: Vec<Chosen>,
    /// Best first, when there are groups to choose from
    groups: Vec<Vec<Chosen>>,
}

#[derive(Serialize, JsonSchema, Debug)]
struct SideRow {
    user: Named,
    score: i32,
}

#[derive(Serialize, JsonSchema, Debug)]
struct SideTable {
    game: Game,
    /// Best first
    rows: Vec<SideRow>,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Sides {
    one_and_done: bool,
    tips: Option<TipRules>,
    groups: Option<GroupRules>,
    divisions: Vec<Division>,
    /// Those that are over, the one that is on, and the next ones
    competitions: Vec<SideCompetition>,
    /// Those that the user has had already, so that they cannot be the one again
    used: Vec<i32>,
    tables: Vec<SideTable>,
    /// Of everyone who has been chosen or can be, by PDGA number
    names: HashMap<i32, String>,
}

pub(crate) fn is_open(c: &competition::Model) -> bool {
    c.status == CompetitionStatus::NotStarted && c.start_date >= Utc::now().date_naive()
}

/// Of this season, in order.
async fn competitions(db: &impl ConnectionTrait, id: i32) -> Result<Vec<competition::Model>> {
    let mut all = crate::get_competitions_in_fantasy_tournament(db, id, false).await?;
    all.sort_by_key(|c| (c.start_date, c.id));
    Ok(all)
}

/// The next ones that one can choose for.
pub(crate) async fn open(db: &impl ConnectionTrait, id: i32) -> Result<Vec<competition::Model>> {
    let mut all = competitions(db, id).await?;
    all.retain(is_open);
    all.truncate(AHEAD);
    Ok(all)
}

/// Those who are, or usually would be, in the competition.
pub(crate) async fn who_plays(
    db: &impl ConnectionTrait,
    competition: i32,
    pool: &[PoolPlayer],
) -> Result<Vec<PoolPlayer>> {
    let listed: HashSet<(i32, Division)> = registration::Entity::find()
        .filter(registration::Column::CompetitionId.eq(competition))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|r| (r.pdga_number, r.division.into()))
        .collect();
    let divisions: HashSet<Division> = listed.iter().map(|(_, d)| *d).collect();
    Ok(pool
        .iter()
        .filter(|p| {
            if divisions.contains(&p.division) {
                listed.contains(&(p.pdga_number, p.division))
            } else {
                p.plays >= 0.3
            }
        })
        .cloned()
        .collect())
}

/// By how far down each is in the own division, so that every division has players
/// in every group. All but the last have equally many; half of all are in it.
fn grouped(players: &[(Chosen, Option<i32>)], groups: usize) -> Vec<Vec<Chosen>> {
    let mut by_division: HashMap<Division, Vec<&(Chosen, Option<i32>)>> = HashMap::new();
    for p in players {
        by_division.entry(p.0.division).or_default().push(p);
    }
    let mut out: Vec<Vec<(usize, Chosen)>> = vec![Vec::new(); groups];
    let mut divisions: Vec<_> = by_division.into_iter().collect();
    divisions.sort_by_key(|(d, _)| *d);
    for (_, mut all) in divisions {
        all.sort_by_key(|(c, rating)| (std::cmp::Reverse(*rating), c.player));
        let size = all.len().div_ceil(2 * (groups - 1)).max(1);
        for (i, (c, _)) in all.into_iter().enumerate() {
            out[(i / size).min(groups - 1)].push((i, *c));
        }
    }
    out.into_iter()
        .map(|mut g| {
            g.sort_by_key(|(i, c)| (*i, c.division));
            g.into_iter().map(|(_, c)| c).collect()
        })
        .collect()
}

pub(crate) async fn groups_of(
    db: &impl ConnectionTrait,
    competition: i32,
    pool: &[PoolPlayer],
    rules: &GroupRules,
) -> Result<Vec<Vec<Chosen>>> {
    let players: Vec<_> = who_plays(db, competition, pool)
        .await?
        .into_iter()
        .map(|p| {
            let chosen = Chosen {
                player: p.pdga_number,
                division: p.division,
            };
            (chosen, p.rating)
        })
        .collect();
    Ok(grouped(&players, rules.groups as usize))
}

async fn entries(db: &impl ConnectionTrait, id: i32) -> Result<Vec<(side_entry::Model, Game, Choice)>> {
    Ok(side_entry::Entity::find()
        .filter(side_entry::Column::FantasyTournamentId.eq(id))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .filter_map(|e| {
            let game = Game::read(&e.game)?;
            let choice = serde_json::from_str(&e.choice).ok()?;
            Some((e, game, choice))
        })
        .collect())
}

pub async fn show(db: &impl ConnectionTrait, id: i32, user: i32) -> Result<Sides> {
    let rules = rules::show(db, id).await?;
    let all = competitions(db, id).await?;
    let can_choose: Vec<i32> = open(db, id).await?.iter().map(|c| c.id).collect();
    let entries = entries(db, id).await?;
    let scores = side_score::Entity::find()
        .filter(side_score::Column::FantasyTournamentId.eq(id))
        .filter(crate::pause::shown(side_score::Column::CompetitionId))
        .all(db)
        .await
        .map_err(db_error)?;
    let on = Game::ALL.into_iter().any(|g| g.is_on(&rules));
    let pool = if on && !can_choose.is_empty() {
        crate::draft::players(db, id).await?
    } else {
        Vec::new()
    };
    let members = everyone(db, id).await?;
    let users = user_names(
        db,
        members.iter().copied().chain(entries.iter().map(|e| e.0.user_id)),
    )
    .await?;

    let mut shown = Vec::new();
    let mut numbers: HashSet<i32> = HashSet::new();
    let mut used = Vec::new();
    for c in all {
        let is_open = can_choose.contains(&c.id);
        if is_open_later(&c, is_open) {
            continue;
        }
        let mut mine = Vec::new();
        for (e, game, choice) in entries.iter().filter(|(e, ..)| e.competition_id == c.id) {
            if is_open && e.user_id != user {
                continue;
            }
            if *game == Game::OneAndDone && e.user_id == user {
                used.extend(choice.players.iter().map(|p| p.player));
            }
            numbers.extend(choice.players.iter().map(|p| p.player));
            mine.push(Entry {
                user: named(&users, e.user_id),
                game: *game,
                choice: choice.clone(),
                score: scores
                    .iter()
                    .find(|s| s.competition_id == c.id && s.user_id == e.user_id && s.game == e.game)
                    .map(|s| s.score),
            });
        }
        mine.sort_by_key(|e| (e.game.name(), std::cmp::Reverse(e.score)));
        let groups = match &rules.groups {
            Some(g) if is_open => groups_of(db, c.id, &pool, g).await?,
            _ => Vec::new(),
        };
        let players: Vec<Chosen> = if is_open {
            let playing = who_plays(db, c.id, &pool).await?;
            let chosen = |p: &PoolPlayer| Chosen {
                player: p.pdga_number,
                division: p.division,
            };
            playing.iter().map(chosen).collect()
        } else {
            Vec::new()
        };
        numbers.extend(players.iter().map(|p| p.player));
        numbers.extend(groups.iter().flatten().map(|p| p.player));
        shown.push(SideCompetition {
            id: c.id,
            name: c.name.trim().to_owned(),
            start_date: c.start_date,
            open: is_open,
            over: c.status == CompetitionStatus::Finished,
            entries: mine,
            players,
            groups,
        });
    }
    let season: HashSet<i32> = shown.iter().map(|c| c.id).collect();
    let tables = Game::ALL
        .into_iter()
        .filter(|g| g.is_on(&rules))
        .map(|game| {
            let mut rows: Vec<SideRow> = members
                .iter()
                .map(|&u| SideRow {
                    user: named(&users, u),
                    score: scores
                        .iter()
                        .filter(|s| s.user_id == u && s.game == game.name())
                        .filter(|s| season.contains(&s.competition_id))
                        .map(|s| s.score)
                        .sum(),
                })
                .collect();
            rows.sort_by_key(|r| (-r.score, r.user.name.to_lowercase()));
            SideTable { game, rows }
        })
        .collect();
    Ok(Sides {
        one_and_done: rules.one_and_done,
        tips: rules.tips,
        groups: rules.groups,
        divisions: crate::divisions::of_tournaments(db, vec![id]).await?,
        competitions: shown,
        used,
        tables,
        names: player_names(db, numbers).await?,
    })
}

/// Those that somebody has had in one and done this season.
pub(crate) async fn used(db: &impl ConnectionTrait, id: i32, user: i32) -> Result<HashSet<i32>> {
    let season: HashSet<i32> = competitions(db, id).await?.iter().map(|c| c.id).collect();
    Ok(entries(db, id)
        .await?
        .into_iter()
        .filter(|(e, g, _)| *g == Game::OneAndDone && e.user_id == user && season.contains(&e.competition_id))
        .flat_map(|(_, _, c)| c.players)
        .map(|p| p.player)
        .collect())
}

/// Too far ahead, or it never took place.
fn is_open_later(c: &competition::Model, open: bool) -> bool {
    c.status == CompetitionStatus::NotStarted && !open
}

pub async fn choose(
    db: &impl ConnectionTrait,
    id: i32,
    competition: i32,
    user: i32,
    game: Game,
    new: Choice,
) -> Result<()> {
    let rules = rules::show(db, id).await?;
    if !game.is_on(&rules) {
        return Err(GenericError::Conflict(
            "That game is not played in the tournament",
        ));
    }
    if !everyone(db, id).await?.contains(&user) {
        return Err(GenericError::NotPermitted(
            "You do not take part in the tournament",
        ));
    }
    if !open(db, id).await?.iter().any(|c| c.id == competition) {
        return Err(GenericError::Conflict(
            "It is too late, or too early, to choose for that competition",
        ));
    }
    let pool = crate::draft::players(db, id).await?;
    let known = |c: &Chosen| {
        pool.iter()
            .any(|p| p.pdga_number == c.player && p.division == c.division)
    };
    let divisions = crate::divisions::of_tournaments(db, vec![id]).await?;
    if !new
        .players
        .iter()
        .all(|c| known(c) && divisions.contains(&c.division))
    {
        return Err(GenericError::BadRequest("That player cannot be chosen here"));
    }
    let bad = |why| Err(GenericError::BadRequest(why));
    match game {
        Game::OneAndDone => {
            let [one] = new.players[..] else {
                return bad("Choose one player");
            };
            let season: HashSet<i32> = competitions(db, id).await?.iter().map(|c| c.id).collect();
            let used = entries(db, id).await?.iter().any(|(e, g, choice)| {
                *g == game
                    && e.user_id == user
                    && e.competition_id != competition
                    && season.contains(&e.competition_id)
                    && choice.players.iter().any(|p| p.player == one.player)
            });
            if used {
                return Err(GenericError::Conflict(
                    "You have chosen that player for another competition this season",
                ));
            }
        }
        Game::Tips => {
            let mut given: Vec<Division> = new.players.iter().map(|p| p.division).collect();
            given.sort_unstable();
            given.dedup();
            if given.is_empty() || given.len() != new.players.len() {
                return bad("Choose one winner in each division");
            }
            if new.score.is_some_and(|s| !(-150..=150).contains(&s)) {
                return bad("The winning score is over or under par, such as -32");
            }
        }
        Game::Groups => {
            let Some(rules) = &rules.groups else {
                return bad("There are no groups");
            };
            let groups = groups_of(db, competition, &pool, rules).await?;
            let filled = groups.iter().filter(|g| !g.is_empty());
            let one_each = filled
                .clone()
                .all(|g| new.players.iter().filter(|p| g.contains(p)).count() == 1);
            if !one_each || new.players.len() != filled.count() {
                return bad("Choose one player from each group. Reload the page if the groups have changed");
            }
        }
    }
    let choice = Choice {
        score: new.score.filter(|_| game == Game::Tips),
        players: new.players,
    };
    side_entry::Entity::insert(side_entry::ActiveModel {
        fantasy_tournament_id: Set(id),
        competition_id: Set(competition),
        user_id: Set(user),
        game: Set(game.name().to_owned()),
        choice: Set(serde_json::to_string(&choice)
            .map_err(|_| GenericError::UnknownError("The choice could not be saved"))?),
        made_at: Set(Utc::now().fixed_offset()),
    })
    .on_conflict(
        OnConflict::columns([
            side_entry::Column::FantasyTournamentId,
            side_entry::Column::CompetitionId,
            side_entry::Column::UserId,
            side_entry::Column::Game,
        ])
        .update_columns([side_entry::Column::Choice, side_entry::Column::MadeAt])
        .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    Ok(())
}

/// Those whose guess is nearest to the score, all of them when several are.
fn nearest(guesses: &[(i32, i32)], score: i32) -> HashSet<i32> {
    let off = |g: i32| (g - score).abs();
    let least = guesses.iter().map(|(_, g)| off(*g)).min();
    guesses
        .iter()
        .filter(|(_, g)| Some(off(*g)) == least)
        .map(|(u, _)| *u)
        .collect()
}

/// Counted together with the scores of the rosters, also while it is on.
pub(crate) async fn save(db: &impl ConnectionTrait, info: &CompetitionInfo, id: i32) -> Result<()> {
    let competition = info.competition_id as i32;
    let entries: Vec<_> = entries(db, id)
        .await?
        .into_iter()
        .filter(|(e, ..)| e.competition_id == competition)
        .collect();
    if entries.is_empty() {
        return Ok(());
    }
    let rules = rules::show(db, id).await?;
    let points = info.player_points(db, id).await?;
    let of = |c: &Chosen| points.get(&(c.player, c.division)).copied().unwrap_or(0);
    let status: CompetitionStatus = info.status().into();
    let over = status == CompetitionStatus::Finished;
    let divisions = crate::divisions::of_tournaments(db, vec![id]).await?;
    let winners: HashMap<Division, (Vec<i32>, i32)> = divisions
        .iter()
        .filter_map(|d| Some((*d, info.winners(*d)?)))
        .collect();
    let guesses: Vec<(i32, i32)> = entries
        .iter()
        .filter(|(_, g, _)| *g == Game::Tips)
        .filter_map(|(e, _, c)| Some((e.user_id, c.score?)))
        .collect();
    let closest = divisions
        .first()
        .and_then(|d| winners.get(d))
        .map(|(_, score)| nearest(&guesses, *score))
        .unwrap_or_default();

    let mut rows = Vec::new();
    for (e, game, choice) in entries {
        let score = match game {
            Game::OneAndDone if rules.one_and_done => choice.players.iter().map(of).sum(),
            Game::Groups => {
                let Some(g) = &rules.groups else { continue };
                let mut all: Vec<i32> = choice.players.iter().map(of).collect();
                all.sort_unstable_by_key(|p| -p);
                all.iter().take(g.counting as usize).sum()
            }
            // Nobody has won before it is over
            Game::Tips if over => {
                let Some(t) = &rules.tips else { continue };
                let right = choice
                    .players
                    .iter()
                    .filter(|c| {
                        winners
                            .get(&c.division)
                            .is_some_and(|(w, _)| w.contains(&c.player))
                    })
                    .count();
                let near = if closest.contains(&e.user_id) {
                    t.closest
                } else {
                    0
                };
                right as i32 * t.winner + near
            }
            _ => continue,
        };
        rows.push(side_score::ActiveModel {
            fantasy_tournament_id: Set(id),
            competition_id: Set(competition),
            user_id: Set(e.user_id),
            game: Set(e.game),
            score: Set(score),
        });
    }
    side_score::Entity::delete_many()
        .filter(side_score::Column::FantasyTournamentId.eq(id))
        .filter(crate::pause::shown(side_score::Column::CompetitionId))
        .filter(side_score::Column::CompetitionId.eq(competition))
        .exec(db)
        .await
        .map_err(db_error)?;
    if !rows.is_empty() {
        side_score::Entity::insert_many(rows)
            .exec_without_returning(db)
            .await
            .map_err(db_error)?;
    }
    Ok(())
}

/// What the tips add to the standings, by user and competition.
pub(crate) async fn in_standings(db: &impl ConnectionTrait, id: i32) -> Result<Vec<side_score::Model>> {
    if !rules::show(db, id).await?.tips.is_some_and(|t| t.in_standings) {
        return Ok(Vec::new());
    }
    side_score::Entity::find()
        .filter(side_score::Column::FantasyTournamentId.eq(id))
        .filter(crate::pause::shown(side_score::Column::CompetitionId))
        .filter(side_score::Column::Game.eq(Game::Tips.name()))
        .all(db)
        .await
        .map_err(db_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Division::{FPO, MPO};

    #[test]
    fn groups_have_every_division() {
        let one = |player, division| (Chosen { player, division }, Some(1000 - player));
        let players: Vec<_> = (0..12)
            .map(|i| one(i, MPO))
            .chain((100..104).map(|i| one(i, FPO)))
            .collect();
        let groups = grouped(&players, 4);
        let numbers: Vec<Vec<i32>> = groups
            .iter()
            .map(|g| g.iter().map(|c| c.player).collect())
            .collect();
        assert_eq!(numbers[0], [0, 100, 1]);
        assert_eq!(numbers[1], [101, 2, 3]);
        assert_eq!(numbers[3], [103, 6, 7, 8, 9, 10, 11]);
        assert_eq!(grouped(&[], 3), vec![Vec::<Chosen>::new(); 3]);
    }

    #[test]
    fn the_nearest_guess() {
        assert_eq!(
            nearest(&[(1, -30), (2, -26), (3, -10)], -28),
            HashSet::from([1, 2])
        );
        assert!(nearest(&[], -28).is_empty());
    }
}
