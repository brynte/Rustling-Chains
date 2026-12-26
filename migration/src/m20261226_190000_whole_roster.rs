use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// One roster for a main tournament and its sub-tournaments.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE fantasy_tournament ADD COLUMN whole_roster boolean NOT NULL DEFAULT false;
                ALTER TABLE fantasy_tournament_division ADD COLUMN playing integer;",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE fantasy_tournament DROP COLUMN whole_roster;
                ALTER TABLE fantasy_tournament_division DROP COLUMN playing;",
            )
            .await?;
        Ok(())
    }
}
