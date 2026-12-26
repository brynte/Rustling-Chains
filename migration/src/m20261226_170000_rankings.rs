use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The other rankings at StatMando, see `service::rankings`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE ranking (
                    list text NOT NULL,
                    division text NOT NULL,
                    player text NOT NULL,
                    place integer NOT NULL,
                    points double precision NOT NULL,
                    PRIMARY KEY (list, division, player)
                );
                CREATE INDEX ON ranking (player);",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE ranking")
            .await?;
        Ok(())
    }
}
