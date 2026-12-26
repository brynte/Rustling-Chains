use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Messages from the admins that pop up for every user, see `service::broadcast`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE TABLE broadcast (
                    id serial PRIMARY KEY,
                    title text NOT NULL,
                    text text NOT NULL,
                    created_at timestamptz NOT NULL DEFAULT now()
                );
                -- Who has closed it
                CREATE TABLE broadcast_seen (
                    broadcast_id integer NOT NULL REFERENCES broadcast (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    at timestamptz NOT NULL DEFAULT now(),
                    PRIMARY KEY (broadcast_id, user_id)
                );
                "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE broadcast_seen, broadcast")
            .await?;
        Ok(())
    }
}
