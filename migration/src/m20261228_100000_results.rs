use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Results hole by hole, and how each user wants to see results.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE TABLE round_card (
                    competition_id integer NOT NULL REFERENCES competition (id) ON DELETE CASCADE,
                    round integer NOT NULL,
                    division text NOT NULL,
                    -- The course and everybody's holes, as JSON
                    card text NOT NULL,
                    updated_at timestamptz NOT NULL,
                    PRIMARY KEY (competition_id, round, division)
                );
                -- The last day whose results are shown, or null for all
                ALTER TABLE "user" ADD COLUMN results_until date;
                -- Whether results open before the first hole and not live
                ALTER TABLE "user" ADD COLUMN results_from_start boolean NOT NULL DEFAULT false;
                "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                DROP TABLE round_card;
                ALTER TABLE "user" DROP COLUMN results_until;
                ALTER TABLE "user" DROP COLUMN results_from_start;
                "#,
            )
            .await?;
        Ok(())
    }
}
