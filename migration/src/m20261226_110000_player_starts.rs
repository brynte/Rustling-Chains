use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// In how many of the last year's big events a player has started. The players
/// are read again at once, instead of on the next Tuesday.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE known_player ADD COLUMN starts integer NOT NULL DEFAULT 0;
                 DELETE FROM known_players_read;",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("ALTER TABLE known_player DROP COLUMN starts")
            .await?;
        Ok(())
    }
}
