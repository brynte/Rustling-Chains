use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// What users have written to themselves about players they want in a draft.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE TABLE draft_note (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    pdga_number integer NOT NULL REFERENCES player (pdga_number) ON DELETE CASCADE,
                    text text NOT NULL,
                    PRIMARY KEY (fantasy_tournament_id, user_id, pdga_number)
                );
                "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE draft_note")
            .await?;
        Ok(())
    }
}
