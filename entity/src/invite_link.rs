use sea_orm::entity::prelude::*;

/// A link that anyone can use to be invited, until it is turned off. The token
/// is readable, because the owner can copy the link again.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "invite_link")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub fantasy_tournament_id: i32,
    #[sea_orm(column_type = "Text", unique)]
    pub token: String,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
