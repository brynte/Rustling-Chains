use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Whether a planned draft starts by itself or waits for the owner.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE planned_draft
                    ADD COLUMN automatic boolean NOT NULL DEFAULT true,
                    ADD COLUMN owner_told boolean NOT NULL DEFAULT false",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("ALTER TABLE planned_draft DROP COLUMN automatic, DROP COLUMN owner_told")
            .await?;
        Ok(())
    }
}
