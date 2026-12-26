use sea_orm::entity::prelude::*;

/// Where a disc golfer is right now in one of the rankings at StatMando.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "ranking")]
pub struct Model {
    /// What the ranking is called in the address of its page
    #[sea_orm(primary_key, auto_increment = false, column_type = "Text")]
    pub list: String,
    /// MPO or FPO
    #[sea_orm(primary_key, auto_increment = false, column_type = "Text")]
    pub division: String,
    /// The name of the page at StatMando
    #[sea_orm(primary_key, auto_increment = false, column_type = "Text")]
    pub player: String,
    pub place: i32,
    #[sea_orm(column_type = "Double")]
    pub points: f64,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
