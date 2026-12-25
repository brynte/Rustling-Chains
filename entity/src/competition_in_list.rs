use super::sea_orm_active_enums::CompetitionLevel;
use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "competition_in_list")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub list_id: i32,
    /// None when it is not in PDGA's calendar yet
    pub event_id: Option<i32>,
    #[sea_orm(column_type = "Text")]
    pub name: String,
    pub level: CompetitionLevel,
    pub start_date: Date,
    pub end_date: Option<Date>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
