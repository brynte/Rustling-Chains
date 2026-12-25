use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// A tournament can be a part of another one.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE fantasy_tournament
                 ADD COLUMN parent_id integer REFERENCES fantasy_tournament(id);
                 CREATE INDEX fantasy_tournament_parent ON fantasy_tournament (parent_id);",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("ALTER TABLE fantasy_tournament DROP COLUMN parent_id;")
            .await?;
        Ok(())
    }
}
