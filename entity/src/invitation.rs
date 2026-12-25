use sea_orm::entity::prelude::*;

/// An invitation to a tournament that was sent by e-mail.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel, Eq)]
#[sea_orm(table_name = "invitation")]
pub struct Model {
    #[sea_orm(primary_key)]
    pub id: i32,
    #[sea_orm(column_type = "Text", unique)]
    pub token_hash: String,
    pub fantasy_tournament_id: i32,
    #[sea_orm(column_type = "Text")]
    pub email: String,
    pub invited_by: i32,
    pub created_at: DateTimeWithTimeZone,
    /// Until it is used or withdrawn. Closed ones are kept a while to count the mails
    pub open: bool,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}

impl ActiveModelBehavior for ActiveModel {}
