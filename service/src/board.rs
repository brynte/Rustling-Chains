//! The results of a competition hole by hole, as PDGA has them.

use crate::admin::db_error;
use crate::deals::{user_names, Named};
use crate::dto::{CompetitionInfo, Division};
use crate::error::GenericError;
use crate::{divisions, pause, placeholder, whole};
use chrono::{DateTime, FixedOffset, Utc};
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::user_competition_score_in_fantasy_tournament as user_score;
use entity::{
    bench_score, competition, competition_in_fantasy_tournament as connection, fantasy_pick, round_card,
};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::OnConflict;
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

type Result<T> = std::result::Result<T, GenericError>;

/// Before PDGA is asked again for the holes of an old competition that had none.
const RETRY: Duration = Duration::from_secs(60 * 60);

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct CardHole {
    label: String,
    par: i32,
    /// In metres
    length: Option<i32>,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct CardPlayer {
    /// The PDGA number; none for someone without
    id: Option<i32>,
    name: String,
    country: Option<String>,
    rating: Option<i32>,
    /// Over or under par before the round
    before: i32,
    /// By hole, in the order of the course; none for one that is not played
    scores: Vec<Option<u8>>,
    /// The hole that they begin on, counted from 0
    start: usize,
    tee_time: Option<String>,
    finished: bool,
    /// Gave up, or was disqualified
    out: bool,
    /// According to PDGA, which knows of playoffs
    place: Option<i32>,
}

/// A round in a division.
#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct Card {
    /// Counted from 1, in the order they are played
    pub(crate) round: usize,
    pub(crate) label: String,
    pub(crate) division: Division,
    course: String,
    holes: Vec<CardHole>,
    players: Vec<CardPlayer>,
}

fn number(v: &Value) -> Option<i32> {
    v.as_i64()
        .and_then(|n| i32::try_from(n).ok())
        .or_else(|| v.as_str()?.trim().parse().ok())
}

fn text(v: &Value) -> Option<String> {
    let t = v.as_str()?.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

fn yes(v: &Value) -> bool {
    number(v) == Some(1) || v.as_bool() == Some(true)
}

impl CardPlayer {
    fn read(p: &Value, holes: &[CardHole]) -> Option<Self> {
        let mut scores: Vec<Option<u8>> = p["HoleScores"]
            .as_array()?
            .iter()
            .map(|s| number(s).and_then(|n| u8::try_from(n).ok()).filter(|n| *n > 0))
            .collect();
        scores.resize(holes.len(), None);
        // 888 and 999 stand for those who gave up or never came
        let round = number(&p["RoundScore"]);
        let out = round.is_some_and(|r| r >= 255);
        if out && scores.iter().all(Option::is_none) {
            return None;
        }
        let to_par = |key: &str| number(&p[key]).unwrap_or(0);
        let start = text(&p["TeeStart"])
            .and_then(|t| holes.iter().position(|h| h.label == t))
            .unwrap_or(0);
        Some(Self {
            id: number(&p["PDGANum"]).filter(|n| *n > 0),
            name: text(&p["Name"])?,
            country: text(&p["Nationality"]).or_else(|| text(&p["Country"])),
            rating: number(&p["Rating"]).filter(|r| *r > 0),
            before: if out {
                0
            } else {
                // "ToPar" is after all the rounds that have been played by now
                to_par("ParThruRound") - to_par("RoundtoPar")
            },
            scores,
            start,
            tee_time: text(&p["TeeTime"]),
            finished: yes(&p["Completed"]) && !out,
            out,
            place: number(&p["RunningPlace"]).filter(|r| *r > 0),
        })
    }
}

impl Card {
    /// From PDGA's answer about a round. What cannot be read is left out.
    pub(crate) fn read(data: &Value, division: Division) -> Self {
        let layout = &data["layouts"][0];
        let feet = layout["Units"] == "Feet";
        let list = data["holes"]
            .as_array()
            .filter(|h| !h.is_empty())
            .or_else(|| layout["Detail"].as_array());
        let holes: Vec<CardHole> = list
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, h)| CardHole {
                label: text(&h["Label"]).unwrap_or_else(|| (i + 1).to_string()),
                par: number(&h["Par"]).unwrap_or(3),
                length: number(&h["Length"]).filter(|l| *l > 0).map(|l| {
                    if feet {
                        (f64::from(l) * 0.3048).round() as i32
                    } else {
                        l
                    }
                }),
            })
            .collect();
        let course = [text(&layout["CourseName"]), text(&layout["Name"])];
        Self {
            round: 0,
            label: String::new(),
            division,
            course: course.into_iter().flatten().collect::<Vec<_>>().join(" · "),
            players: data["scores"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| CardPlayer::read(p, &holes))
                .collect(),
            holes,
        }
    }
}

pub(crate) async fn save(
    db: &impl ConnectionTrait,
    competition: i32,
    cards: impl Iterator<Item = &Card>,
) -> Result<()> {
    let now = Utc::now().fixed_offset();
    let rows: Vec<round_card::ActiveModel> = cards
        .filter(|c| !c.players.is_empty() && !c.holes.is_empty())
        .map(|c| round_card::ActiveModel {
            competition_id: Set(competition),
            round: Set(c.round as i32),
            division: Set(c.division.to_string()),
            card: Set(serde_json::to_string(c).unwrap_or_default()),
            updated_at: Set(now),
        })
        .collect();
    if rows.is_empty() {
        return Ok(());
    }
    round_card::Entity::insert_many(rows)
        .on_conflict(
            OnConflict::columns([
                round_card::Column::CompetitionId,
                round_card::Column::Round,
                round_card::Column::Division,
            ])
            .update_columns([round_card::Column::Card, round_card::Column::UpdatedAt])
            .to_owned(),
        )
        .exec_without_returning(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

#[derive(Serialize, JsonSchema, Debug)]
struct Owned {
    player: i32,
    users: Vec<Named>,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Board {
    name: String,
    /// The user has paused the results, and this is of a later week
    paused: bool,
    running: bool,
    /// By round and division
    cards: Vec<Card>,
    /// Those in the tournament, and who has them
    owned: Vec<Owned>,
    updated_at: Option<DateTime<FixedOffset>>,
}

async fn saved(db: &impl ConnectionTrait, competition: i32) -> Result<Vec<round_card::Model>> {
    round_card::Entity::find()
        .filter(round_card::Column::CompetitionId.eq(competition))
        .order_by_asc(round_card::Column::Round)
        .all(db)
        .await
        .map_err(db_error)
}

/// Those from before the holes were saved are fetched when somebody asks.
async fn fetch_old(db: &DatabaseConnection, id: i32) -> Result<()> {
    static TRIED: Mutex<BTreeMap<i32, Instant>> = Mutex::const_new(BTreeMap::new());
    // One at a time, and whoever waits finds it done
    let mut tried = TRIED.lock().await;
    if tried.get(&id).is_some_and(|at| at.elapsed() < RETRY) {
        return Ok(());
    }
    tried.insert(id, Instant::now());
    let wanted = divisions::of_competition(db, id, None).await?;
    let info = CompetitionInfo::from_web(id as u32, &wanted).await?;
    save(db, id, info.rounds.iter().flat_map(|r| &r.cards)).await
}

/// PDGA does not tell what those who gave up had before the round.
fn before_giving_up(cards: &mut [Card]) {
    for i in 0..cards.len() {
        let (earlier, rest) = cards.split_at_mut(i);
        let card = &mut rest[0];
        let last = earlier
            .iter()
            .rfind(|c| c.division == card.division && c.round < card.round);
        for p in card.players.iter_mut().filter(|p| p.out && p.id.is_some()) {
            let same = last.and_then(|c| Some((c, c.players.iter().find(|q| q.id == p.id)?)));
            if let Some((c, q)) = same {
                let holes = q.scores.iter().zip(&c.holes);
                let round: i32 = holes.filter_map(|(s, h)| Some(i32::from((*s)?) - h.par)).sum();
                p.before = q.before + round;
            }
        }
    }
}

/// Who has whom: those who gave points or were on the bench, or else as it is now.
async fn owned(db: &impl ConnectionTrait, tournament: i32, competition: i32) -> Result<Vec<Owned>> {
    let mut all: BTreeMap<i32, BTreeSet<i32>> = BTreeMap::new();
    for s in user_score::Entity::find()
        .filter(user_score::Column::FantasyTournamentId.eq(tournament))
        .filter(user_score::Column::CompetitionId.eq(competition))
        .all(db)
        .await
        .map_err(db_error)?
    {
        all.entry(s.pdga_number).or_default().insert(s.user);
    }
    if all.is_empty() {
        let holder = whole::holder(db, tournament).await?.id;
        for p in fantasy_pick::Entity::find()
            .filter(fantasy_pick::Column::FantasyTournamentId.eq(holder))
            .all(db)
            .await
            .map_err(db_error)?
        {
            all.entry(p.player).or_default().insert(p.user);
        }
    } else {
        for b in bench_score::Entity::find()
            .filter(bench_score::Column::FantasyTournamentId.eq(tournament))
            .filter(bench_score::Column::CompetitionId.eq(competition))
            .all(db)
            .await
            .map_err(db_error)?
        {
            all.entry(b.pdga_number).or_default().insert(b.user_id);
        }
    }
    let names: HashMap<i32, String> = user_names(db, all.values().flatten().copied())
        .await?
        .into_iter()
        .collect();
    Ok(all
        .into_iter()
        .map(|(player, users)| Owned {
            player,
            users: users
                .into_iter()
                .map(|id| Named {
                    id,
                    name: names.get(&id).cloned().unwrap_or_default(),
                })
                .collect(),
        })
        .collect())
}

pub async fn show(db: &DatabaseConnection, tournament: i32, id: i32) -> Result<Board> {
    let missing = || GenericError::Conflict("There is no such competition in the tournament");
    connection::Entity::find()
        .filter(connection::Column::FantasyTournamentId.eq(tournament))
        .filter(connection::Column::CompetitionId.eq(id))
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or_else(missing)?;
    let model = competition::Entity::find_by_id(id)
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or_else(missing)?;
    let mut board = Board {
        name: model.name.trim().to_owned(),
        paused: pause::is_hidden(id),
        running: model.status == CompetitionStatus::Running,
        cards: Vec::new(),
        owned: Vec::new(),
        updated_at: None,
    };
    if board.paused {
        return Ok(board);
    }
    let mut rows = saved(db, id).await?;
    if rows.is_empty() && model.status == CompetitionStatus::Finished && !placeholder::is_placeholder(id) {
        fetch_old(db, id).await?;
        rows = saved(db, id).await?;
    }
    let wanted = divisions::of_tournaments(db, vec![tournament]).await?;
    board.updated_at = rows.iter().map(|r| r.updated_at).max();
    board.cards = rows
        .iter()
        .filter_map(|r| serde_json::from_str::<Card>(&r.card).ok())
        .filter(|c| wanted.contains(&c.division))
        .collect();
    before_giving_up(&mut board.cards);
    board.owned = owned(db, tournament, id).await?;
    Ok(board)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_pdga_sends() {
        let data = serde_json::json!({
            "layouts": [{"Name": "Shorts", "CourseName": "Ace Park", "Units": "Feet"}],
            "holes": [{"Label": "1", "Par": 3, "Length": 279}, {"Label": "2A", "Par": "4", "Length": null}],
            "scores": [
                {"PDGANum": 10, "Name": "A B", "Country": "US", "Nationality": null, "Rating": 1012,
                 "RoundScore": 5, "RoundtoPar": -2, "ToPar": -9, "ParThruRound": -7, "Completed": 1, "TeeStart": "2A",
                 "TeeTime": "", "RunningPlace": 1, "HoleScores": ["2", "3"]},
                {"PDGANum": null, "Name": "C D", "RoundScore": 3, "RoundtoPar": 0, "ToPar": 0,
                 "Completed": 0, "HoleScores": ["3", ""]},
                {"PDGANum": 11, "Name": "E F", "RoundScore": 999, "HoleScores": ["4"]},
                {"PDGANum": 12, "Name": "G H", "RoundScore": 888, "HoleScores": []},
                {"nothing": true}
            ]
        });
        let card = Card::read(&data, Division::MPO);
        assert_eq!(card.course, "Ace Park · Shorts");
        assert_eq!((card.holes[0].length, card.holes[1].par), (Some(85), 4));
        let p = &card.players;
        assert_eq!(p.len(), 3);
        assert_eq!((p[0].before, p[0].start, p[0].finished), (-5, 1, true));
        assert_eq!((p[1].id, &p[1].scores), (None, &vec![Some(3), None]));
        assert!(p[2].out && !p[2].finished);
        let again: Card = serde_json::from_str(&serde_json::to_string(&card).unwrap()).unwrap();
        assert_eq!(again, card);

        // The one who gave up had played the first round
        let mut two = again.clone();
        two.round = 2;
        let mut one = again;
        one.round = 1;
        one.players[2].before = 0;
        one.players[2].scores = vec![Some(2), Some(3)];
        let mut cards = [one, two];
        before_giving_up(&mut cards);
        assert_eq!((cards[1].players[0].before, cards[1].players[2].before), (-5, -2));
    }
}
