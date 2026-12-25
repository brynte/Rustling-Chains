use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Drafts that start by themselves, see `service::draft_plan`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE planned_draft (
                    fantasy_tournament_id integer PRIMARY KEY REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    starts_at timestamptz NOT NULL,
                    settings text NOT NULL,
                    reminded boolean NOT NULL,
                    problem text
                )",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE planned_draft")
            .await?;
        Ok(())
    }
}
