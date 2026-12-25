use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The upcoming events at PDGA as JSON, see `service::calendar`. There is at
/// most one row.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE saved_calendar (
                    id integer PRIMARY KEY CHECK (id = 1),
                    events text NOT NULL,
                    fetched_at timestamptz NOT NULL
                )",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE saved_calendar")
            .await?;
        Ok(())
    }
}
