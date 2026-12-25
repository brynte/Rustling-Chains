use sea_orm::entity::prelude::*;

/// The latest draft of a tournament. `state` is JSON.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "draft")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub fantasy_tournament_id: i32,
    pub state: String,
    pub in_progress: bool,
    pub deadline: Option<DateTimeWithTimeZone>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
