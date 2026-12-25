use sea_orm::entity::prelude::*;

use super::sea_orm_active_enums::Division;

/// A player who can be picked, with the rating of their latest big event.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "known_player")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub pdga_number: i32,
    /// The same player can be in several
    #[sea_orm(primary_key, auto_increment = false)]
    pub division: Division,
    pub rating: Option<i32>,
    pub updated_at: DateTimeWithTimeZone,
    /// In the last year's big events
    pub starts: i32,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
