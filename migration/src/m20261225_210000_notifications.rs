use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// `key` says what a notification is about, so that nobody gets it twice.
/// `mail` is true until it has been sent by e-mail to those who want that.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE TABLE notification (
                    id serial PRIMARY KEY,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    key text NOT NULL,
                    title text NOT NULL,
                    body text NOT NULL,
                    created_at timestamptz NOT NULL,
                    read boolean NOT NULL DEFAULT false,
                    mail boolean NOT NULL,
                    UNIQUE (user_id, key)
                );
                ALTER TABLE "user"
                    ADD COLUMN email_window boolean NOT NULL DEFAULT true,
                    ADD COLUMN email_roster boolean NOT NULL DEFAULT true;
                "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"DROP TABLE notification;
                ALTER TABLE "user" DROP COLUMN email_window, DROP COLUMN email_roster;"#,
            )
            .await?;
        Ok(())
    }
}
