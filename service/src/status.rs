//! Where a participant stands before the next competition: the trading window
//! and the slots that are still empty.

use crate::admin::db_error;
use crate::deals::{named, player_names, Named};
use crate::draft::DraftNow;
use crate::draft_plan::DraftSoon;
use crate::dto::{Division, ExchangeWindowStatus};
use crate::error::GenericError;
use crate::get_competitions_in_fantasy_tournament;
use crate::registration;
use crate::rules::{self, Rules};
use crate::whole::{self, Group};
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use entity::sea_orm_active_enums::{CompetitionStatus, FantasyTournamentInvitationStatus};
use entity::{
    competition, fantasy_pick, fantasy_tournament, fantasy_tournament_division, user_in_fantasy_tournament,
};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder};
use serde::Serialize;

type Result<T> = std::result::Result<T, GenericError>;

#[derive(Serialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct NextCompetition {
    pub name: String,
    pub start_date: NaiveDate,
    /// When that day begins (UTC). The window closes when the play starts.
    pub starts_at: DateTime<Utc>,
}

#[derive(Serialize, JsonSchema, Debug, Clone, PartialEq)]
pub struct Missing {
    /// None when any division will do
    pub division: Option<Division>,
    pub empty: i32,
}

#[derive(Serialize, JsonSchema)]
pub struct TournamentStatus {
    tournament_id: i32,
    parent_id: Option<i32>,
    name: String,
    /// False for an admin who only looks
    member: bool,
    /// Set while a draft is going on; picks cannot be changed beside it
    draft: Option<DraftNow>,
    /// The draft that starts by itself later
    draft_soon: Option<DraftSoon>,
    window: ExchangeWindowStatus,
    /// A draft would open the window
    opens_after_draft: bool,
    /// The divisions share the slots of a roster
    shared_slots: bool,
    /// The competition being played
    running: Option<String>,
    next: Option<NextCompetition>,
    /// The divisions with empty slots
    missing: Vec<Missing>,
    /// Those in the roster who are not registered for the next competition, when
    /// PDGA tells who is
    not_playing: Vec<Named>,
    rules: Rules,
    /// Where the roster is: here or in the main tournament
    roster_in: i32,
    /// How many count in the competitions of each tournament, when there is one
    /// roster for all
    groups: Vec<Group>,
}

/// The next one from today on. A competition that never started does not count.
pub(crate) fn next_of(competitions: &[competition::Model], now: DateTime<Utc>) -> Option<NextCompetition> {
    competitions
        .iter()
        .filter(|c| c.status == CompetitionStatus::NotStarted && c.start_date >= now.date_naive())
        .min_by_key(|c| c.start_date)
        .map(|c| NextCompetition {
            name: c.name.trim().to_owned(),
            start_date: c.start_date,
            starts_at: c.start_date.and_time(NaiveTime::MIN).and_utc(),
        })
}

/// With the main tournament's name before a part's.
pub(crate) async fn full_name(db: &impl ConnectionTrait, t: &fantasy_tournament::Model) -> Result<String> {
    let Some(parent) = t.parent_id else {
        return Ok(t.name.clone());
    };
    let main = fantasy_tournament::Entity::find_by_id(parent)
        .one(db)
        .await
        .map_err(db_error)?;
    Ok(main.map_or_else(|| t.name.clone(), |m| format!("{} – {}", m.name, t.name)))
}

pub(crate) async fn missing(
    db: &impl ConnectionTrait,
    tournament: &fantasy_tournament::Model,
    user_id: i32,
) -> Result<Vec<Missing>> {
    let picks = fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(tournament.id))
        .filter(fantasy_pick::Column::User.eq(user_id))
        .filter(fantasy_pick::Column::PickNumber.lte(tournament.max_picks_per_user))
        .all(db)
        .await
        .map_err(db_error)?;
    let divisions = fantasy_tournament_division::Entity::find()
        .filter(fantasy_tournament_division::Column::FantasyTournamentId.eq(tournament.id))
        .order_by_asc(fantasy_tournament_division::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?;
    if tournament.shared_slots {
        let empty = tournament.max_picks_per_user - picks.len() as i32;
        return Ok((empty > 0)
            .then_some(Missing {
                division: None,
                empty,
            })
            .into_iter()
            .collect());
    }
    let mut missing: Vec<Missing> = divisions
        .into_iter()
        .map(|d| Missing {
            empty: tournament.max_picks_per_user
                - picks.iter().filter(|p| p.division == d.division).count() as i32,
            division: Some(d.division.into()),
        })
        .filter(|m| m.empty > 0)
        .collect();
    missing.sort_by_key(|m| m.division);
    Ok(missing)
}

pub(crate) async fn not_playing(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    user_id: i32,
) -> Result<Vec<Named>> {
    let Some(next) = registration::for_next(db, tournament_id)
        .await?
        .filter(|n| n.known)
    else {
        return Ok(Vec::new());
    };
    let mut picks = crate::deals::picks_of(db, tournament_id, user_id).await?;
    if let Some(limits) = whole::limits_in(db, tournament_id, next.competition_id).await? {
        // It matters only where there are fewer than could count
        let playing = |division| {
            let them = picks
                .iter()
                .filter(|p| Division::from(p.division.clone()) == division);
            them.filter(|p| next.has(p.player, division)).count() as i32
        };
        let short: Vec<Division> = limits
            .into_iter()
            .filter(|(d, count)| playing(*d) < *count)
            .map(|(d, _)| d)
            .collect();
        picks.retain(|p| short.contains(&p.division.clone().into()));
    }
    let mut absent: Vec<i32> = picks
        .into_iter()
        .filter(|p| !next.has(p.player, p.division.clone().into()))
        .map(|p| p.player)
        .collect();
    absent.sort_unstable();
    let names = player_names(db, absent.iter().copied()).await?;
    Ok(absent.into_iter().map(|p| named(&names, p)).collect())
}

/// Those who have not been eliminated.
pub(crate) async fn members(db: &impl ConnectionTrait, tournament_id: i32) -> Result<Vec<i32>> {
    let mut all = everyone(db, tournament_id).await?;
    let out = crate::guillotine::out(db, tournament_id).await?;
    all.retain(|u| !out.iter().any(|o| o.user_id == *u));
    Ok(all)
}

pub(crate) async fn everyone(db: &impl ConnectionTrait, tournament_id: i32) -> Result<Vec<i32>> {
    Ok(user_in_fantasy_tournament::Entity::find()
        .filter(user_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
        .filter(
            user_in_fantasy_tournament::Column::InvitationStatus
                .eq(FantasyTournamentInvitationStatus::Accepted),
        )
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|m| m.user_id)
        .collect())
}

pub async fn of_tournament(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    user_id: i32,
) -> Result<TournamentStatus> {
    let tournament = fantasy_tournament::Entity::find_by_id(tournament_id)
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::NotFound("No such tournament"))?;
    let holder = whole::holder(db, tournament_id).await?;
    let elsewhere = holder.id != tournament_id;
    let all = whole::competitions(db, tournament_id).await?;
    let competitions = if elsewhere {
        get_competitions_in_fantasy_tournament(db, tournament_id, false).await?
    } else {
        all.clone()
    };
    let mut rules = rules::of(&tournament);
    if elsewhere {
        // Both are about the roster
        rules.bids = None;
        rules.trades = false;
    }
    let member = members(db, tournament_id).await?.contains(&user_id);
    Ok(TournamentStatus {
        member,
        draft: crate::draft::now(db, tournament_id, user_id).await?,
        draft_soon: crate::draft_plan::coming(db, &tournament).await?,
        window: ExchangeWindowStatus::new(db, user_id as u32, tournament_id as u32).await?,
        opens_after_draft: crate::exchange_windows::waits_for_first_competition(db, tournament_id).await?
            && !crate::draft::is_done(db, tournament_id).await?,
        running: all
            .iter()
            .find(|c| c.status == CompetitionStatus::Running)
            .map(|c| c.name.trim().to_owned()),
        next: next_of(&competitions, Utc::now()),
        // Told once, in the main tournament
        missing: if member && !elsewhere {
            missing(db, &tournament, user_id).await?
        } else {
            Vec::new()
        },
        not_playing: if member {
            not_playing(db, tournament_id, user_id).await?
        } else {
            Vec::new()
        },
        rules,
        groups: if holder.whole_roster {
            whole::groups(db, &holder).await?
        } else {
            Vec::new()
        },
        roster_in: holder.id,
        tournament_id,
        parent_id: tournament.parent_id,
        shared_slots: holder.shared_slots,
        name: tournament.name,
    })
}

/// In every tournament that the user takes part in.
pub async fn of_user(db: &impl ConnectionTrait, user_id: i32) -> Result<Vec<TournamentStatus>> {
    let memberships = user_in_fantasy_tournament::Entity::find()
        .filter(user_in_fantasy_tournament::Column::UserId.eq(user_id))
        .filter(
            user_in_fantasy_tournament::Column::InvitationStatus
                .eq(FantasyTournamentInvitationStatus::Accepted),
        )
        .order_by_asc(user_in_fantasy_tournament::Column::FantasyTournamentId)
        .all(db)
        .await
        .map_err(db_error)?;
    let mut all = Vec::new();
    for m in memberships {
        all.push(of_tournament(db, m.fantasy_tournament_id, user_id).await?);
    }
    Ok(all)
}
