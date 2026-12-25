use sea_orm::entity::prelude::*;

use super::sea_orm_active_enums::Division;

/// When the players of a division were read from the last year's big events.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "division_read")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub division: Division,
    pub at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
