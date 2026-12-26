//! The computer plays for its own participants, which an owner can add to a
//! tournament, and for those who have handed over to it for a while: it drafts,
//! chooses a captain, fills empty slots and plays the side games. Only its own
//! participants answer offers of trades, since players of others are not its to
//! give away.

use crate::admin::{begin, commit, db_error};
use crate::brain::{self, Candidate};
use crate::deals::{self, named, owner_of, picks_of, Named};
use crate::draft::{self, Action};
use crate::draft_rules::{Draft, DraftStatus};
use crate::dto::Division;
use crate::error::GenericError;
use crate::pool::PoolPlayer;
use crate::rules::{self, Rules};
use crate::sides::{self, Choice, Chosen, Game};
use crate::status::{everyone, members, missing};
use crate::{bids, lineup, parts, trades};
use chrono::{Days, NaiveDate, Utc};
use chrono_tz::Europe::Stockholm;
use entity::sea_orm_active_enums::{CompetitionStatus, FantasyTournamentInvitationStatus};
use entity::{autopilot, bid, fantasy_tournament, lineup_plan, side_entry, trade_offer, user};
use rand::Rng;
use rocket::error;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::OnConflict;
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, GenericError>;

const MOST: usize = 20;
/// So long before a competition it chooses in the side games.
const DAYS_BEFORE: u64 = 1;
/// Some are lost to others.
const BIDS_FOR_EACH: usize = 2;
const MOST_BIDS: usize = 24;

/// Both days are included.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq)]
pub struct Period {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

#[derive(Serialize, JsonSchema, Debug)]
struct Away {
    user: Named,
    period: Period,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Computers {
    /// The computer's own participants
    computers: Vec<Named>,
    /// Whether participants may hand over to the computer
    autopilot: bool,
    /// Those who have, now or later
    away: Vec<Away>,
}

impl Computers {
    pub(crate) fn ids(self) -> Vec<i32> {
        self.computers.into_iter().map(|c| c.id).collect()
    }
}

fn today() -> NaiveDate {
    Utc::now().with_timezone(&Stockholm).date_naive()
}

/// Everything here is about a main tournament and its parts together.
async fn main_of(db: &impl ConnectionTrait, id: i32) -> Result<fantasy_tournament::Model> {
    let t = rules::find(db, id).await?;
    match t.parent_id {
        Some(main) => rules::find(db, main).await,
        None => Ok(t),
    }
}

async fn own(db: &impl ConnectionTrait, main: i32) -> Result<Vec<user::Model>> {
    user::Entity::find()
        .filter(user::Column::Id.is_in(everyone(db, main).await?))
        .filter(user::Column::Computer.eq(true))
        .all(db)
        .await
        .map_err(db_error)
}

async fn periods(db: &impl ConnectionTrait, main: i32) -> Result<Vec<(i32, Period)>> {
    Ok(autopilot::Entity::find()
        .filter(autopilot::Column::FantasyTournamentId.eq(main))
        .filter(autopilot::Column::ToDay.gte(today()))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|a| {
            let period = Period {
                from: a.from_day,
                to: a.to_day,
            };
            (a.user_id, period)
        })
        .collect())
}

/// Those that the computer plays for now, and whether they are its own.
async fn played_for(db: &impl ConnectionTrait, id: i32) -> Result<HashMap<i32, bool>> {
    let main = main_of(db, id).await?;
    let mut all: HashMap<i32, bool> = own(db, main.id).await?.iter().map(|u| (u.id, true)).collect();
    if rules::of(&main).autopilot {
        for (user, period) in periods(db, main.id).await? {
            if period.from <= today() {
                all.entry(user).or_insert(false);
            }
        }
    }
    Ok(all)
}

pub async fn show(db: &impl ConnectionTrait, id: i32) -> Result<Computers> {
    let main = main_of(db, id).await?;
    let autopilot = rules::of(&main).autopilot;
    let away = if autopilot {
        periods(db, main.id).await?
    } else {
        Vec::new()
    };
    let names = deals::user_names(db, away.iter().map(|a| a.0)).await?;
    let mut computers: Vec<Named> = own(db, main.id)
        .await?
        .into_iter()
        .map(|u| Named {
            id: u.id,
            name: u.name,
        })
        .collect();
    computers.sort_by_key(|c| c.id);
    Ok(Computers {
        computers,
        autopilot,
        away: away
            .into_iter()
            .map(|(user, period)| Away {
                user: named(&names, user),
                period,
            })
            .collect(),
    })
}

/// None takes the control back.
pub async fn hand_over(db: &impl ConnectionTrait, id: i32, user: i32, period: Option<Period>) -> Result<()> {
    let main = main_of(db, id).await?;
    if !everyone(db, main.id).await?.contains(&user) {
        return Err(GenericError::NotPermitted(
            "You do not take part in the tournament",
        ));
    }
    let Some(period) = period else {
        autopilot::Entity::delete_by_id((main.id, user))
            .exec(db)
            .await
            .map_err(db_error)?;
        return Ok(());
    };
    if !rules::of(&main).autopilot {
        return Err(GenericError::Conflict(
            "The owner has not allowed the computer to play for participants",
        ));
    }
    if period.from > period.to || period.to < today() {
        return Err(GenericError::BadRequest(
            "The last day must be today or later, and not before the first",
        ));
    }
    if period.to > today() + Days::new(366) {
        return Err(GenericError::BadRequest("That is more than a year ahead"));
    }
    autopilot::Entity::insert(autopilot::ActiveModel {
        fantasy_tournament_id: Set(main.id),
        user_id: Set(user),
        from_day: Set(period.from),
        to_day: Set(period.to),
    })
    .on_conflict(
        OnConflict::columns([autopilot::Column::FantasyTournamentId, autopilot::Column::UserId])
            .update_columns([autopilot::Column::FromDay, autopilot::Column::ToDay])
            .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    Ok(())
}

pub async fn add(db: &DatabaseConnection, id: i32, count: usize) -> Result<()> {
    let txn = begin(db).await?;
    parts::require_main(&txn, id).await?;
    draft::require_none(&txn, id).await?;
    if count == 0 || own(&txn, id).await?.len() + count > MOST {
        return Err(GenericError::BadRequest(
            "A tournament can have at most 20 computer players",
        ));
    }
    // Names are unique on the whole site
    let taken: HashSet<String> = user::Entity::find()
        .filter(user::Column::Name.starts_with("Computer "))
        .all(&txn)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|u| u.name)
        .collect();
    let free = (1..)
        .map(|n| format!("Computer {n}"))
        .filter(|n| !taken.contains(n));
    for name in free.take(count) {
        let new = user::ActiveModel {
            id: NotSet,
            name: Set(name),
            admin: Set(false),
            computer: Set(true),
            ..Default::default()
        }
        .insert(&txn)
        .await
        .map_err(db_error)?;
        entity::user_in_fantasy_tournament::ActiveModel {
            id: NotSet,
            user_id: Set(new.id),
            fantasy_tournament_id: Set(id),
            invitation_status: Set(FantasyTournamentInvitationStatus::Accepted),
        }
        .insert(&txn)
        .await
        .map_err(db_error)?;
    }
    parts::sync(&txn, id).await?;
    commit(txn).await
}

pub async fn remove(db: &DatabaseConnection, id: i32, computer: i32) -> Result<()> {
    parts::require_main(db, id).await?;
    draft::require_none(db, id).await?;
    if !own(db, id).await?.iter().any(|u| u.id == computer) {
        return Err(GenericError::BadRequest("That is not a computer player here"));
    }
    // It takes part in nothing else. Nobody has 0 as their number.
    crate::admin::delete_user(db, 0, computer).await
}

pub(crate) async fn is_one(db: &impl ConnectionTrait, user: i32) -> Result<bool> {
    let user = user::Entity::find_by_id(user).one(db).await.map_err(db_error)?;
    Ok(user.is_some_and(|u| u.computer))
}

pub(crate) fn candidates(players: &[PoolPlayer]) -> Vec<Candidate> {
    players
        .iter()
        .map(|p| Candidate {
            player: p.pdga_number,
            division: p.division,
            plays: p.plays,
        })
        .collect()
}

/// Called every second: picks and bids where it is the computer's turn. It thinks
/// for a while first, so that the others can follow.
pub(crate) async fn go_on(db: &DatabaseConnection) -> Result<()> {
    let going_on = entity::draft::Entity::find()
        .filter(entity::draft::Column::InProgress.eq(true))
        .all(db)
        .await
        .map_err(db_error)?;
    for row in going_on {
        let Ok(d) = serde_json::from_str::<Draft>(&row.state) else {
            continue;
        };
        if d.status != DraftStatus::Running || !rand::thread_rng().gen_bool(0.4) {
            continue;
        }
        let id = row.fantasy_tournament_id;
        let users: Vec<i32> = played_for(db, id).await?.into_keys().collect();
        let can = match d.on_clock() {
            Some(user) => users.contains(&user),
            None => users.iter().any(|u| d.can_outbid(*u)),
        };
        if can {
            if let Err(e) = draft::act(db, id, Action::Computer { users }).await {
                error!("The computer could not go on with the draft in tournament {id}: {e:?}");
            }
        }
    }
    Ok(())
}

/// How good each player is, among those who are likely to be in a competition: a
/// share of what the best one gives.
fn values(players: &[PoolPlayer]) -> HashMap<(i32, Division), f32> {
    let mut better: HashMap<Division, f32> = HashMap::new();
    players
        .iter()
        .map(|p| {
            let better = better.entry(p.division).or_default();
            let value = p.plays / (1.0 + *better / 6.0);
            *better += p.plays;
            ((p.pdga_number, p.division), value)
        })
        .collect()
}

/// Called every minute.
pub(crate) async fn look_at(db: &DatabaseConnection, t: &fantasy_tournament::Model) -> Result<()> {
    let mut users = played_for(db, t.id).await?;
    if users.is_empty() || draft::require_none(db, t.id).await.is_err() {
        return Ok(());
    }
    let everyone: HashSet<i32> = everyone(db, t.id).await?.into_iter().collect();
    users.retain(|u, _| everyone.contains(u));
    let rules = rules::of(t);
    let pool = draft::players(db, t.id).await?;
    let mut sorted: Vec<(i32, bool)> = users.into_iter().collect();
    sorted.sort_unstable();
    for (user, own) in &sorted {
        play_sides(db, t.id, &rules, *user, &pool).await?;
        if !members(db, t.id).await?.contains(user) {
            continue;
        }
        captain(db, t.id, &rules, *user, *own, &pool).await?;
        if !crate::whole::is_elsewhere(db, t.id).await? {
            fill(db, t, &rules, *user, &pool).await?;
            if *own && rules.trades {
                answer(db, t.id, *user, &pool).await?;
            }
        }
    }
    Ok(())
}

async fn captain(
    db: &DatabaseConnection,
    id: i32,
    rules: &Rules,
    user: i32,
    own: bool,
    pool: &[PoolPlayer],
) -> Result<()> {
    let Some(next) = sides::open(db, id).await?.into_iter().next() else {
        return Ok(());
    };
    let on = crate::get_competitions_in_fantasy_tournament(db, id, false)
        .await?
        .iter()
        .any(|c| c.status == CompetitionStatus::Running);
    if rules.captain.is_none() || on {
        return Ok(());
    }
    let playing = values(&sides::who_plays(db, next.id, pool).await?);
    let worth = |p: &entity::fantasy_pick::Model| {
        let division: Division = p.division.clone().into();
        playing.get(&(p.player, division)).copied().unwrap_or(0.0)
    };
    let picks = picks_of(db, id, user).await?;
    let Some(best) = picks.iter().max_by(|a, b| worth(a).total_cmp(&worth(b))) else {
        return Ok(());
    };
    let plan = lineup_plan::Entity::find_by_id((id, user))
        .one(db)
        .await
        .map_err(db_error)?;
    let now = plan.and_then(|p| p.captain);
    // The one that somebody has chosen stays, as long as that player plays
    let good = picks
        .iter()
        .any(|p| Some(p.player) == now && (!own && worth(p) > 0.0));
    if good || now == Some(best.player) || worth(best) <= 0.0 {
        return Ok(());
    }
    let joker = lineup::planned(db, id, user).await?;
    let captain = Some(best.player);
    lineup::choose(db, id, user, lineup::Choice { captain, joker }).await
}

/// The best free player that there is room for. `bid_on` are those it bids for
/// already: for each empty slot there is room for two of them.
async fn best_free(
    db: &impl ConnectionTrait,
    t: &fantasy_tournament::Model,
    user: i32,
    pool: &[PoolPlayer],
    bid_on: &[(i32, Division)],
) -> Result<Option<(i32, Division, f32)>> {
    let empty = missing(db, t, user).await?;
    let own = picks_of(db, t.id, user).await?;
    let divisions = crate::divisions::of_tournaments(db, vec![t.id]).await?;
    let bids_in = |d: Option<Division>| bid_on.iter().filter(|b| d.map_or(true, |d| d == b.1)).count();
    let has = |d: Division| {
        let picks = own.iter().filter(|p| Division::from(p.division.clone()) == d);
        picks.count() + bids_in(Some(d))
    };
    let room = |d: Division| {
        empty.iter().any(|m| {
            let bids = bids_in(m.division);
            m.division.map_or(true, |m| m == d) && (bids == 0 || bids < BIDS_FOR_EACH * m.empty as usize)
        })
    };
    let fewest = divisions.iter().map(|d| has(*d)).min().unwrap_or(0);
    let mut all: Vec<_> = values(pool)
        .into_iter()
        .filter(|((p, d), _)| divisions.contains(d) && room(*d) && !bid_on.iter().any(|b| b.0 == *p))
        .map(|((p, d), v)| (p, d, v * 0.5_f32.powi((has(d) - fewest) as i32), v))
        .collect();
    all.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
    for (player, division, _, value) in all {
        if owner_of(db, t.id, player).await?.is_none() {
            return Ok(Some((player, division, value)));
        }
    }
    Ok(None)
}

/// A share of the money for each empty slot, but never most of it. `luck` is
/// around 1, so that not all computers bid the same.
fn amount(left: i32, empty: i32, value: f32, luck: f32) -> i32 {
    let left = left.max(0) as f32;
    let share = left * 0.9 / empty.max(1) as f32;
    (share * value * luck).min(left * 0.35) as i32
}

/// Empty slots, as others could fill them now: by a trading window or by bids.
async fn fill(
    db: &DatabaseConnection,
    t: &fantasy_tournament::Model,
    rules: &Rules,
    user: i32,
    pool: &[PoolPlayer],
) -> Result<()> {
    if missing(db, t, user).await?.is_empty() || deals::require_quiet(db, t.id).await.is_err() {
        return Ok(());
    }
    // Before that there may be a draft, which needs empty rosters
    let begun = crate::whole::competitions(db, t.id)
        .await?
        .iter()
        .any(|c| c.status != CompetitionStatus::NotStarted);
    if !begun && !draft::is_done(db, t.id).await? {
        return Ok(());
    }
    let Some(bidding) = &rules.bids else {
        let may = crate::exchange_windows::see_which_users_can_exchange(db, t).await?;
        if !may.iter().any(|u| u.user.id == user) {
            return Ok(());
        }
        if let Some((player, ..)) = best_free(db, t, user, pool, &[]).await? {
            let txn = begin(db).await?;
            deals::give(&txn, t, user, player, None).await?;
            commit(txn).await?;
        }
        return Ok(());
    };
    let open = bid::Entity::find()
        .filter(bid::Column::FantasyTournamentId.eq(t.id))
        .filter(bid::Column::UserId.eq(user))
        .filter(bid::Column::Status.eq("open"))
        .all(db)
        .await
        .map_err(db_error)?;
    let division = |player: i32| pool.iter().find(|p| p.pdga_number == player).map(|p| p.division);
    let mut bid_on: Vec<(i32, Division)> = open
        .iter()
        .filter_map(|b| Some((b.pdga_number, division(b.pdga_number)?)))
        .collect();
    let empty: i32 = missing(db, t, user).await?.iter().map(|m| m.empty).sum();
    let left = bids::left(db, t.id, bidding, user).await?;
    while bid_on.len() < MOST_BIDS {
        let Some((player, division, value)) = best_free(db, t, user, pool, &bid_on).await? else {
            break;
        };
        let luck = rand::thread_rng().gen_range(0.7..1.3);
        let new = bids::NewBid {
            pdga_number: player,
            amount: amount(left, empty, value, luck),
            drops: None,
        };
        bids::place(db, t.id, user, new).await?;
        bid_on.push((player, division));
    }
    Ok(())
}

/// Accepts what is at least as good as what it gives away.
async fn answer(db: &DatabaseConnection, id: i32, user: i32, pool: &[PoolPlayer]) -> Result<()> {
    let offers = trade_offer::Entity::find()
        .filter(trade_offer::Column::FantasyTournamentId.eq(id))
        .filter(trade_offer::Column::ToUser.eq(user))
        .filter(trade_offer::Column::Status.eq("open"))
        .all(db)
        .await
        .map_err(db_error)?;
    if offers.is_empty() || deals::require_quiet(db, id).await.is_err() {
        return Ok(());
    }
    let values = values(pool);
    let worth = |json: &str| -> f32 {
        let players: Vec<i32> = serde_json::from_str(json).unwrap_or_default();
        let one = |p: &i32| {
            let all = values.iter().filter(|((n, _), _)| n == p).map(|(_, v)| *v);
            all.fold(0.0, f32::max)
        };
        players.iter().map(one).sum()
    };
    for offer in offers {
        let good = worth(&offer.gives) >= worth(&offer.wants);
        if let Err(e) = trades::answer(db, id, user, offer.id, good).await {
            // The players may have moved since
            if good {
                trades::answer(db, id, user, offer.id, false).await?;
            } else {
                return Err(e);
            }
        }
    }
    Ok(())
}

async fn play_sides(
    db: &DatabaseConnection,
    id: i32,
    rules: &Rules,
    user: i32,
    pool: &[PoolPlayer],
) -> Result<()> {
    let games: Vec<Game> = Game::ALL.into_iter().filter(|g| g.is_on(rules)).collect();
    if games.is_empty() {
        return Ok(());
    }
    let soon = today() + Days::new(DAYS_BEFORE);
    let made = side_entry::Entity::find()
        .filter(side_entry::Column::FantasyTournamentId.eq(id))
        .filter(side_entry::Column::UserId.eq(user))
        .all(db)
        .await
        .map_err(db_error)?;
    for c in sides::open(db, id)
        .await?
        .into_iter()
        .filter(|c| c.start_date <= soon)
    {
        for &game in &games {
            if made
                .iter()
                .any(|e| e.competition_id == c.id && e.game == game.name())
            {
                continue;
            }
            let playing = sides::who_plays(db, c.id, pool).await?;
            let Some(choice) = side_choice(db, id, c.id, rules, game, &playing, pool, user).await? else {
                continue;
            };
            sides::choose(db, id, c.id, user, game, choice).await?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn side_choice(
    db: &DatabaseConnection,
    id: i32,
    competition: i32,
    rules: &Rules,
    game: Game,
    playing: &[PoolPlayer],
    pool: &[PoolPlayer],
    user: i32,
) -> Result<Option<Choice>> {
    let chosen = |p: &PoolPlayer| Chosen {
        player: p.pdga_number,
        division: p.division,
    };
    let near = |from: usize| rand::thread_rng().gen_range(0..from.clamp(1, 4));
    let players = match game {
        Game::OneAndDone => {
            let used = sides::used(db, id, user).await?;
            let left: Vec<_> = playing
                .iter()
                .filter(|p| !used.contains(&p.pdga_number))
                .collect();
            left.get(near(left.len()))
                .map(|p| chosen(p))
                .into_iter()
                .collect()
        }
        Game::Tips => {
            let mut winners = Vec::new();
            for d in crate::divisions::of_tournaments(db, vec![id]).await? {
                let of: Vec<_> = playing.iter().filter(|p| p.division == d).collect();
                winners.extend(of.get(near(of.len())).map(|p| chosen(p)));
            }
            winners
        }
        Game::Groups => match &rules.groups {
            Some(g) => sides::groups_of(db, competition, pool, g)
                .await?
                .iter()
                .filter_map(|g| g.get(near(g.len())).copied())
                .collect(),
            None => Vec::new(),
        },
    };
    Ok((!players.is_empty()).then(|| Choice {
        players,
        score: (game == Game::Tips).then(|| rand::thread_rng().gen_range(-36..=-18)),
    }))
}

/// In a draft: for one on the clock, or with a bid. False when nobody wants to.
pub(crate) fn decide(d: &mut Draft, users: &[i32], wishes: &[i32], pool: &[Candidate]) -> Result<bool> {
    let mut rng = rand::thread_rng();
    if d.lot.is_some() {
        return Ok(brain::bid(d, users, pool, &mut rng));
    }
    let Some(user) = d.on_clock().filter(|u| users.contains(u)) else {
        return Ok(false);
    };
    // Their own list goes first
    let wished: Vec<(i32, Division)> = pool
        .iter()
        .filter(|c| wishes.contains(&c.player))
        .map(|c| (c.player, c.division))
        .collect();
    let picks = d.picks.len();
    if !wished.is_empty() {
        let mut with_wishes = d.clone();
        with_wishes.time_up(wishes, &wished)?;
        let done = with_wishes.picks.len() > picks || with_wishes.lot.is_some();
        if done {
            *d = with_wishes;
            return Ok(true);
        }
    }
    brain::choose(d, user, pool, &mut rng);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_bids() {
        assert_eq!(amount(100, 1, 1.0, 1.0), 35);
        assert_eq!(amount(100, 9, 1.0, 1.0), 10);
        assert_eq!(amount(100, 9, 0.5, 1.0), 5);
        assert_eq!(amount(0, 2, 1.0, 1.3), 0);
        // What was won for too much never makes it negative
        assert_eq!(amount(-5, 2, 1.0, 1.3), 0);
    }

    #[test]
    fn what_players_are_worth() {
        let one = |pdga_number, plays, division| PoolPlayer {
            pdga_number,
            name: String::new(),
            division,
            rating: None,
            starts: 0,
            plays,
            registered: 0,
            lists: 0,
            country: None,
            places: Default::default(),
        };
        let v = values(&[
            one(1, 0.0, Division::MPO),
            one(2, 1.0, Division::MPO),
            one(3, 1.0, Division::MPO),
            one(4, 1.0, Division::FPO),
        ]);
        assert_eq!(v[&(1, Division::MPO)], 0.0);
        // Whoever does not play is in nobody's way
        assert_eq!(v[&(2, Division::MPO)], 1.0);
        assert!(v[&(3, Division::MPO)] < 1.0);
        assert_eq!(v[&(4, Division::FPO)], 1.0);
    }
}
