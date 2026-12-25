use sea_orm::entity::prelude::*;

/// A player's score for a participant was changed by new results.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "score_change")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub fantasy_tournament_id: i32,
    pub competition_id: i32,
    pub user_id: i32,
    pub pdga_number: i32,
    pub score_before: i32,
    pub score_after: i32,
    pub at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
