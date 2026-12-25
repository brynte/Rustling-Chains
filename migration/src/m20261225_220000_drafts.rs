use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// `known_player` is who can be picked, also before they have played in a
/// competition here. `draft.state` is JSON, see `service::draft_rules`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE TABLE known_player (
                    pdga_number integer PRIMARY KEY REFERENCES player (pdga_number) ON DELETE CASCADE,
                    division division NOT NULL,
                    rating integer,
                    updated_at timestamptz NOT NULL
                );
                -- When all of them had been read from PDGA
                CREATE TABLE known_players_read (at timestamptz PRIMARY KEY);
                CREATE TABLE draft (
                    fantasy_tournament_id integer PRIMARY KEY
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    state text NOT NULL,
                    in_progress boolean NOT NULL,
                    deadline timestamptz
                );
                CREATE TABLE draft_wish (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    players text NOT NULL,
                    PRIMARY KEY (fantasy_tournament_id, user_id)
                );
                ALTER TABLE "user" ADD COLUMN email_draft boolean NOT NULL DEFAULT true;
                "#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"DROP TABLE draft_wish; DROP TABLE draft; DROP TABLE known_players_read; DROP TABLE known_player;
                ALTER TABLE "user" DROP COLUMN email_draft;"#,
            )
            .await?;
        Ok(())
    }
}
