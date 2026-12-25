use sea_orm::entity::prelude::*;

#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "season_part")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    pub fantasy_tournament_id: i32,
    pub name: String,
    pub starts_on: Date,
    pub qualifiers: Option<i32>,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
