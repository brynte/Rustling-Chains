use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Side games, matches, eliminations, players kept between seasons, and
/// notifications that are pushed to phones.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE TABLE side_entry (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    competition_id integer NOT NULL REFERENCES competition (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    game text NOT NULL,
                    -- What was chosen, as JSON
                    choice text NOT NULL,
                    made_at timestamptz NOT NULL,
                    PRIMARY KEY (fantasy_tournament_id, competition_id, user_id, game)
                );
                CREATE TABLE side_score (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    competition_id integer NOT NULL REFERENCES competition (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    game text NOT NULL,
                    score integer NOT NULL,
                    PRIMARY KEY (fantasy_tournament_id, competition_id, user_id, game)
                );
                CREATE TABLE match_pair (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    competition_id integer NOT NULL REFERENCES competition (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    -- None for the one who has no opponent this time
                    opponent integer REFERENCES "user" (id) ON DELETE SET NULL,
                    PRIMARY KEY (fantasy_tournament_id, competition_id, user_id)
                );
                CREATE TABLE elimination (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    competition_id integer NOT NULL REFERENCES competition (id) ON DELETE CASCADE,
                    at timestamptz NOT NULL,
                    PRIMARY KEY (fantasy_tournament_id, user_id)
                );
                CREATE TABLE keeper (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    pdga_number integer NOT NULL,
                    -- Kept from an ended season, and the round it costs in the next draft
                    settled boolean NOT NULL DEFAULT false,
                    round integer,
                    -- What the player cost in an auction
                    price integer,
                    PRIMARY KEY (fantasy_tournament_id, pdga_number)
                );
                CREATE TABLE push_subscription (
                    id serial PRIMARY KEY,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    endpoint text NOT NULL UNIQUE,
                    p256dh text NOT NULL,
                    auth text NOT NULL,
                    created_at timestamptz NOT NULL
                );
                -- When the computer plays for someone
                CREATE TABLE autopilot (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    from_day date NOT NULL,
                    to_day date NOT NULL,
                    PRIMARY KEY (fantasy_tournament_id, user_id),
                    CHECK (from_day <= to_day)
                );
                ALTER TABLE "user" ADD COLUMN computer boolean NOT NULL DEFAULT false;
                ALTER TABLE user_competition_score_in_fantasy_tournament
                    ADD COLUMN bonus integer NOT NULL DEFAULT 0;
                -- The server's own key, made the first time it is needed
                CREATE TABLE push_key (
                    id integer PRIMARY KEY CHECK (id = 1),
                    private_key text NOT NULL
                );
                ALTER TABLE notification ADD COLUMN push boolean NOT NULL DEFAULT false;
                ALTER TABLE fantasy_tournament ADD COLUMN guillotine_since timestamptz;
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
                ALTER TABLE fantasy_tournament DROP COLUMN guillotine_since;
                ALTER TABLE notification DROP COLUMN push;
                ALTER TABLE user_competition_score_in_fantasy_tournament DROP COLUMN bonus;
                ALTER TABLE "user" DROP COLUMN computer;
                DROP TABLE autopilot;
                DROP TABLE push_key, push_subscription, keeper, elimination, match_pair, side_score,
                    side_entry;
                "#,
            )
            .await?;
        Ok(())
    }
}
