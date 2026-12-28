//! Parts of a season with standings of their own, playoffs, and what is left of
//! the seasons that are over.

use crate::admin::{begin, checked_name, commit, db_error};
use crate::dto::User;
use crate::error::GenericError;
use crate::get_competitions_in_fantasy_tournament;
use crate::pause;
use chrono::{NaiveDate, Utc};
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::user_competition_score_in_fantasy_tournament as user_score;
use entity::{
    bid, competition, competition_in_fantasy_tournament, fantasy_pick, lineup, past_season, player,
    season_part, user,
};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::Expr;
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

type Result<T> = std::result::Result<T, GenericError>;

const MOST_PARTS: usize = 20;

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct PartSettings {
    pub name: String,
    /// It has the competitions from this day until the next part starts
    pub starts_on: NaiveDate,
    /// How many go on to it from the part before, or for the first round of the
    /// playoffs from the whole season so far. None when everyone is in it
    pub qualifiers: Option<i32>,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct Standing {
    pub user: User,
    pub score: i32,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct PartStandings {
    #[serde(flatten)]
    settings: PartSettings,
    /// The names of its competitions
    competitions: Vec<String>,
    /// All of its competitions are over, and there is a part after it or no more to come
    over: bool,
    /// Whether it is settled who is in it
    settled: bool,
    /// Best first
    standings: Vec<Standing>,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Season {
    parts: Vec<PartStandings>,
}

/// A competition as far as the standings need it.
struct Played {
    name: String,
    start: NaiveDate,
    over: bool,
    /// By user
    scores: HashMap<i32, i32>,
}

/// Best first; `before` decides between those who are equal.
fn sorted(mut list: Vec<Standing>, before: &HashMap<i32, i32>) -> Vec<Standing> {
    list.sort_by_key(|s| {
        let earlier = before.get(&s.user.id).copied().unwrap_or(0);
        (-s.score, -earlier, s.user.username.to_lowercase())
    });
    list
}

fn count(parts: Vec<PartSettings>, played: &[Played], users: &[User]) -> Vec<PartStandings> {
    let mut all: Vec<PartStandings> = Vec::new();
    let mut season: HashMap<i32, i32> = HashMap::new();
    for (i, part) in parts.iter().enumerate() {
        let end = parts.get(i + 1).map(|p| p.starts_on);
        let within = |c: &&Played| (c.start >= part.starts_on || i == 0) && end.map_or(true, |e| c.start < e);
        let mine: Vec<&Played> = played.iter().filter(within).collect();
        let before = season.clone();
        let (who, settled) = match part.qualifiers {
            None => (users.to_vec(), true),
            Some(n) => {
                let earlier: Vec<&Played> = played.iter().filter(|c| c.start < part.starts_on).collect();
                let settled = !earlier.is_empty() && earlier.iter().all(|c| c.over);
                let from = match all.last() {
                    // From one round of the playoffs to the next
                    Some(p) if p.settings.qualifiers.is_some() => p.standings.clone(),
                    _ => sorted(
                        users
                            .iter()
                            .map(|u| Standing {
                                score: before.get(&u.id).copied().unwrap_or(0),
                                user: u.clone(),
                            })
                            .collect(),
                        &HashMap::new(),
                    ),
                };
                (
                    from.into_iter().take(n.max(0) as usize).map(|s| s.user).collect(),
                    settled,
                )
            }
        };
        let standings = who
            .into_iter()
            .map(|user| Standing {
                score: mine.iter().filter_map(|c| c.scores.get(&user.id)).sum(),
                user,
            })
            .collect();
        for c in &mine {
            for (user, score) in &c.scores {
                *season.entry(*user).or_default() += score;
            }
        }
        all.push(PartStandings {
            settings: part.clone(),
            competitions: mine.iter().map(|c| c.name.clone()).collect(),
            over: !mine.is_empty() && mine.iter().all(|c| c.over),
            settled,
            standings: sorted(standings, &before),
        });
    }
    all
}

async fn settings(db: &impl ConnectionTrait, tournament_id: i32) -> Result<Vec<PartSettings>> {
    Ok(season_part::Entity::find()
        .filter(season_part::Column::FantasyTournamentId.eq(tournament_id))
        .order_by_asc(season_part::Column::StartsOn)
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|p| PartSettings {
            name: p.name,
            starts_on: p.starts_on,
            qualifiers: p.qualifiers,
        })
        .collect())
}

pub async fn show(db: &impl ConnectionTrait, tournament_id: i32) -> Result<Season> {
    let parts = settings(db, tournament_id).await?;
    if parts.is_empty() {
        return Ok(Season { parts: Vec::new() });
    }
    let mut competitions = get_competitions_in_fantasy_tournament(db, tournament_id, false).await?;
    competitions.sort_by_key(|c| c.start_date);
    let scores = user_score::Entity::find()
        .filter(user_score::Column::FantasyTournamentId.eq(tournament_id))
        .filter(pause::shown(user_score::Column::CompetitionId))
        .all(db)
        .await
        .map_err(db_error)?;
    let played: Vec<Played> = competitions
        .into_iter()
        .map(|c| {
            let mut by_user = HashMap::new();
            for s in scores.iter().filter(|s| s.competition_id == c.id) {
                *by_user.entry(s.user).or_default() += s.score;
            }
            Played {
                name: c.name.trim().to_owned(),
                start: c.start_date,
                over: c.status == CompetitionStatus::Finished && !pause::is_hidden(c.id),
                scores: by_user,
            }
        })
        .collect();
    let users: Vec<User> = crate::get_user_participants_in_tournament(db, tournament_id)
        .await?
        .into_iter()
        .map(|u| u.user)
        .collect();
    Ok(Season {
        parts: count(parts, &played, &users),
    })
}

fn check(parts: &[PartSettings]) -> Result<()> {
    let bad = |why| Err(GenericError::BadRequest(why));
    if parts.len() > MOST_PARTS {
        return bad("A season can have at most 20 parts");
    }
    if parts.windows(2).any(|w| w[0].starts_on == w[1].starts_on) {
        return bad("Two parts cannot start on the same day");
    }
    if parts
        .iter()
        .any(|p| p.qualifiers.is_some_and(|q| !(2..=1000).contains(&q)))
    {
        return bad("At least two must go on to the playoffs");
    }
    if parts.first().is_some_and(|p| p.qualifiers.is_some()) {
        return bad("Something must be played before the playoffs");
    }
    if parts
        .windows(2)
        .any(|w| w[0].qualifiers.is_some() && w[1].qualifiers.is_none())
    {
        return bad("The playoffs come last");
    }
    if parts
        .windows(2)
        .any(|w| match (w[0].qualifiers, w[1].qualifiers) {
            (Some(a), Some(b)) => b >= a,
            _ => false,
        })
    {
        return bad("Fewer must go on to each round of the playoffs");
    }
    Ok(())
}

pub async fn set_parts(
    db: &DatabaseConnection,
    tournament_id: i32,
    mut parts: Vec<PartSettings>,
) -> Result<()> {
    parts.sort_by_key(|p| p.starts_on);
    check(&parts)?;
    let mut rows = Vec::new();
    for p in parts {
        rows.push(season_part::ActiveModel {
            id: NotSet,
            fantasy_tournament_id: Set(tournament_id),
            name: Set(checked_name(&p.name)?),
            starts_on: Set(p.starts_on),
            qualifiers: Set(p.qualifiers),
        });
    }
    let txn = begin(db).await?;
    season_part::Entity::delete_many()
        .filter(season_part::Column::FantasyTournamentId.eq(tournament_id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    if !rows.is_empty() {
        season_part::Entity::insert_many(rows)
            .exec(&txn)
            .await
            .map_err(db_error)?;
    }
    commit(txn).await
}

#[derive(Deserialize, JsonSchema, Debug)]
pub struct EndSeason {
    pub name: String,
    /// So that everyone starts the next season without players
    pub clear_rosters: bool,
}

/// What is kept of a season as JSON.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct Kept {
    standings: Vec<Standing>,
    /// The winner of each part, by its name
    parts: Vec<(String, Vec<Standing>)>,
}

/// Puts the standings away and starts again from zero.
pub async fn end(db: &DatabaseConnection, tournament_id: i32, how: EndSeason) -> Result<()> {
    let name = checked_name(&how.name)?;
    let txn = begin(db).await?;
    crate::draft::require_none(&txn, tournament_id).await?;
    let competitions = get_competitions_in_fantasy_tournament(&txn, tournament_id, false).await?;
    if competitions
        .iter()
        .any(|c| c.status == CompetitionStatus::Running)
    {
        return Err(GenericError::Conflict(
            "A competition is on. Wait until it is over",
        ));
    }
    let over: Vec<i32> = competitions
        .iter()
        .filter(|c| c.status == CompetitionStatus::Finished)
        .map(|c| c.id)
        .collect();
    if over.is_empty() {
        return Err(GenericError::Conflict("Nothing has been played this season"));
    }
    let standings = crate::get_user_participants_in_tournament(&txn, tournament_id)
        .await?
        .into_iter()
        .map(|u| Standing {
            user: u.user,
            score: u.score,
        })
        .collect();
    let kept = Kept {
        standings: sorted(standings, &HashMap::new()),
        parts: show(&txn, tournament_id)
            .await?
            .parts
            .into_iter()
            .map(|p| (p.settings.name, p.standings))
            .collect(),
    };
    let json = serde_json::to_string(&kept)
        .map_err(|_| GenericError::UnknownError("The standings could not be saved"))?;
    let season = past_season::ActiveModel {
        id: NotSet,
        fantasy_tournament_id: Set(tournament_id),
        name: Set(name),
        ended_at: Set(Utc::now().fixed_offset()),
        standings: Set(json),
    }
    .insert(&txn)
    .await
    .map_err(db_error)?
    .id;

    competition_in_fantasy_tournament::Entity::update_many()
        .col_expr(
            competition_in_fantasy_tournament::Column::SeasonId,
            Expr::value(season),
        )
        .filter(competition_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
        .filter(competition_in_fantasy_tournament::Column::CompetitionId.is_in(over))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    lineup::Entity::update_many()
        .col_expr(lineup::Column::SeasonId, Expr::value(season))
        .filter(lineup::Column::FantasyTournamentId.eq(tournament_id))
        .filter(lineup::Column::SeasonId.is_null())
        .exec(&txn)
        .await
        .map_err(db_error)?;
    // Those that were not decided too: they were made with last season's money
    bid::Entity::update_many()
        .col_expr(bid::Column::Status, Expr::value("withdrawn"))
        .filter(bid::Column::FantasyTournamentId.eq(tournament_id))
        .filter(bid::Column::Status.eq("open"))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    bid::Entity::update_many()
        .col_expr(bid::Column::SeasonId, Expr::value(season))
        .filter(bid::Column::FantasyTournamentId.eq(tournament_id))
        .filter(bid::Column::SeasonId.is_null())
        .exec(&txn)
        .await
        .map_err(db_error)?;
    season_part::Entity::delete_many()
        .filter(season_part::Column::FantasyTournamentId.eq(tournament_id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    // Everyone is in it again
    entity::elimination::Entity::delete_many()
        .filter(entity::elimination::Column::FantasyTournamentId.eq(tournament_id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    let stay = crate::keepers::settle(&txn, tournament_id, how.clear_rosters).await?;
    if how.clear_rosters {
        fantasy_pick::Entity::delete_many()
            .filter(fantasy_pick::Column::FantasyTournamentId.eq(tournament_id))
            .filter(fantasy_pick::Column::Id.is_not_in(stay))
            .exec(&txn)
            .await
            .map_err(db_error)?;
    }
    commit(txn).await
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct PastSeason {
    name: String,
    ended_at: chrono::DateTime<chrono::FixedOffset>,
    #[serde(flatten)]
    kept: Kept,
    competitions: Vec<PastCompetition>,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct PastCompetition {
    id: i32,
    name: String,
}

#[derive(Serialize, JsonSchema, Debug, PartialEq)]
pub struct Record {
    user: String,
    score: i32,
    competition: String,
    /// When the record is about one player
    player: Option<RecordPlayer>,
}

#[derive(Serialize, JsonSchema, Debug, PartialEq)]
pub struct RecordPlayer {
    id: i32,
    name: String,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct History {
    /// The latest first
    seasons: Vec<PastSeason>,
    /// The most points in one competition, best first
    best_competitions: Vec<Record>,
    /// The most points from one player in one competition, best first
    best_players: Vec<Record>,
    /// Who has won the most competitions, best first
    wins: Vec<(String, u32)>,
}

const RECORDS: usize = 5;

pub async fn history(db: &impl ConnectionTrait, tournament_id: i32) -> Result<History> {
    let links = competition_in_fantasy_tournament::Entity::find()
        .filter(competition_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
        .all(db)
        .await
        .map_err(db_error)?;
    let competitions: HashMap<i32, competition::Model> = competition::Entity::find()
        .filter(competition::Column::Id.is_in(links.iter().map(|l| l.competition_id)))
        .filter(competition::Column::Status.eq(CompetitionStatus::Finished))
        .filter(pause::shown(competition::Column::Id))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|c| (c.id, c))
        .collect();
    let mut seasons = Vec::new();
    for s in past_season::Entity::find()
        .filter(past_season::Column::FantasyTournamentId.eq(tournament_id))
        .order_by_desc(past_season::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?
    {
        // Its standings tell how it all ended
        if links
            .iter()
            .any(|l| l.season_id == Some(s.id) && pause::is_hidden(l.competition_id))
        {
            continue;
        }
        let mut played: Vec<&competition::Model> = links
            .iter()
            .filter(|l| l.season_id == Some(s.id))
            .filter_map(|l| competitions.get(&l.competition_id))
            .collect();
        played.sort_by_key(|c| c.start_date);
        seasons.push(PastSeason {
            name: s.name,
            ended_at: s.ended_at,
            kept: serde_json::from_str(&s.standings)
                .map_err(|_| GenericError::UnknownError("An earlier season could not be read"))?,
            competitions: played
                .into_iter()
                .map(|c| PastCompetition {
                    id: c.id,
                    name: c.name.trim().to_owned(),
                })
                .collect(),
        });
    }

    let scores: Vec<user_score::Model> = user_score::Entity::find()
        .filter(user_score::Column::FantasyTournamentId.eq(tournament_id))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .filter(|s| competitions.contains_key(&s.competition_id))
        .collect();
    let users: HashMap<i32, String> = user::Entity::find()
        .filter(user::Column::Id.is_in(scores.iter().map(|s| s.user)))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|u| (u.id, u.name))
        .collect();
    let name = |id: &i32| users.get(id).cloned().unwrap_or_default();
    let place = |id: &i32| competitions[id].name.trim().to_owned();

    let mut totals: BTreeMap<(i32, i32), i32> = BTreeMap::new();
    for s in &scores {
        *totals.entry((s.competition_id, s.user)).or_default() += s.score;
    }
    let mut best: Vec<_> = totals.iter().collect();
    best.sort_by_key(|(_, score)| -**score);
    let best_competitions = best
        .iter()
        .take(RECORDS)
        .map(|((c, u), score)| Record {
            user: name(u),
            score: **score,
            competition: place(c),
            player: None,
        })
        .collect();

    let mut won: HashMap<i32, u32> = HashMap::new();
    for c in competitions.keys() {
        let top = totals
            .iter()
            .filter(|((id, _), _)| id == c)
            .map(|(_, s)| *s)
            .max()
            .unwrap_or(0);
        for ((id, u), s) in &totals {
            if id == c && *s == top && top > 0 {
                *won.entry(*u).or_default() += 1;
            }
        }
    }
    let mut wins: Vec<(String, u32)> = won.iter().map(|(u, n)| (name(u), *n)).collect();
    wins.sort_by_key(|(name, n)| (std::cmp::Reverse(*n), name.to_lowercase()));

    let mut single: Vec<&user_score::Model> = scores.iter().collect();
    single.sort_by_key(|s| -s.score);
    single.truncate(RECORDS);
    let players: HashMap<i32, String> = player::Entity::find()
        .filter(player::Column::PdgaNumber.is_in(single.iter().map(|s| s.pdga_number)))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|p| (p.pdga_number, format!("{} {}", p.first_name, p.last_name)))
        .collect();
    Ok(History {
        seasons,
        best_competitions,
        best_players: single
            .into_iter()
            .map(|s| Record {
                user: name(&s.user),
                score: s.score,
                competition: place(&s.competition_id),
                player: Some(RecordPlayer {
                    id: s.pdga_number,
                    name: players.get(&s.pdga_number).cloned().unwrap_or_default(),
                }),
            })
            .collect(),
        wins,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(m: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2027, m, 1).unwrap()
    }

    fn part(m: u32, qualifiers: Option<i32>) -> PartSettings {
        PartSettings {
            name: format!("Part {m}"),
            starts_on: day(m),
            qualifiers,
        }
    }

    fn played(m: u32, over: bool, scores: &[(i32, i32)]) -> Played {
        Played {
            name: String::new(),
            start: day(m),
            over,
            scores: scores.iter().copied().collect(),
        }
    }

    fn ids(p: &PartStandings) -> Vec<(i32, i32)> {
        p.standings.iter().map(|s| (s.user.id, s.score)).collect()
    }

    #[test]
    fn parts_and_playoffs() {
        let users: Vec<User> = (1..=4)
            .map(|id| User {
                id,
                username: format!("u{id}"),
            })
            .collect();
        let parts = vec![part(3, None), part(5, None), part(8, Some(3)), part(9, Some(2))];
        let all = [
            // Before the first part, which then has it
            played(1, true, &[(1, 10)]),
            played(4, true, &[(1, 10), (2, 30), (3, 5)]),
            played(6, true, &[(1, 25), (4, 20)]),
            played(8, true, &[(1, 1), (2, 9), (3, 50), (4, 9)]),
            played(9, false, &[(4, 7)]),
        ];
        let s = count(parts, &all, &users);
        assert_eq!(ids(&s[0]), [(2, 30), (1, 20), (3, 5), (4, 0)]);
        assert_eq!(ids(&s[1])[..2], [(1, 25), (4, 20)]);
        // 1 has 45, 2 has 30 and 4 has 20; 2 and 4 are equal in it, and 2 was better before
        assert_eq!(ids(&s[2]), [(2, 9), (4, 9), (1, 1)]);
        assert_eq!(ids(&s[3]), [(4, 7), (2, 0)]);
        assert!(s[3].settled && !s[3].over && s[2].over);
        let s = count(vec![part(3, None), part(5, Some(2))], &all[1..2], &users);
        assert!(s[1].settled);
        let s = count(vec![part(3, None), part(5, Some(2))], &[], &users);
        assert!(!s[1].settled);
    }

    #[test]
    fn checks_parts() {
        assert!(check(&[part(1, None), part(2, Some(4)), part(3, Some(2))]).is_ok());
        for wrong in [
            vec![part(1, Some(4))],
            vec![part(1, None), part(1, None)],
            vec![part(1, None), part(2, Some(1))],
            vec![part(1, None), part(2, Some(4)), part(3, None)],
            vec![part(1, None), part(2, Some(4)), part(3, Some(4))],
        ] {
            assert!(check(&wrong).is_err(), "{wrong:?}");
        }
    }
}
