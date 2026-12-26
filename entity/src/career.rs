use sea_orm::entity::prelude::*;

/// A disc golfer's events according to StatMando.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "career")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub pdga_number: i32,
    /// The name of their page; none when StatMando does not have them
    #[sea_orm(column_type = "Text", nullable)]
    pub page: Option<String>,
    /// As JSON
    #[sea_orm(column_type = "Text")]
    pub events: String,
    pub fetched_at: DateTimeWithTimeZone,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
