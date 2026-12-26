//! Sub-tournaments: parts of a tournament with their own competitions, picks,
//! points and standings. A part is a tournament of its own in the database. Its
//! owner and participants always follow the main tournament's.

use crate::admin::{begin, checked_name, commit, db_error, delete_with_parts, MAX_PICKS};
use crate::dto::CreateTournament;
use crate::error::GenericError;
use crate::rules;
use entity::{fantasy_tournament, fantasy_tournament_division};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder,
    Statement,
};
use serde::Serialize;

type Result<T> = std::result::Result<T, GenericError>;

#[derive(Serialize, JsonSchema, Debug)]
pub struct Part {
    id: i32,
    name: String,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Parts {
    main: Part,
    subs: Vec<Part>,
    /// The main tournament's roster is for all of them
    whole_roster: bool,
}

impl From<fantasy_tournament::Model> for Part {
    fn from(t: fantasy_tournament::Model) -> Self {
        Self {
            id: t.id,
            name: t.name,
        }
    }
}

async fn find(db: &impl ConnectionTrait, id: i32) -> Result<fantasy_tournament::Model> {
    fantasy_tournament::Entity::find_by_id(id)
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::NotFound("No such tournament"))
}

pub(crate) async fn subs_of(db: &impl ConnectionTrait, id: i32) -> Result<Vec<fantasy_tournament::Model>> {
    fantasy_tournament::Entity::find()
        .filter(fantasy_tournament::Column::ParentId.eq(id))
        .order_by_asc(fantasy_tournament::Column::Id)
        .all(db)
        .await
        .map_err(db_error)
}

/// The main tournament and its parts, whichever of them is asked about.
pub async fn show(db: &impl ConnectionTrait, id: i32) -> Result<Parts> {
    let mut main = find(db, id).await?;
    if let Some(parent) = main.parent_id {
        main = find(db, parent).await?;
    }
    let subs = subs_of(db, main.id).await?;
    Ok(Parts {
        whole_roster: main.whole_roster,
        main: main.into(),
        subs: subs.into_iter().map(Part::from).collect(),
    })
}

/// Participants are handled in the main tournament only.
pub async fn require_main(db: &impl ConnectionTrait, id: i32) -> Result<()> {
    if find(db, id).await?.parent_id.is_some() {
        return Err(GenericError::BadRequest(
            "A sub-tournament has the same participants as its main tournament. Change them there",
        ));
    }
    Ok(())
}

/// Gives the parts the owner and participants of the main tournament. Those who
/// have left are removed by `admin::remove_member`.
pub async fn sync(db: &impl ConnectionTrait, main_id: i32) -> Result<()> {
    for sql in [
        r#"INSERT INTO user_in_fantasy_tournament (user_id, fantasy_tournament_id, invitation_status)
           SELECT m.user_id, t.id, m.invitation_status
           FROM user_in_fantasy_tournament m
           JOIN fantasy_tournament t ON t.parent_id = m.fantasy_tournament_id
           WHERE m.fantasy_tournament_id = $1
           ON CONFLICT (user_id, fantasy_tournament_id)
           DO UPDATE SET invitation_status = EXCLUDED.invitation_status"#,
        r#"UPDATE fantasy_tournament sub SET owner = main.owner
           FROM fantasy_tournament main
           WHERE sub.parent_id = main.id AND main.id = $1"#,
    ] {
        db.execute(Statement::from_sql_and_values(
            db.get_database_backend(),
            sql,
            [main_id.into()],
        ))
        .await
        .map_err(db_error)?;
    }
    Ok(())
}

/// Starts with the main tournament's points.
pub async fn create(db: &DatabaseConnection, main_id: i32, new: CreateTournament) -> Result<()> {
    let name = checked_name(&new.name)?;
    let picks = new.max_picks_per_user.unwrap_or(3);
    let bench = new.amount_in_bench.unwrap_or(0);
    if !(1..=MAX_PICKS).contains(&picks) {
        return Err(GenericError::BadRequest(
            "Picks per player must be between 1 and 50",
        ));
    }
    if !(0..picks).contains(&bench) {
        return Err(GenericError::BadRequest(
            "The bench must be smaller than the number of picks",
        ));
    }
    let divisions = crate::divisions::checked(&new.divisions)?;

    let txn = begin(db).await?;
    let main = find(&txn, main_id).await?;
    if main.parent_id.is_some() {
        return Err(GenericError::BadRequest(
            "A sub-tournament cannot have its own sub-tournaments",
        ));
    }
    let sub_rules = rules::for_sub(&main)?;
    let sub = fantasy_tournament::ActiveModel {
        id: NotSet,
        name: Set(name),
        owner: Set(main.owner),
        max_picks_per_user: Set(picks),
        bench_size: Set(bench),
        shared_slots: Set(new.shared_slots),
        scoring: Set(main.scoring),
        parent_id: Set(Some(main_id)),
        // What is only for the main tournament's own standings is not taken over
        rules: Set(sub_rules),
        ..Default::default()
    }
    .insert(&txn)
    .await
    .map_err(db_error)?;
    fantasy_tournament_division::Entity::insert_many(divisions.iter().map(|d| {
        fantasy_tournament_division::ActiveModel {
            id: NotSet,
            fantasy_tournament_id: Set(sub.id),
            division: Set(d.into()),
            playing: Set(new
                .places
                .iter()
                .find(|p| p.division == *d)
                .map(|p| p.count.clamp(0, MAX_PICKS))),
        }
    }))
    .exec(&txn)
    .await
    .map_err(db_error)?;
    sync(&txn, main_id).await?;
    commit(txn).await
}

pub async fn remove(db: &DatabaseConnection, main_id: i32, sub_id: i32) -> Result<()> {
    let txn = begin(db).await?;
    if find(&txn, sub_id).await?.parent_id != Some(main_id) {
        return Err(GenericError::BadRequest("No such sub-tournament"));
    }
    delete_with_parts(&txn, sub_id).await?;
    commit(txn).await
}
