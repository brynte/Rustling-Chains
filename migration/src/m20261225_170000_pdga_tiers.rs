use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Levels for the tiers that PDGA has below the big series.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        for level in ["ATier", "BTier", "CTier", "League"] {
            manager
                .get_connection()
                .execute_unprepared(&format!(
                    "ALTER TYPE competition_level ADD VALUE IF NOT EXISTS '{level}';"
                ))
                .await?;
        }
        Ok(())
    }

    /// Postgres cannot take a value out of an enum, and an unused one does no harm.
    async fn down(&self, _manager: &SchemaManager) -> Result<(), DbErr> {
        Ok(())
    }
}
