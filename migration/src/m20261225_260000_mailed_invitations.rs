use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Invitations sent by e-mail, see `service::invitation`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"CREATE TABLE invitation (
                    id serial PRIMARY KEY,
                    token_hash text NOT NULL UNIQUE,
                    fantasy_tournament_id integer NOT NULL REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    email text NOT NULL,
                    invited_by integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    created_at timestamptz NOT NULL,
                    open boolean NOT NULL
                )"#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE invitation")
            .await?;
        Ok(())
    }
}
