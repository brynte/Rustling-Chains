use sea_orm::entity::prelude::*;

/// Something a user should know about one of their tournaments.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "notification")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub user_id: i32,
    pub fantasy_tournament_id: i32,
    /// What it is about; a user gets each only once
    pub key: String,
    pub title: String,
    pub body: String,
    pub created_at: DateTimeWithTimeZone,
    pub read: bool,
    /// Still to be sent by e-mail
    pub mail: bool,
    /// Still to be pushed to the user's phones
    pub push: bool,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
