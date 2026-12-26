use sea_orm::entity::prelude::*;

/// Where a disc golfer is, or ended, in the DGPT World Standings of a season.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "dgpt_standing")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub season: i32,
    /// MPO or FPO
    #[sea_orm(primary_key, auto_increment = false, column_type = "Text")]
    pub division: String,
    /// The PDGA number, or the name of the page at StatMando
    #[sea_orm(primary_key, auto_increment = false, column_type = "Text")]
    pub player: String,
    pub place: i32,
    #[sea_orm(column_type = "Double")]
    pub points: f64,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
