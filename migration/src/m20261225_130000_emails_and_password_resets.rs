use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Accounts from before this have no address until their user enters one.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                ALTER TABLE "user" ADD COLUMN email text;
                CREATE UNIQUE INDEX user_email_lower_unique ON "user" (LOWER(email));
                CREATE TABLE password_reset (
                    token_hash text PRIMARY KEY,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    created_at timestamptz NOT NULL
                );
                "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(r#"DROP TABLE password_reset; ALTER TABLE "user" DROP COLUMN email;"#)
            .await?;
        Ok(())
    }
}
