use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// A tournament's link to share, see `service::invitation`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE invite_link (
                    fantasy_tournament_id integer PRIMARY KEY REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    token text NOT NULL UNIQUE
                )",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE invite_link")
            .await?;
        Ok(())
    }
}
