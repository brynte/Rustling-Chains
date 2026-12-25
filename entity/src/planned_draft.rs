use sea_orm::entity::prelude::*;

/// A draft that is to start by itself. `settings` is JSON.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "planned_draft")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub fantasy_tournament_id: i32,
    pub starts_at: DateTimeWithTimeZone,
    #[sea_orm(column_type = "Text")]
    pub settings: String,
    pub reminded: bool,
    /// Why it could not start. It is not tried again
    #[sea_orm(column_type = "Text", nullable)]
    pub problem: Option<String>,
    /// Otherwise it waits for the owner
    pub automatic: bool,
    /// That it is time, when it waits
    pub owner_told: bool,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
