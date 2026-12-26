//! Drafts: the participants of a tournament share out the players between them.
//! The rules are in `draft_rules`; here they are stored and the time is kept.

use crate::admin::{begin, commit, db_error};
use crate::computer;
use crate::draft_notes::{self, Note};
use crate::draft_plan::{self, Plan};
use crate::draft_rules::{enough, Draft, DraftSettings, DraftStatus, Made, OrderBy, Roster};
use crate::dto::Division;
use crate::error::GenericError;
use crate::get_user_participants_in_tournament;
use crate::keepers;
use crate::notify::{tell, News};
use crate::parts;
use crate::status::{full_name, members};
use crate::{player_places, pool, registration, whole};
use chrono::{Duration, Utc};
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::{
    draft, draft_wish, fantasy_pick, fantasy_tournament, fantasy_tournament_division, past_season, player,
    user,
};
use log::error;
use rand::seq::SliceRandom;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::OnConflict;
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder,
    QuerySelect,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

type Result<T> = std::result::Result<T, GenericError>;

/// With this long to think, people are not expected to sit and watch.
const SLOW: i64 = 30 * 60;
const MAX_WISHES: usize = 500;

fn broken(e: serde_json::Error) -> GenericError {
    error!("Unreadable draft: {e}");
    GenericError::UnknownError("The draft could not be read")
}

pub(crate) async fn tournament(db: &impl ConnectionTrait, id: i32) -> Result<fantasy_tournament::Model> {
    fantasy_tournament::Entity::find_by_id(id)
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::NotFound("No such tournament"))
}

async fn divisions(db: &impl ConnectionTrait, id: i32) -> Result<Vec<Division>> {
    Ok(fantasy_tournament_division::Entity::find()
        .filter(fantasy_tournament_division::Column::FantasyTournamentId.eq(id))
        .order_by_asc(fantasy_tournament_division::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|d| d.division.into())
        .collect())
}

/// Also those of the sub-tournaments when the roster is for them too.
async fn roster_divisions(db: &impl ConnectionTrait, t: &fantasy_tournament::Model) -> Result<Vec<Division>> {
    if t.whole_roster {
        crate::divisions::of_tournaments(db, whole::ids(db, t.id).await?).await
    } else {
        divisions(db, t.id).await
    }
}

/// What the rest of the app shows about a draft that is going on.
#[derive(Serialize, JsonSchema, Debug)]
pub struct DraftNow {
    /// Where the draft is: a sub-tournament can be in its main tournament's
    pub tournament_id: i32,
    pub paused: bool,
    pub my_turn: bool,
}

pub(crate) async fn now(db: &impl ConnectionTrait, id: i32, user: i32) -> Result<Option<DraftNow>> {
    going_on(db, id)
        .await?
        .map(|r| {
            let d: Draft = serde_json::from_str(&r.state).map_err(broken)?;
            Ok(DraftNow {
                tournament_id: r.fantasy_tournament_id,
                paused: d.status == DraftStatus::Paused,
                my_turn: d.status == DraftStatus::Running && d.on_clock() == Some(user),
            })
        })
        .transpose()
}

/// The draft that fills the rosters of this tournament now: its own, or that of
/// its main tournament.
async fn going_on(db: &impl ConnectionTrait, id: i32) -> Result<Option<draft::Model>> {
    let running = |id| {
        draft::Entity::find_by_id(id)
            .filter(draft::Column::InProgress.eq(true))
            .one(db)
    };
    if let Some(own) = running(id).await.map_err(db_error)? {
        return Ok(Some(own));
    }
    let Some(main) = tournament(db, id).await?.parent_id else {
        return Ok(None);
    };
    let Some(row) = running(main).await.map_err(db_error)? else {
        return Ok(None);
    };
    if whole::is_elsewhere(db, id).await? {
        return Ok(Some(row));
    }
    let d: Draft = serde_json::from_str(&row.state).map_err(broken)?;
    Ok(d.subs.iter().any(|r| r.tournament == id).then_some(row))
}

/// Whether the rosters of this tournament have been filled in a draft: its own,
/// or its main tournament's.
pub(crate) async fn is_done(db: &impl ConnectionTrait, id: i32) -> Result<bool> {
    let id = whole::holder(db, id).await?.id;
    let main = tournament(db, id).await?.parent_id;
    // A draft of an earlier season does not count
    let since = past_season::Entity::find()
        .filter(past_season::Column::FantasyTournamentId.eq(id))
        .order_by_desc(past_season::Column::Id)
        .one(db)
        .await
        .map_err(db_error)?
        .map(|s| s.ended_at);
    for in_tournament in std::iter::once(id).chain(main) {
        let row = draft::Entity::find_by_id(in_tournament)
            .one(db)
            .await
            .map_err(db_error)?;
        let Some(row) = row else { continue };
        let d: Draft = serde_json::from_str(&row.state).map_err(broken)?;
        let filled = in_tournament == id || d.subs.iter().any(|r| r.tournament == id);
        let this_season = since.map_or(true, |s| d.started >= s.timestamp());
        if filled && this_season && d.status == DraftStatus::Done {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A sub-tournament must not disappear from its main tournament's draft.
pub(crate) async fn require_not_in_main(db: &impl ConnectionTrait, id: i32) -> Result<()> {
    if going_on(db, id)
        .await?
        .is_some_and(|r| r.fantasy_tournament_id != id)
    {
        return Err(GenericError::Conflict(
            "The draft of the main tournament is going on. Wait until it is over, or cancel it",
        ));
    }
    Ok(())
}

/// Picks can only be made in the draft while it is going on.
pub async fn require_none(db: &impl ConnectionTrait, id: i32) -> Result<()> {
    if going_on(db, id).await?.is_some() {
        return Err(GenericError::Conflict("Not while the draft is going on"));
    }
    Ok(())
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct StartDraft {
    #[serde(flatten)]
    pub(crate) settings: DraftSettings,
    /// Needed when there are picks already
    #[serde(default)]
    remove_picks: bool,
}

/// The rosters that are filled: the tournament's own, and those of the
/// sub-tournaments that take part.
async fn rosters(
    txn: &impl ConnectionTrait,
    t: &fantasy_tournament::Model,
    settings: &DraftSettings,
) -> Result<(Roster, Vec<Roster>)> {
    let id = t.id;
    whole::require_own(txn, id).await?;
    let mut subs = Vec::new();
    // With one roster for all, the sub-tournaments have none of their own
    if settings.all_rosters && !t.whole_roster {
        for sub in parts::subs_of(txn, id).await? {
            require_none(txn, sub.id).await?;
            subs.push(Roster {
                tournament: sub.id,
                slots: sub.max_picks_per_user,
                shared: sub.shared_slots,
                divisions: divisions(txn, sub.id).await?,
            });
        }
        if subs.is_empty() {
            return Err(GenericError::BadRequest("There are no sub-tournaments"));
        }
    }
    let main = Roster {
        tournament: id,
        slots: t.max_picks_per_user,
        shared: t.shared_slots,
        divisions: roster_divisions(txn, t).await?,
    };
    let size = std::iter::once(&main).chain(&subs).map(Roster::size).sum();
    settings.check(size)?;
    Ok((main, subs))
}

/// Whether a draft with these settings would make sense, whoever takes part.
pub(crate) async fn check(db: &impl ConnectionTrait, id: i32, settings: &DraftSettings) -> Result<()> {
    rosters(db, &tournament(db, id).await?, settings).await?;
    Ok(())
}

pub async fn start(db: &DatabaseConnection, id: i32, new: StartDraft) -> Result<()> {
    start_with(db, id, new, false).await
}

/// People may have joined or left since the owner chose the order.
pub(crate) async fn start_planned(db: &DatabaseConnection, id: i32, new: StartDraft) -> Result<()> {
    start_with(db, id, new, true).await
}

async fn start_with(db: &DatabaseConnection, id: i32, new: StartDraft, planned: bool) -> Result<()> {
    let StartDraft {
        mut settings,
        remove_picks,
    } = new;
    let txn = begin(db).await?;
    require_none(&txn, id).await?;
    let t = tournament(&txn, id).await?;
    settings.all_rosters &= !t.whole_roster;
    let (main, subs) = rosters(&txn, &t, &settings).await?;
    let rosters: Vec<&Roster> = std::iter::once(&main).chain(&subs).collect();
    let tournaments: Vec<i32> = rosters.iter().map(|r| r.tournament).collect();
    for &tournament in &tournaments {
        let running = whole::competitions(&txn, tournament)
            .await?
            .iter()
            .any(|c| c.status == CompetitionStatus::Running);
        if running {
            return Err(GenericError::Conflict(
                "A competition is being played. Start the draft when it is over",
            ));
        }
    }

    let mut order = get_user_participants_in_tournament(&txn, id).await?;
    if order.len() < 2 {
        return Err(GenericError::BadRequest(
            "A draft needs at least two participants",
        ));
    }
    // Also those with equal scores are drawn
    order.shuffle(&mut rand::thread_rng());
    if settings.order_by == OrderBy::WorstFirst {
        order.sort_by_key(|p| p.score);
    }
    let mut order: Vec<i32> = order.into_iter().map(|p| p.user.id).collect();
    if settings.order_by == OrderBy::Manual {
        if planned {
            settings.order.retain(|u| order.contains(u));
            let new: Vec<i32> = order
                .iter()
                .copied()
                .filter(|u| !settings.order.contains(u))
                .collect();
            settings.order.extend(new);
        }
        let (mut given, mut all) = (settings.order.clone(), order.clone());
        given.sort_unstable();
        all.sort_unstable();
        if given != all {
            return Err(GenericError::BadRequest(
                "The order must have every participant once. Reload the page if someone has joined",
            ));
        }
        order.clone_from(&settings.order);
    }

    let pool = pool::all(&txn).await?;
    // Somebody who is in two divisions can only be picked once
    let count = |divisions: &[Division]| {
        let within = pool.iter().filter(|p| divisions.contains(&p.division));
        within.map(|p| p.pdga_number).collect::<HashSet<_>>().len()
    };
    if !enough(&rosters, order.len(), settings.share_players, count) {
        return Err(GenericError::Conflict(
            "There are not enough players to pick from. Add players from an event first",
        ));
    }

    let keeps = keepers::for_draft(&txn, id).await?;
    let picks = fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.is_in(tournaments.clone()))
        .filter(fantasy_pick::Column::Player.is_not_in(keeps.iter().map(|k| k.player)));
    if picks.count(&txn).await.map_err(db_error)? > 0 {
        if !remove_picks {
            return Err(GenericError::Conflict(
                "There are picks already. They have to be removed for a draft",
            ));
        }
    }
    fantasy_pick::Entity::delete_many()
        .filter(fantasy_pick::Column::FantasyTournamentId.is_in(tournaments))
        .exec(&txn)
        .await
        .map_err(db_error)?;

    let started = Utc::now().timestamp();
    let mut d = Draft::new(settings, order, main, subs, started, &mut rand::thread_rng());
    if !keeps.is_empty() {
        d.keep(&keeps);
        for made in &d.picks {
            insert_pick(&txn, &t, made).await?;
        }
    }
    save(&txn, id, &d, d.time()).await?;
    draft_plan::forget(&txn, id).await?;
    let name = full_name(&txn, &t).await?;
    for &user in &d.order {
        let news = News {
            key: format!("draft:{id}:{started}"),
            title: format!("The draft has started in {name}"),
            body: "Open the draft to pick your players. A player is picked for those who run out of time."
                .into(),
        };
        let news = if d.time().is_none() {
            News {
                body: "Open the draft to pick your players.".into(),
                ..news
            }
        } else {
            news
        };
        tell(&txn, user, id, news, wants_mail(&txn, user).await?).await?;
    }
    tell_turn(&txn, &t, &d).await?;
    commit(txn).await
}

pub(crate) async fn wants_mail(db: &impl ConnectionTrait, user: i32) -> Result<bool> {
    let user = user::Entity::find_by_id(user).one(db).await.map_err(db_error)?;
    Ok(user.is_some_and(|u| u.email_draft))
}

/// Only in slow drafts; in a fast one the page says it.
async fn tell_turn(db: &impl ConnectionTrait, t: &fantasy_tournament::Model, d: &Draft) -> Result<()> {
    let slow = d.settings.seconds.map_or(true, |s| s >= SLOW);
    let (Some(user), true, true) = (d.on_clock(), slow, d.status == DraftStatus::Running) else {
        return Ok(());
    };
    let name = full_name(db, t).await?;
    let news = News {
        key: format!("turn:{}:{}:{}", t.id, d.started, d.picks.len()),
        title: format!("It is your turn in the draft of {name}"),
        body: if d.is_auction() {
            "Put up a player for the others to bid on.".into()
        } else {
            "Pick a player.".into()
        },
    };
    tell(db, user, t.id, news, wants_mail(db, user).await?).await
}

async fn tell_outbid(
    db: &impl ConnectionTrait,
    t: &fantasy_tournament::Model,
    d: &Draft,
    user: i32,
) -> Result<()> {
    let (Some(lot), true) = (&d.lot, d.settings.bid_seconds >= SLOW) else {
        return Ok(());
    };
    let name = full_name(db, t).await?;
    let news = News {
        key: format!("outbid:{}:{}:{}:{}", t.id, d.started, lot.player, lot.bid),
        title: format!("You have been outbid in the draft of {name}"),
        body: format!("The highest bid is now {}.", lot.bid),
    };
    tell(db, user, t.id, news, wants_mail(db, user).await?).await
}

/// `seconds` is how long there is from now on.
async fn save(db: &impl ConnectionTrait, id: i32, d: &Draft, seconds: Option<i64>) -> Result<()> {
    let running = d.status == DraftStatus::Running;
    let deadline = seconds
        .filter(|_| running)
        .map(|s| (Utc::now() + Duration::seconds(s)).fixed_offset());
    draft::Entity::insert(draft::ActiveModel {
        fantasy_tournament_id: Set(id),
        state: Set(serde_json::to_string(d).map_err(broken)?),
        in_progress: Set(d.status != DraftStatus::Done),
        deadline: Set(deadline),
    })
    .on_conflict(
        OnConflict::column(draft::Column::FantasyTournamentId)
            .update_columns([
                draft::Column::State,
                draft::Column::InProgress,
                draft::Column::Deadline,
            ])
            .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    Ok(())
}

pub enum Action {
    /// Pick a player, or put them up with a first bid
    Choose {
        user: i32,
        player: i32,
        /// For someone who plays in several of them
        division: Option<Division>,
        /// Its place in `Draft::subs`, from 1; 0 for the tournament itself
        roster: usize,
        bid: i32,
    },
    Bid {
        user: i32,
        player: i32,
        amount: i32,
    },
    Pause,
    Resume,
    Undo,
    /// Do not wait for the one on the clock
    Hurry,
    /// It plays for these
    Computer {
        users: Vec<i32>,
    },
    /// The clock says so, unless someone was just in time
    TimeUp,
}

/// Everything that happens goes through here, one at a time.
pub async fn act(db: &DatabaseConnection, id: i32, action: Action) -> Result<()> {
    let txn = begin(db).await?;
    let row = draft::Entity::find_by_id(id)
        .lock_exclusive()
        .one(&txn)
        .await
        .map_err(db_error)?
        .filter(|r| r.in_progress)
        .ok_or(GenericError::Conflict("No draft is going on"))?;
    let mut d: Draft = serde_json::from_str(&row.state).map_err(broken)?;
    let t = tournament(&txn, id).await?;
    let members = members(&txn, id).await?;
    let gone = d.order.iter().copied().filter(|u| !members.contains(u)).collect();
    let passed = d.without(gone);

    let now = Utc::now();
    let left = row
        .deadline
        .map(|at| (at.with_timezone(&Utc) - now).num_seconds().max(1));
    let before = d.picks.clone();
    let outbid = d.lot.as_ref().map(|l| l.bidder);
    let mut seconds = None;
    match action {
        Action::Choose {
            user,
            player,
            division,
            roster,
            bid,
        } => {
            let pool = pool::all(&txn).await?;
            let can_be: Vec<Division> = pool
                .iter()
                .filter(|p| p.pdga_number == player && division.map_or(true, |d| d == p.division))
                .map(|p| p.division)
                .filter(|p| d.has_division(*p))
                .collect();
            let division = can_be
                .iter()
                .find(|p| d.free(user, roster, **p) > 0)
                .or(can_be.first())
                .copied()
                .ok_or(GenericError::BadRequest("That player cannot be picked here"))?;
            d.choose(user, player, roster, division, bid)?;
        }
        Action::Bid { user, player, amount } => d.bid(user, player, amount)?,
        Action::Pause => {
            if d.status != DraftStatus::Running {
                return Err(GenericError::Conflict("The draft is not running"));
            }
            d.status = DraftStatus::Paused;
            d.seconds_left = left;
        }
        Action::Resume => {
            if d.status != DraftStatus::Paused {
                return Err(GenericError::Conflict("The draft is not paused"));
            }
            d.status = DraftStatus::Running;
            seconds = d.seconds_left.take();
        }
        Action::Undo => {
            d.undo()?;
            d.seconds_left = None;
        }
        Action::Computer { ref users } => {
            let players = computer::candidates(&players(&txn, id).await?);
            let wishes = match d.on_clock() {
                Some(user) => wishes(&txn, id, user).await?,
                None => Vec::new(),
            };
            if !computer::decide(&mut d, users, &wishes, &players)? {
                // The clock goes on
                return Ok(());
            }
        }
        // The time was for someone who has left
        Action::Hurry | Action::TimeUp if passed => {}
        Action::Hurry | Action::TimeUp => {
            let early = row.deadline.map_or(true, |at| at.with_timezone(&Utc) > now);
            if matches!(action, Action::TimeUp) && early {
                return Ok(());
            }
            let pool: Vec<_> = pool::all(&txn)
                .await?
                .into_iter()
                .map(|p| (p.pdga_number, p.division))
                .collect();
            let wishes = match d.on_clock() {
                Some(user) => wishes(&txn, id, user).await?,
                None => Vec::new(),
            };
            d.time_up(&wishes, &pool)?;
        }
    }

    let mut rosters = vec![t.clone()];
    for sub in &d.subs {
        rosters.push(tournament(&txn, sub.tournament).await?);
    }
    for old in before.iter().filter(|p| !d.picks.contains(p)) {
        fantasy_pick::Entity::delete_many()
            .filter(fantasy_pick::Column::FantasyTournamentId.eq(rosters[old.roster].id))
            .filter(fantasy_pick::Column::Player.eq(old.player))
            .exec(&txn)
            .await
            .map_err(db_error)?;
    }
    for new in d.picks.iter().filter(|p| !before.contains(p)) {
        insert_pick(&txn, &rosters[new.roster], new).await?;
    }
    if d.status == DraftStatus::Done {
        keepers::forget(&txn, id).await?;
    }
    let time = seconds.or_else(|| d.time());
    save(&txn, id, &d, time).await?;
    tell_turn(&txn, &t, &d).await?;
    if let (Action::Bid { user, .. }, Some(outbid)) = (&action, outbid) {
        if *user != outbid {
            tell_outbid(&txn, &t, &d, outbid).await?;
        }
    }
    commit(txn).await
}

async fn insert_pick(db: &impl ConnectionTrait, to: &fantasy_tournament::Model, made: &Made) -> Result<()> {
    fantasy_pick::Entity::insert(fantasy_pick::ActiveModel {
        id: NotSet,
        user: Set(made.user),
        player: Set(made.player),
        fantasy_tournament_id: Set(to.id),
        pick_number: Set(made.slot),
        division: Set(made.division.into()),
        benched: Set(made.slot > to.max_picks_per_user - to.bench_size),
    })
    .exec(db)
    .await
    .map_err(db_error)?;
    Ok(())
}

/// Ends the draft and gives back the players that were picked in it.
pub async fn cancel(db: &DatabaseConnection, id: i32) -> Result<()> {
    let txn = begin(db).await?;
    let row = draft::Entity::find_by_id(id)
        .lock_exclusive()
        .one(&txn)
        .await
        .map_err(db_error)?;
    let row = row
        .filter(|r| r.in_progress)
        .ok_or(GenericError::Conflict("No draft is going on"))?;
    let d: Draft = serde_json::from_str(&row.state).map_err(broken)?;
    let tournaments = std::iter::once(id).chain(d.subs.iter().map(|r| r.tournament));
    // Those who are kept from last season were there when it started, and none can
    // be made beside it
    let kept: Vec<i32> = d
        .picks
        .iter()
        .filter(|p| p.kept.is_some())
        .map(|p| p.player)
        .collect();
    fantasy_pick::Entity::delete_many()
        .filter(fantasy_pick::Column::FantasyTournamentId.is_in(tournaments))
        .filter(fantasy_pick::Column::Player.is_not_in(kept))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    draft::Entity::delete_by_id(id)
        .exec(&txn)
        .await
        .map_err(db_error)?;
    commit(txn).await
}

/// Looks for drafts where the time is up. Never returns.
pub async fn keep_time(db: DatabaseConnection) {
    let mut every_second = tokio::time::interval(std::time::Duration::from_secs(1));
    every_second.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every_second.tick().await;
        let due = draft::Entity::find()
            .filter(draft::Column::InProgress.eq(true))
            .filter(draft::Column::Deadline.lte(Utc::now().fixed_offset()))
            .all(&db)
            .await;
        match due {
            Ok(due) => {
                for id in due.into_iter().map(|d| d.fantasy_tournament_id) {
                    if let Err(e) = act(&db, id, Action::TimeUp).await {
                        error!("Unable to go on with the draft in tournament {id}: {e:?}");
                    }
                }
            }
            Err(e) => error!("Unable to look for drafts: {e}"),
        }
        if let Err(e) = computer::go_on(&db).await {
            error!("The computer could not go on with the drafts: {e:?}");
        }
        if let Err(e) = draft_plan::look(&db).await {
            error!("Unable to look for planned drafts: {e:?}");
        }
    }
}

async fn wishes(db: &impl ConnectionTrait, id: i32, user: i32) -> Result<Vec<i32>> {
    let row = draft_wish::Entity::find_by_id((id, user))
        .one(db)
        .await
        .map_err(db_error)?;
    row.map_or(Ok(Vec::new()), |r| {
        serde_json::from_str(&r.players).map_err(broken)
    })
}

pub async fn set_wishes(db: &impl ConnectionTrait, id: i32, user: i32, players: Vec<i32>) -> Result<()> {
    if players.len() > MAX_WISHES {
        return Err(GenericError::BadRequest("That is too many players"));
    }
    if !members(db, id).await?.contains(&user) {
        return Err(GenericError::NotPermitted(
            "You do not take part in this tournament",
        ));
    }
    draft_wish::Entity::insert(draft_wish::ActiveModel {
        fantasy_tournament_id: Set(id),
        user_id: Set(user),
        players: Set(serde_json::to_string(&players).map_err(broken)?),
    })
    .on_conflict(
        OnConflict::columns([
            draft_wish::Column::FantasyTournamentId,
            draft_wish::Column::UserId,
        ])
        .update_column(draft_wish::Column::Players)
        .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    Ok(())
}

#[derive(Serialize, JsonSchema)]
pub struct Team {
    user_id: i32,
    name: String,
    /// Empty slots in all divisions
    empty: i32,
    /// Only in an auction
    money: Option<i32>,
    highest_bid: Option<i32>,
}

#[derive(Serialize, JsonSchema)]
pub struct Drafted {
    user_id: i32,
    pdga_number: i32,
    player: String,
    division: Division,
    roster: usize,
    price: Option<i32>,
}

/// One of the tournaments that a draft can fill the rosters of
#[derive(Serialize, JsonSchema)]
pub struct RosterView {
    name: String,
    /// In every division, or in all when they are shared
    slots: i32,
    shared: bool,
    divisions: Vec<Division>,
    /// Those that exist now
    picks: u64,
}

#[derive(Serialize, JsonSchema)]
pub struct LotView {
    pdga_number: i32,
    player: String,
    division: Division,
    roster: usize,
    bid: i32,
    bidder: i32,
    /// Whether the one who asks can bid more
    can_bid: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct DraftView {
    status: DraftStatus,
    settings: DraftSettings,
    /// The tournament itself first
    rosters: Vec<RosterView>,
    /// In the order of the first round
    teams: Vec<Team>,
    picks: Vec<Drafted>,
    on_clock: Option<i32>,
    coming: Vec<i32>,
    lot: Option<LotView>,
    /// Until the time is up, or what was left when it was paused
    seconds_left: Option<f64>,
}

#[derive(Serialize, JsonSchema)]
pub struct DraftPage {
    /// The latest one, which may be over
    draft: Option<DraftView>,
    /// The main tournament, when its draft is filling this roster too
    going_on_in: Option<i32>,
    /// What the tournament is set to now, and then its sub-tournaments
    rosters: Vec<RosterView>,
    planned: Option<Plan>,
    /// The asking user's own list, best first
    wishes: Vec<i32>,
    /// What they have written about players, for themselves
    notes: Vec<Note>,
}

pub async fn show(db: &impl ConnectionTrait, id: i32, user: i32) -> Result<DraftPage> {
    let t = tournament(db, id).await?;
    let row = draft::Entity::find_by_id(id).one(db).await.map_err(db_error)?;
    let draft = match row {
        Some(row) => Some(view(db, row, user).await?),
        None => None,
    };
    let mut rosters = Vec::new();
    let subs = if t.whole_roster {
        Vec::new()
    } else {
        parts::subs_of(db, id).await?
    };
    for t in std::iter::once(t).chain(subs) {
        rosters.push(
            roster(
                db,
                &t,
                t.max_picks_per_user,
                t.shared_slots,
                roster_divisions(db, &t).await?,
            )
            .await?,
        );
    }
    Ok(DraftPage {
        draft,
        going_on_in: going_on(db, id)
            .await?
            .map(|r| r.fantasy_tournament_id)
            .filter(|t| *t != id),
        rosters,
        planned: draft_plan::show(db, id).await?,
        wishes: wishes(db, id, user).await?,
        notes: draft_notes::of(db, id, user).await?,
    })
}

async fn roster(
    db: &impl ConnectionTrait,
    t: &fantasy_tournament::Model,
    slots: i32,
    shared: bool,
    divisions: Vec<Division>,
) -> Result<RosterView> {
    Ok(RosterView {
        name: t.name.clone(),
        slots,
        shared,
        divisions,
        picks: fantasy_pick::Entity::find()
            .filter(fantasy_pick::Column::FantasyTournamentId.eq(t.id))
            .count(db)
            .await
            .map_err(db_error)?,
    })
}

async fn view(db: &impl ConnectionTrait, row: draft::Model, me: i32) -> Result<DraftView> {
    let mut d: Draft = serde_json::from_str(&row.state).map_err(broken)?;
    let members = members(db, row.fantasy_tournament_id).await?;
    let gone = d.order.iter().copied().filter(|u| !members.contains(u)).collect();
    d.without(gone);
    let users: HashMap<i32, String> = user::Entity::find()
        .filter(user::Column::Id.is_in(d.order.clone()))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|u| (u.id, u.name))
        .collect();
    let numbers = d
        .picks
        .iter()
        .map(|p| p.player)
        .chain(d.lot.iter().map(|l| l.player));
    let players: HashMap<i32, String> = player::Entity::find()
        .filter(player::Column::PdgaNumber.is_in(numbers))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|p| (p.pdga_number, format!("{} {}", p.first_name, p.last_name)))
        .collect();
    let player = |n: i32| players.get(&n).cloned().unwrap_or_else(|| format!("#{n}"));
    let auction = d.is_auction();
    let main = tournament(db, row.fantasy_tournament_id).await?;
    let mut rosters = vec![roster(db, &main, d.slots, d.shared, d.divisions.clone()).await?];
    for sub in &d.subs {
        // It may have been removed after the draft
        let found = fantasy_tournament::Entity::find_by_id(sub.tournament)
            .one(db)
            .await
            .map_err(db_error)?;
        rosters.push(match found {
            Some(t) => roster(db, &t, sub.slots, sub.shared, sub.divisions.clone()).await?,
            None => RosterView {
                name: "Removed sub-tournament".into(),
                slots: sub.slots,
                shared: sub.shared,
                divisions: sub.divisions.clone(),
                picks: 0,
            },
        });
    }
    Ok(DraftView {
        rosters,
        teams: d
            .order
            .iter()
            .map(|&u| Team {
                user_id: u,
                name: users.get(&u).cloned().unwrap_or_else(|| "Removed user".into()),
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
                player: player(p.player),
                division: p.division,
                roster: p.roster,
                price: p.price,
            })
            .collect(),
        on_clock: d.on_clock(),
        coming: d.coming(2 * d.order.len()),
        lot: d.lot.as_ref().map(|l| LotView {
            pdga_number: l.player,
            player: player(l.player),
            division: l.division,
            roster: l.roster,
            bid: l.bid,
            bidder: l.bidder,
            can_bid: d.can_outbid(me),
        }),
        seconds_left: match d.status {
            DraftStatus::Running => row
                .deadline
                .map(|at| (at.with_timezone(&Utc) - Utc::now()).num_milliseconds() as f64 / 1000.0),
            DraftStatus::Paused => d.seconds_left.or_else(|| d.time()).map(|s| s as f64),
            DraftStatus::Done => None,
        },
        status: d.status,
        settings: d.settings,
    })
}

/// Everyone in the divisions of the tournament and its sub-tournaments, best first.
pub async fn players(db: &impl ConnectionTrait, id: i32) -> Result<Vec<pool::PoolPlayer>> {
    let mut divisions = divisions(db, id).await?;
    for sub in parts::subs_of(db, id).await? {
        divisions.extend(self::divisions(db, sub.id).await?);
    }
    let mut all = pool::all(db).await?;
    all.retain(|p| divisions.contains(&p.division));
    registration::fill_in(db, id, &mut all).await?;
    player_places::fill_in(db, &mut all).await?;
    Ok(all)
}
