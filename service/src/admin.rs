//! What only an admin may see and change. The API layer checks who is asking.

use crate::account::{check_password, checked_email, EMAIL_TAKEN};
use crate::dto::{CompetitionInfo, CompetitionLevel, Division, FantasyPick, InvitationStatus};
use crate::error::GenericError;
use crate::parts;
use crate::query::get_fantasy_tournament_model;
use crate::whole::{self, Group};
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use entity::sea_orm_active_enums::{
    CompetitionStatus as DbCompetitionStatus, FantasyTournamentInvitationStatus,
};
use entity::*;
use log::error;
use rocket_okapi::okapi::schemars::JsonSchema;
use sea_orm::sea_query::Expr;
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbErr,
    EntityTrait, IntoActiveModel, QueryFilter, QueryOrder, SqlErr, Statement, TransactionTrait,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use user_competition_score_in_fantasy_tournament as user_score;

type Result<T> = std::result::Result<T, GenericError>;

pub(crate) const MAX_PICKS: i32 = 50;

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq)]
pub enum CompetitionStatus {
    NotStarted,
    Running,
    Finished,
}

impl From<DbCompetitionStatus> for CompetitionStatus {
    fn from(status: DbCompetitionStatus) -> Self {
        match status {
            DbCompetitionStatus::NotStarted => Self::NotStarted,
            DbCompetitionStatus::Running => Self::Running,
            DbCompetitionStatus::Finished => Self::Finished,
        }
    }
}

impl From<CompetitionStatus> for DbCompetitionStatus {
    fn from(status: CompetitionStatus) -> Self {
        match status {
            CompetitionStatus::NotStarted => Self::NotStarted,
            CompetitionStatus::Running => Self::Running,
            CompetitionStatus::Finished => Self::Finished,
        }
    }
}

impl From<InvitationStatus> for FantasyTournamentInvitationStatus {
    fn from(status: InvitationStatus) -> Self {
        match status {
            InvitationStatus::Accepted => Self::Accepted,
            InvitationStatus::Pending => Self::Pending,
            InvitationStatus::Declined => Self::Declined,
        }
    }
}

#[derive(Serialize, JsonSchema)]
pub struct AdminUser {
    id: i32,
    username: String,
    email: Option<String>,
    admin: bool,
    /// Tournaments the user is in, also those not answered or declined
    tournaments: usize,
    /// Logged in browsers
    sessions: usize,
}

#[derive(Serialize, JsonSchema)]
pub struct AdminTournament {
    id: i32,
    name: String,
    owner_id: i32,
    max_picks_per_user: i32,
    bench_size: i32,
    shared_slots: bool,
    parent_id: Option<i32>,
    divisions: Vec<Division>,
    participants: usize,
    competitions: Vec<i32>,
}

#[derive(Serialize, JsonSchema)]
pub struct AdminCompetition {
    id: i32,
    name: String,
    level: CompetitionLevel,
    status: CompetitionStatus,
    rounds: i32,
    start_date: NaiveDate,
    ended_at: Option<DateTime<FixedOffset>>,
}

#[derive(Serialize, JsonSchema)]
pub struct Overview {
    users: Vec<AdminUser>,
    tournaments: Vec<AdminTournament>,
    competitions: Vec<AdminCompetition>,
}

#[derive(Serialize, JsonSchema)]
pub struct Member {
    user_id: i32,
    status: InvitationStatus,
    score: i32,
}

#[derive(Serialize, JsonSchema)]
pub struct AdminPick {
    id: i32,
    user_id: i32,
    division: Division,
    slot: i32,
    pdga_number: i32,
    name: String,
    benched: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct AdminScore {
    id: i32,
    user_id: i32,
    competition_id: i32,
    pdga_number: i32,
    name: String,
    score: i32,
    manual: bool,
}

/// What differs between tournaments; the names are in the overview.
#[derive(Serialize, JsonSchema)]
pub struct TournamentDetails {
    members: Vec<Member>,
    picks: Vec<AdminPick>,
    scores: Vec<AdminScore>,
}

#[derive(Deserialize, JsonSchema)]
pub struct NewUser {
    username: String,
    email: String,
    password: String,
    admin: bool,
}

#[derive(Deserialize, JsonSchema)]
pub struct UserSettings {
    username: String,
    /// May be empty only for an account that has no address yet
    email: String,
    admin: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct TournamentSettings {
    name: String,
    owner_id: i32,
    max_picks_per_user: i32,
    bench_size: i32,
    /// Whether `max_picks_per_user` is for all divisions together. None changes nothing
    #[serde(default)]
    shared_slots: Option<bool>,
    divisions: Vec<Division>,
    /// One roster here for the sub-tournaments too. None changes nothing
    #[serde(default)]
    whole_roster: Option<bool>,
    /// How many count in the competitions of each tournament with one roster
    #[serde(default)]
    groups: Vec<Group>,
    /// The roster is that of the main tournament. Only told
    #[serde(default)]
    in_main: bool,
    /// Whether to remove the picks whose slot or division disappears
    #[serde(default)]
    remove_picks: bool,
}

#[derive(Deserialize, JsonSchema)]
pub struct CompetitionSettings {
    name: String,
    level: CompetitionLevel,
    status: CompetitionStatus,
    start_date: NaiveDate,
    ended_at: Option<DateTime<FixedOffset>>,
}

#[derive(Deserialize, JsonSchema)]
pub struct SetMember {
    user_id: i32,
    status: InvitationStatus,
}

#[derive(Deserialize, JsonSchema)]
pub struct SetPick {
    user_id: i32,
    division: Division,
    slot: i32,
    pdga_number: i32,
}

#[derive(Deserialize, JsonSchema)]
pub struct SetScore {
    user_id: i32,
    competition_id: i32,
    pdga_number: i32,
    score: i32,
}

pub(crate) fn db_error(e: DbErr) -> GenericError {
    error!("Database error in an admin request: {e:#?}");
    GenericError::UnknownError("Database error")
}

/// For changes where a taken name is the user's mistake and not ours.
pub(crate) fn unique_or(e: DbErr, taken: &'static str) -> GenericError {
    match e.sql_err() {
        Some(SqlErr::UniqueConstraintViolation(_)) => GenericError::Conflict(taken),
        _ => db_error(e),
    }
}

fn unique_user(e: DbErr) -> GenericError {
    let email = e.to_string().contains("user_email_lower_unique");
    unique_or(
        e,
        if email {
            EMAIL_TAKEN
        } else {
            "Username already taken"
        },
    )
}

pub(crate) async fn begin(db: &DatabaseConnection) -> Result<DatabaseTransaction> {
    db.begin().await.map_err(db_error)
}

pub(crate) async fn commit(txn: DatabaseTransaction) -> Result<()> {
    txn.commit().await.map_err(db_error)
}

pub(crate) fn checked_name(name: &str) -> Result<String> {
    match name.trim() {
        "" => Err(GenericError::BadRequest("The name must not be empty")),
        name => Ok(name.to_owned()),
    }
}

async fn find_user(db: &impl ConnectionTrait, id: i32) -> Result<user::Model> {
    user::Entity::find_by_id(id)
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::BadRequest("No such user"))
}

async fn find_tournament(db: &impl ConnectionTrait, id: i32) -> Result<fantasy_tournament::Model> {
    get_fantasy_tournament_model(db, id)
        .await?
        .ok_or(GenericError::BadRequest("No such tournament"))
}

async fn find_member(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    user_id: i32,
) -> Result<Option<user_in_fantasy_tournament::Model>> {
    user_in_fantasy_tournament::Entity::find()
        .filter(user_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
        .filter(user_in_fantasy_tournament::Column::UserId.eq(user_id))
        .one(db)
        .await
        .map_err(db_error)
}

async fn require_member(db: &impl ConnectionTrait, tournament_id: i32, user_id: i32) -> Result<()> {
    find_member(db, tournament_id, user_id)
        .await?
        .map(|_| ())
        .ok_or(GenericError::BadRequest("The user is not in this tournament"))
}

pub async fn overview(db: &DatabaseConnection) -> Result<Overview> {
    let users = user::Entity::find()
        .order_by_asc(user::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?;
    let tournaments = fantasy_tournament::Entity::find()
        .order_by_asc(fantasy_tournament::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?;
    let competitions = competition::Entity::find()
        .order_by_desc(competition::Column::StartDate)
        .all(db)
        .await
        .map_err(db_error)?;
    let members = user_in_fantasy_tournament::Entity::find()
        .all(db)
        .await
        .map_err(db_error)?;
    let sessions = user_cookies::Entity::find().all(db).await.map_err(db_error)?;
    let divisions = fantasy_tournament_division::Entity::find()
        .all(db)
        .await
        .map_err(db_error)?;
    let links = competition_in_fantasy_tournament::Entity::find()
        .all(db)
        .await
        .map_err(db_error)?;

    let subs: Vec<i32> = tournaments
        .iter()
        .filter(|t| t.parent_id.is_some())
        .map(|t| t.id)
        .collect();

    Ok(Overview {
        users: users
            .into_iter()
            .map(|u| AdminUser {
                tournaments: members
                    .iter()
                    .filter(|m| m.user_id == u.id && !subs.contains(&m.fantasy_tournament_id))
                    .count(),
                sessions: sessions.iter().filter(|s| s.user_id == u.id).count(),
                id: u.id,
                username: u.name,
                email: u.email,
                admin: u.admin,
            })
            .collect(),
        tournaments: tournaments
            .into_iter()
            .map(|t| AdminTournament {
                divisions: divisions
                    .iter()
                    .filter(|d| d.fantasy_tournament_id == t.id)
                    .map(|d| d.division.clone().into())
                    .collect(),
                participants: members
                    .iter()
                    .filter(|m| {
                        m.fantasy_tournament_id == t.id
                            && m.invitation_status == FantasyTournamentInvitationStatus::Accepted
                    })
                    .count(),
                competitions: links
                    .iter()
                    .filter(|l| l.fantasy_tournament_id == t.id)
                    .map(|l| l.competition_id)
                    .collect(),
                id: t.id,
                name: t.name,
                owner_id: t.owner,
                max_picks_per_user: t.max_picks_per_user,
                bench_size: t.bench_size,
                shared_slots: t.shared_slots,
                parent_id: t.parent_id,
            })
            .collect(),
        competitions: competitions
            .into_iter()
            .map(|c| AdminCompetition {
                id: c.id,
                name: c.name,
                level: c.level.into(),
                status: c.status.into(),
                rounds: c.rounds,
                start_date: c.start_date,
                ended_at: c.ended_at,
            })
            .collect(),
    })
}

pub async fn tournament_details(db: &DatabaseConnection, id: i32) -> Result<TournamentDetails> {
    find_tournament(db, id).await?;
    let members = user_in_fantasy_tournament::Entity::find()
        .filter(user_in_fantasy_tournament::Column::FantasyTournamentId.eq(id))
        .order_by_asc(user_in_fantasy_tournament::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?;
    let picks = fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(id))
        .order_by_asc(fantasy_pick::Column::PickNumber)
        .all(db)
        .await
        .map_err(db_error)?;
    let scores = user_score::Entity::find()
        .filter(user_score::Column::FantasyTournamentId.eq(id))
        .order_by_desc(user_score::Column::Score)
        .all(db)
        .await
        .map_err(db_error)?;
    let numbers = picks
        .iter()
        .map(|p| p.player)
        .chain(scores.iter().map(|s| s.pdga_number));
    let names: HashMap<i32, String> = player::Entity::find()
        .filter(player::Column::PdgaNumber.is_in(numbers))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|p| (p.pdga_number, format!("{} {}", p.first_name, p.last_name)))
        .collect();
    let name = |number: i32| names.get(&number).cloned().unwrap_or_default();

    Ok(TournamentDetails {
        members: members
            .into_iter()
            .map(|m| Member {
                score: scores
                    .iter()
                    .filter(|s| s.user == m.user_id)
                    .map(|s| s.score)
                    .sum(),
                user_id: m.user_id,
                status: m.invitation_status.into(),
            })
            .collect(),
        picks: picks
            .into_iter()
            .map(|p| AdminPick {
                id: p.id,
                user_id: p.user,
                division: p.division.into(),
                slot: p.pick_number,
                pdga_number: p.player,
                name: name(p.player),
                benched: p.benched,
            })
            .collect(),
        scores: scores
            .into_iter()
            .map(|s| AdminScore {
                id: s.id,
                user_id: s.user,
                competition_id: s.competition_id,
                pdga_number: s.pdga_number,
                name: name(s.pdga_number),
                score: s.score,
                manual: s.manual,
            })
            .collect(),
    })
}

pub async fn create_user(db: &DatabaseConnection, new: NewUser) -> Result<()> {
    let name = checked_name(&new.username)?;
    let email = checked_email(&new.email)?;
    check_password(&new.password)?;
    let hashed_password = crate::password::hash(&new.password).await?;
    let txn = begin(db).await?;
    let user_id = user::Entity::insert(user::ActiveModel {
        id: NotSet,
        name: Set(name),
        admin: Set(new.admin),
        email: Set(Some(email)),
        ..Default::default()
    })
    .exec(&txn)
    .await
    .map_err(|e| unique_user(e))?
    .last_insert_id;
    user_authentication::Entity::insert(user_authentication::ActiveModel {
        user_id: Set(user_id),
        hashed_password: Set(hashed_password),
    })
    .exec(&txn)
    .await
    .map_err(db_error)?;
    commit(txn).await
}

/// `me` is the admin asking. They cannot take away their own rights, so there is always an admin.
pub async fn update_user(db: &DatabaseConnection, me: i32, id: i32, new: UserSettings) -> Result<()> {
    if id == me && !new.admin {
        return Err(GenericError::BadRequest(
            "You cannot remove your own admin rights",
        ));
    }
    let user = find_user(db, id).await?;
    let email = if user.email.is_none() && new.email.trim().is_empty() {
        None
    } else {
        Some(checked_email(&new.email)?)
    };
    let mut user = user.into_active_model();
    user.email = Set(email);
    user.name = Set(checked_name(&new.username)?);
    user.admin = Set(new.admin);
    user.update(db).await.map_err(|e| unique_user(e))?;
    Ok(())
}

pub async fn end_sessions(db: &impl ConnectionTrait, user_id: i32) -> Result<()> {
    user_cookies::Entity::delete_many()
        .filter(user_cookies::Column::UserId.eq(user_id))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

/// A new password also logs the user out everywhere, except when admins change their own.
pub async fn set_password(db: &DatabaseConnection, me: i32, id: i32, password: String) -> Result<()> {
    check_password(&password)?;
    find_user(db, id).await?;
    crate::update_password(db, id, password).await?;
    if id != me {
        end_sessions(db, id).await?;
    }
    Ok(())
}

pub async fn delete_user(db: &DatabaseConnection, me: i32, id: i32) -> Result<()> {
    if id == me {
        return Err(GenericError::BadRequest("You cannot delete yourself"));
    }
    let txn = begin(db).await?;
    find_user(&txn, id).await?;
    let owned = fantasy_tournament::Entity::find()
        .filter(fantasy_tournament::Column::Owner.eq(id))
        .one(&txn)
        .await
        .map_err(db_error)?;
    if owned.is_some() {
        return Err(GenericError::Conflict(
            "The user owns a tournament. Give it a new owner or delete it first",
        ));
    }
    player_trade::Entity::delete_many()
        .filter(player_trade::Column::User.eq(id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    fantasy_pick::Entity::delete_many()
        .filter(fantasy_pick::Column::User.eq(id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    user_score::Entity::delete_many()
        .filter(user_score::Column::User.eq(id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    user_in_fantasy_tournament::Entity::delete_many()
        .filter(user_in_fantasy_tournament::Column::UserId.eq(id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    end_sessions(&txn, id).await?;
    user_authentication::Entity::delete_by_id(id)
        .exec(&txn)
        .await
        .map_err(db_error)?;
    user::Entity::delete_by_id(id)
        .exec(&txn)
        .await
        .map_err(db_error)?;
    commit(txn).await
}

pub async fn tournament_settings(db: &impl ConnectionTrait, id: i32) -> Result<TournamentSettings> {
    let tournament = find_tournament(db, id).await?;
    let in_main = whole::is_elsewhere(db, id).await?;
    let groups = if tournament.parent_id.is_none() {
        whole::groups(db, &tournament).await?
    } else {
        Vec::new()
    };
    let divisions: Vec<Division> = fantasy_tournament_division::Entity::find()
        .filter(fantasy_tournament_division::Column::FantasyTournamentId.eq(id))
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|d| d.division.into())
        .collect();
    Ok(TournamentSettings {
        name: tournament.name,
        owner_id: tournament.owner,
        max_picks_per_user: tournament.max_picks_per_user,
        bench_size: tournament.bench_size,
        shared_slots: Some(tournament.shared_slots),
        // Always in the same order
        divisions: Division::ALL
            .iter()
            .copied()
            .filter(|d| divisions.contains(d))
            .collect(),
        whole_roster: Some(tournament.whole_roster),
        groups,
        in_main,
        remove_picks: false,
    })
}

/// An owner can only hand over the tournament to someone who takes part in it.
pub async fn require_owner_candidate(
    db: &impl ConnectionTrait,
    id: i32,
    new: &TournamentSettings,
) -> Result<()> {
    if find_tournament(db, id).await?.owner == new.owner_id {
        return Ok(());
    }
    match find_member(db, id, new.owner_id).await? {
        Some(m) if m.invitation_status == FantasyTournamentInvitationStatus::Accepted => Ok(()),
        _ => Err(GenericError::BadRequest(
            "The new owner must take part in the tournament",
        )),
    }
}

pub async fn update_tournament(db: &DatabaseConnection, id: i32, new: TournamentSettings) -> Result<()> {
    let name = checked_name(&new.name)?;
    if !(1..=MAX_PICKS).contains(&new.max_picks_per_user) {
        return Err(GenericError::BadRequest(
            "Picks per player must be between 1 and 50",
        ));
    }
    if !(0..new.max_picks_per_user).contains(&new.bench_size) {
        return Err(GenericError::BadRequest(
            "The bench must be smaller than the number of picks",
        ));
    }
    let divisions = crate::divisions::checked(&new.divisions)?;

    let txn = begin(db).await?;
    crate::draft::require_none(&txn, id).await?;
    let tournament = find_tournament(&txn, id).await?;
    if tournament.parent_id.is_some() && tournament.owner != new.owner_id {
        return Err(GenericError::BadRequest(
            "A sub-tournament has the same owner as its main tournament. Change it there",
        ));
    }
    let whole_roster = new.whole_roster.unwrap_or(tournament.whole_roster) && tournament.parent_id.is_none();
    let bench_size = if whole_roster { 0 } else { new.bench_size };
    let shared = whole_roster || new.shared_slots.unwrap_or(tournament.shared_slots);
    let renumber = shared != tournament.shared_slots;
    let mut allowed = divisions.clone();
    if whole_roster {
        let subs: Vec<i32> = parts::subs_of(&txn, id).await?.iter().map(|t| t.id).collect();
        allowed.extend(crate::divisions::of_tournaments(&txn, subs).await?);
    }
    if tournament.parent_id.is_none() {
        change_groups(&txn, &tournament, whole_roster, &new).await?;
    }
    let mut tournament = tournament.into_active_model();
    find_user(&txn, new.owner_id).await?;
    let mut picks = fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(id))
        .all(&txn)
        .await
        .map_err(db_error)?;
    if new.remove_picks {
        let (fit, gone): (Vec<_>, Vec<_>) = picks.into_iter().partition(|p| {
            (renumber || p.pick_number <= new.max_picks_per_user)
                && allowed.contains(&p.division.clone().into())
        });
        picks = fit;
        fantasy_pick::Entity::delete_many()
            .filter(fantasy_pick::Column::Id.is_in(gone.iter().map(|p| p.id)))
            .exec(&txn)
            .await
            .map_err(db_error)?;
    }
    if !renumber && picks.iter().any(|p| p.pick_number > new.max_picks_per_user) {
        return Err(GenericError::Conflict(
            "Someone has a pick in a slot that would disappear. Remove it first",
        ));
    }
    if picks
        .iter()
        .any(|p| !allowed.contains(&p.division.clone().into()))
    {
        return Err(GenericError::Conflict(
            "Someone has a pick in a division that would disappear. Remove it first",
        ));
    }

    if renumber {
        let gone = crate::roster::renumber(&txn, picks, shared, new.max_picks_per_user, bench_size).await?;
        if !gone.is_empty() && !new.remove_picks {
            return Err(GenericError::Conflict(
                "Someone has more picks than there would be room for. Remove them first",
            ));
        }
        fantasy_pick::Entity::delete_many()
            .filter(fantasy_pick::Column::Id.is_in(gone))
            .exec(&txn)
            .await
            .map_err(db_error)?;
    }

    tournament.name = Set(name);
    tournament.owner = Set(new.owner_id);
    tournament.shared_slots = Set(shared);
    tournament.max_picks_per_user = Set(new.max_picks_per_user);
    tournament.bench_size = Set(bench_size);
    tournament.whole_roster = Set(whole_roster);
    tournament.update(&txn).await.map_err(db_error)?;

    let mut playing: HashMap<Division, i32> = fantasy_tournament_division::Entity::find()
        .filter(fantasy_tournament_division::Column::FantasyTournamentId.eq(id))
        .all(&txn)
        .await
        .map_err(db_error)?
        .into_iter()
        .filter_map(|d| Some((d.division.into(), d.playing?)))
        .collect();
    if whole_roster {
        let own = new.groups.iter().filter(|g| g.tournament_id == id);
        playing.extend(own.flat_map(|g| &g.places).map(|p| (p.division, p.count)));
    }
    fantasy_tournament_division::Entity::delete_many()
        .filter(fantasy_tournament_division::Column::FantasyTournamentId.eq(id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    fantasy_tournament_division::Entity::insert_many(divisions.iter().map(|d| {
        fantasy_tournament_division::ActiveModel {
            id: NotSet,
            fantasy_tournament_id: Set(id),
            division: Set(d.into()),
            playing: Set(playing.get(d).copied()),
        }
    }))
    .exec(&txn)
    .await
    .map_err(db_error)?;

    // An owner who is not in the tournament would not find it
    if find_member(&txn, id, new.owner_id).await?.is_none() {
        put_member(&txn, id, new.owner_id, InvitationStatus::Accepted).await?;
    }
    parts::sync(&txn, id).await?;
    refresh_bench(&txn, id).await?;
    commit(txn).await
}

/// Begins or ends having one roster for the main tournament and its parts, and
/// sets how many count in the parts.
async fn change_groups(
    txn: &DatabaseTransaction,
    main: &fantasy_tournament::Model,
    whole_roster: bool,
    new: &TournamentSettings,
) -> Result<()> {
    let old = whole::groups(txn, main).await?;
    let places = |groups: &[Group], id: i32| {
        let of = groups.iter().filter(|g| g.tournament_id == id);
        of.flat_map(|g| g.places.clone())
            .map(|p| (p.division, p.count))
            .collect::<HashMap<_, _>>()
    };
    let wanted = new.groups.iter().flat_map(|g| &g.places);
    if whole_roster && wanted.clone().any(|p| !(0..=MAX_PICKS).contains(&p.count)) {
        return Err(GenericError::BadRequest(
            "How many count must be between 0 and 50",
        ));
    }
    let begins = whole_roster && !main.whole_roster;
    let other_places = whole_roster
        && old.iter().any(|g| {
            let before = places(&old, g.tournament_id);
            places(&new.groups, g.tournament_id)
                .iter()
                .any(|(d, n)| before.get(d) != Some(n))
        });
    if whole_roster != main.whole_roster || other_places {
        for g in &old {
            let on = crate::exchange_windows::any_competitions_running(txn, g.tournament_id).await?;
            if on {
                return Err(GenericError::Conflict(
                    "A competition is being played. Change who counts when it is over",
                ));
            }
        }
    }
    let subs: Vec<i32> = old
        .iter()
        .map(|g| g.tournament_id)
        .filter(|t| *t != main.id)
        .collect();
    if begins {
        for sub in &subs {
            crate::draft::require_none(txn, *sub).await?;
        }
        let picks = fantasy_pick::Entity::delete_many()
            .filter(fantasy_pick::Column::FantasyTournamentId.is_in(subs.clone()))
            .exec(txn)
            .await
            .map_err(db_error)?;
        if picks.rows_affected > 0 && !new.remove_picks {
            return Err(GenericError::Conflict(
                "There are picks in the sub-tournaments. They have to be removed for one roster for all",
            ));
        }
        // They were about rosters that no longer are
        for sql in [
            "UPDATE bid SET status = 'withdrawn' WHERE status = 'open' AND fantasy_tournament_id = $1",
            "UPDATE trade_offer SET status = 'withdrawn' WHERE status = 'open' AND fantasy_tournament_id = $1",
            "DELETE FROM planned_draft WHERE fantasy_tournament_id = $1",
        ] {
            for sub in &subs {
                txn.execute(Statement::from_sql_and_values(
                    txn.get_database_backend(),
                    sql,
                    [(*sub).into()],
                ))
                .await
                .map_err(db_error)?;
            }
        }
    }
    if whole_roster {
        for sub in subs {
            for (division, count) in places(&new.groups, sub) {
                let division: sea_orm_active_enums::Division = division.into();
                fantasy_tournament_division::Entity::update_many()
                    .col_expr(fantasy_tournament_division::Column::Playing, Expr::value(count))
                    .filter(fantasy_tournament_division::Column::FantasyTournamentId.eq(sub))
                    .filter(fantasy_tournament_division::Column::Division.eq(division))
                    .exec(txn)
                    .await
                    .map_err(db_error)?;
            }
        }
    }
    Ok(())
}

/// Marks the picks in the last slots as benched, and no others.
async fn refresh_bench(db: &impl ConnectionTrait, tournament_id: i32) -> Result<()> {
    let limit = crate::get_tournament_bench_limit(db, tournament_id).await?;
    fantasy_pick::Entity::update_many()
        .col_expr(
            fantasy_pick::Column::Benched,
            Expr::col(fantasy_pick::Column::PickNumber).gt(limit),
        )
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(tournament_id))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

pub async fn delete_tournament(db: &DatabaseConnection, id: i32) -> Result<()> {
    let txn = begin(db).await?;
    let is_main = find_tournament(&txn, id).await?.parent_id.is_none();
    // Its computer players are nowhere else, but those of a part are in the others
    let computers = if is_main {
        crate::computer::show(&txn, id).await?.ids()
    } else {
        Vec::new()
    };
    delete_with_parts(&txn, id).await?;
    commit(txn).await?;
    for computer in computers {
        delete_user(db, 0, computer).await?;
    }
    Ok(())
}

pub(crate) async fn delete_with_parts(txn: &DatabaseTransaction, id: i32) -> Result<()> {
    crate::draft::require_not_in_main(txn, id).await?;
    for sub in parts::subs_of(txn, id).await? {
        delete_one_tournament(txn, sub.id).await?;
    }
    delete_one_tournament(txn, id).await?;
    crate::placeholder::delete_unused(txn).await
}

async fn delete_one_tournament(txn: &DatabaseTransaction, id: i32) -> Result<()> {
    use player_division_in_fantasy_tournament as player_division;
    player_trade::Entity::delete_many()
        .filter(player_trade::Column::FantasyTournamentId.eq(id))
        .exec(txn)
        .await
        .map_err(db_error)?;
    fantasy_pick::Entity::delete_many()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(id))
        .exec(txn)
        .await
        .map_err(db_error)?;
    user_score::Entity::delete_many()
        .filter(user_score::Column::FantasyTournamentId.eq(id))
        .exec(txn)
        .await
        .map_err(db_error)?;
    user_in_fantasy_tournament::Entity::delete_many()
        .filter(user_in_fantasy_tournament::Column::FantasyTournamentId.eq(id))
        .exec(txn)
        .await
        .map_err(db_error)?;
    // A player's division is stored once, with the first tournament that knew the
    // player, but every tournament reads it. Hand it over instead of losing it.
    let other = fantasy_tournament::Entity::find()
        .filter(fantasy_tournament::Column::Id.ne(id))
        .one(txn)
        .await
        .map_err(db_error)?;
    let belongs_here = player_division::Column::FantasyTournamentId.eq(id);
    if let Some(other) = other {
        player_division::Entity::update_many()
            .col_expr(
                player_division::Column::FantasyTournamentId,
                Expr::value(other.id),
            )
            .filter(belongs_here)
            .exec(txn)
            .await
            .map_err(db_error)?;
    } else {
        player_division::Entity::delete_many()
            .filter(belongs_here)
            .exec(txn)
            .await
            .map_err(db_error)?;
    }
    // Divisions and links to competitions follow by cascade
    fantasy_tournament::Entity::delete_by_id(id)
        .exec(txn)
        .await
        .map_err(db_error)?;
    Ok(())
}

async fn put_member(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    user_id: i32,
    status: InvitationStatus,
) -> Result<()> {
    let status = Set(status.into());
    if let Some(member) = find_member(db, tournament_id, user_id).await? {
        let mut member = member.into_active_model();
        member.invitation_status = status;
        member.update(db).await.map_err(db_error)?;
    } else {
        user_in_fantasy_tournament::ActiveModel {
            id: NotSet,
            user_id: Set(user_id),
            fantasy_tournament_id: Set(tournament_id),
            invitation_status: status,
        }
        .insert(db)
        .await
        .map_err(|e| unique_or(e, "The user is already in this tournament"))?;
    }
    Ok(())
}

/// Adds someone to a tournament, or changes their answer to the invitation.
pub async fn set_member(db: &DatabaseConnection, tournament_id: i32, member: SetMember) -> Result<()> {
    find_tournament(db, tournament_id).await?;
    find_user(db, member.user_id).await?;
    let txn = begin(db).await?;
    parts::require_main(&txn, tournament_id).await?;
    put_member(&txn, tournament_id, member.user_id, member.status).await?;
    parts::sync(&txn, tournament_id).await?;
    commit(txn).await
}

pub async fn remove_member(db: &DatabaseConnection, tournament_id: i32, user_id: i32) -> Result<()> {
    let txn = begin(db).await?;
    if find_tournament(&txn, tournament_id).await?.owner == user_id {
        return Err(GenericError::Conflict(
            "The owner cannot be removed. Choose a new owner first",
        ));
    }
    parts::require_main(&txn, tournament_id).await?;
    require_member(&txn, tournament_id, user_id).await?;
    let mut all = vec![tournament_id];
    all.extend(parts::subs_of(&txn, tournament_id).await?.iter().map(|t| t.id));
    fantasy_pick::Entity::delete_many()
        .filter(fantasy_pick::Column::FantasyTournamentId.is_in(all.clone()))
        .filter(fantasy_pick::Column::User.eq(user_id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    user_score::Entity::delete_many()
        .filter(user_score::Column::FantasyTournamentId.is_in(all.clone()))
        .filter(user_score::Column::User.eq(user_id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    user_in_fantasy_tournament::Entity::delete_many()
        .filter(user_in_fantasy_tournament::Column::FantasyTournamentId.is_in(all.clone()))
        .filter(user_in_fantasy_tournament::Column::UserId.eq(user_id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    commit(txn).await
}

/// Sets a pick at any time, whatever the trading window says.
pub async fn set_pick(db: &DatabaseConnection, tournament_id: i32, pick: SetPick) -> Result<()> {
    let txn = begin(db).await?;
    let tournament = find_tournament(&txn, tournament_id).await?;
    whole::require_own(&txn, tournament_id).await?;
    require_member(&txn, tournament_id, pick.user_id).await?;
    crate::draft::require_none(&txn, tournament_id).await?;
    if !(1..=tournament.max_picks_per_user).contains(&pick.slot) {
        return Err(GenericError::BadRequest("There is no such slot"));
    }
    // The player decides the division when it does not matter for the slot
    let pick_division = if tournament.shared_slots {
        if !crate::player_exists(&txn, pick.pdga_number).await {
            return Err(GenericError::BadRequest(UNKNOWN_PLAYER));
        }
        crate::divisions::for_player(&txn, pick.pdga_number, tournament_id).await?[0]
    } else {
        pick.division
    };
    let division: sea_orm_active_enums::Division = pick_division.into();
    let has_division = fantasy_tournament_division::Entity::find()
        .filter(
            fantasy_tournament_division::Column::FantasyTournamentId
                .is_in(whole::ids(&txn, tournament_id).await?),
        )
        .filter(fantasy_tournament_division::Column::Division.eq(division))
        .one(&txn)
        .await
        .map_err(db_error)?;
    if has_division.is_none() {
        return Err(GenericError::BadRequest(
            "The tournament does not have this division",
        ));
    }
    if !crate::player_exists(&txn, pick.pdga_number).await {
        return Err(GenericError::BadRequest(UNKNOWN_PLAYER));
    }
    let taken = fantasy_pick::Entity::find()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(tournament_id))
        .filter(fantasy_pick::Column::Player.eq(pick.pdga_number))
        .filter(fantasy_pick::Column::User.ne(pick.user_id))
        .one(&txn)
        .await
        .map_err(db_error)?;
    if taken.is_some() {
        return Err(GenericError::Conflict(
            "Someone else in the tournament has this player",
        ));
    }
    FantasyPick {
        slot: pick.slot,
        pdga_number: pick.pdga_number,
        name: None,
        benched: false,
        division: None,
    }
    .change_or_insert(&txn, pick.user_id, tournament_id, pick_division)
    .await?;
    refresh_bench(&txn, tournament_id).await?;
    commit(txn).await
}

const UNKNOWN_PLAYER: &str = "No such player. Players are known once a competition they play in is added";

pub async fn remove_pick(db: &DatabaseConnection, tournament_id: i32, pick_id: i32) -> Result<()> {
    crate::draft::require_none(db, tournament_id).await?;
    fantasy_pick::Entity::delete_many()
        .filter(fantasy_pick::Column::FantasyTournamentId.eq(tournament_id))
        .filter(fantasy_pick::Column::Id.eq(pick_id))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

pub async fn update_competition(db: &DatabaseConnection, id: i32, new: CompetitionSettings) -> Result<()> {
    let mut competition = competition::Entity::find_by_id(id)
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::BadRequest("No such competition"))?
        .into_active_model();
    competition.name = Set(checked_name(&new.name)?);
    competition.level = Set(new.level.into());
    competition.status = Set(new.status.into());
    competition.start_date = Set(new.start_date);
    if competition
        .end_date
        .as_ref()
        .is_some_and(|end| end < new.start_date)
    {
        competition.end_date = Set(None);
    }
    // The trading windows are counted from the end, so only a finished competition has one
    competition.ended_at = Set(match new.status {
        CompetitionStatus::Finished => new.ended_at.or_else(|| Some(Utc::now().fixed_offset())),
        _ => None,
    });
    competition.update(db).await.map_err(db_error)?;
    Ok(())
}

pub(crate) async fn require_competition(
    db: &impl ConnectionTrait,
    tournament_id: i32,
    id: i32,
) -> Result<()> {
    competition_in_fantasy_tournament::Entity::find()
        .filter(competition_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
        .filter(competition_in_fantasy_tournament::Column::CompetitionId.eq(id))
        .one(db)
        .await
        .map_err(db_error)?
        .map(|_| ())
        .ok_or(GenericError::BadRequest(
            "The competition is not in this tournament",
        ))
}

/// Takes a competition and its scores out of one tournament.
pub async fn remove_competition(db: &DatabaseConnection, tournament_id: i32, id: i32) -> Result<()> {
    let txn = begin(db).await?;
    require_competition(&txn, tournament_id, id).await?;
    user_score::Entity::delete_many()
        .filter(user_score::Column::FantasyTournamentId.eq(tournament_id))
        .filter(user_score::Column::CompetitionId.eq(id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    competition_in_fantasy_tournament::Entity::delete_many()
        .filter(competition_in_fantasy_tournament::Column::FantasyTournamentId.eq(tournament_id))
        .filter(competition_in_fantasy_tournament::Column::CompetitionId.eq(id))
        .exec(&txn)
        .await
        .map_err(db_error)?;
    crate::placeholder::delete_unused(&txn).await?;
    commit(txn).await
}

/// Fetches the results from PDGA and scores the picks as they are now. Scores
/// set by an admin stay.
pub async fn recalculate(db: &DatabaseConnection, tournament_id: i32, id: i32) -> Result<()> {
    require_competition(db, tournament_id, id).await?;
    if crate::placeholder::is_placeholder(id) {
        return Err(GenericError::BadRequest(
            "Connect the placeholder to its PDGA event first",
        ));
    }
    let info =
        CompetitionInfo::from_web(id as u32, &crate::divisions::of_competition(db, id, None).await?).await?;
    let txn = begin(db).await?;
    info.save_round_scores(&txn).await?;
    info.save_user_scores(&txn, tournament_id as u32).await?;
    commit(txn).await
}

/// Sets what a player gave a participant in a competition, for good.
pub async fn set_score(db: &DatabaseConnection, tournament_id: i32, new: SetScore) -> Result<()> {
    let txn = begin(db).await?;
    require_member(&txn, tournament_id, new.user_id).await?;
    require_competition(&txn, tournament_id, new.competition_id).await?;
    if !crate::player_exists(&txn, new.pdga_number).await {
        return Err(GenericError::BadRequest(UNKNOWN_PLAYER));
    }
    let old = user_score::Entity::find()
        .filter(user_score::Column::FantasyTournamentId.eq(tournament_id))
        .filter(user_score::Column::CompetitionId.eq(new.competition_id))
        .filter(user_score::Column::PdgaNumber.eq(new.pdga_number))
        .filter(user_score::Column::User.eq(new.user_id))
        .one(&txn)
        .await
        .map_err(db_error)?;
    if let Some(old) = old {
        let mut score = old.into_active_model();
        score.score = Set(new.score);
        score.manual = Set(true);
        score.update(&txn).await.map_err(db_error)?;
    } else {
        user_score::ActiveModel {
            id: NotSet,
            user: Set(new.user_id),
            fantasy_tournament_id: Set(tournament_id),
            score: Set(new.score),
            competition_id: Set(new.competition_id),
            pdga_number: Set(new.pdga_number),
            manual: Set(true),
            placement: Set(None),
            tied_with: Set(None),
            multiplier: NotSet,
            bonus: NotSet,
        }
        .insert(&txn)
        .await
        .map_err(db_error)?;
    }
    commit(txn).await
}

pub async fn remove_score(db: &DatabaseConnection, tournament_id: i32, score_id: i32) -> Result<()> {
    user_score::Entity::delete_many()
        .filter(user_score::Column::FantasyTournamentId.eq(tournament_id))
        .filter(user_score::Column::Id.eq(score_id))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}
