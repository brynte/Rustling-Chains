use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Lets each tournament have its own points (as JSON; none means the standard
/// ones), and keeps the placement behind each score, so that the scores can be
/// counted again when the points change.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE fantasy_tournament ADD COLUMN scoring text;
                 ALTER TABLE user_competition_score_in_fantasy_tournament
                 ADD COLUMN placement integer, ADD COLUMN tied_with integer;",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE fantasy_tournament DROP COLUMN scoring;
                 ALTER TABLE user_competition_score_in_fantasy_tournament
                 DROP COLUMN placement, DROP COLUMN tied_with;",
            )
            .await?;
        Ok(())
    }
}
