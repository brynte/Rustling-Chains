use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Changes of the participants' scores, see `service::live`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"CREATE TABLE score_change (
                    id serial PRIMARY KEY,
                    fantasy_tournament_id integer NOT NULL REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    competition_id integer NOT NULL REFERENCES competition (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    pdga_number integer NOT NULL,
                    score_before integer NOT NULL,
                    score_after integer NOT NULL,
                    at timestamptz NOT NULL
                );
                CREATE INDEX score_change_tournament ON score_change (fantasy_tournament_id, at)"#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE score_change")
            .await?;
        Ok(())
    }
}
