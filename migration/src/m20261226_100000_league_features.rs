use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Captains and jokers, points for holes, parts of the season, bids, trades
/// between participants, who is registered for competitions, chat and notices.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE TABLE past_season (
                    id serial PRIMARY KEY,
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    name text NOT NULL,
                    ended_at timestamptz NOT NULL,
                    -- The standings when it ended, as JSON
                    standings text NOT NULL
                );
                CREATE TABLE season_part (
                    id serial PRIMARY KEY,
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    name text NOT NULL,
                    starts_on date NOT NULL,
                    -- How many go on to it, when it is a round of the playoffs
                    qualifiers integer,
                    UNIQUE (fantasy_tournament_id, starts_on)
                );
                ALTER TABLE fantasy_tournament
                    ADD COLUMN rules text,
                    ADD COLUMN notice text,
                    ADD COLUMN notice_at timestamptz,
                    ADD COLUMN bids_decided_at timestamptz;
                ALTER TABLE competition_in_fantasy_tournament
                    ADD COLUMN season_id integer REFERENCES past_season (id) ON DELETE SET NULL;
                ALTER TABLE user_competition_score_in_fantasy_tournament
                    ADD COLUMN multiplier integer NOT NULL DEFAULT 100;
                ALTER TABLE "user"
                    ADD COLUMN email_deals boolean NOT NULL DEFAULT true,
                    ADD COLUMN email_report boolean NOT NULL DEFAULT true,
                    ADD COLUMN calendar_token text UNIQUE;

                CREATE TABLE hole_result (
                    competition_id integer NOT NULL REFERENCES competition (id) ON DELETE CASCADE,
                    pdga_number integer NOT NULL,
                    counts text NOT NULL,
                    PRIMARY KEY (competition_id, pdga_number)
                );
                CREATE TABLE bench_score (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    competition_id integer NOT NULL REFERENCES competition (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    pdga_number integer NOT NULL,
                    score integer NOT NULL,
                    PRIMARY KEY (fantasy_tournament_id, competition_id, user_id, pdga_number)
                );
                -- What a participant has chosen for the next competition
                CREATE TABLE lineup_plan (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    captain integer,
                    joker text,
                    PRIMARY KEY (fantasy_tournament_id, user_id)
                );
                -- What it was when a competition started
                CREATE TABLE lineup (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    competition_id integer NOT NULL REFERENCES competition (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    captain integer,
                    joker text,
                    season_id integer REFERENCES past_season (id) ON DELETE SET NULL,
                    PRIMARY KEY (fantasy_tournament_id, competition_id, user_id)
                );

                CREATE TABLE bid (
                    id serial PRIMARY KEY,
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    pdga_number integer NOT NULL,
                    -- Who leaves the roster for the new player; none for an empty slot
                    drops integer,
                    amount integer NOT NULL,
                    status text NOT NULL,
                    reason text,
                    created_at timestamptz NOT NULL,
                    decided_at timestamptz,
                    season_id integer REFERENCES past_season (id) ON DELETE SET NULL
                );
                CREATE UNIQUE INDEX one_open_bid ON bid (fantasy_tournament_id, user_id, pdga_number)
                    WHERE status = 'open';
                CREATE TABLE trade_offer (
                    id serial PRIMARY KEY,
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    from_user integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    to_user integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    -- PDGA numbers, as JSON
                    gives text NOT NULL,
                    wants text NOT NULL,
                    message text NOT NULL,
                    status text NOT NULL,
                    created_at timestamptz NOT NULL,
                    decided_at timestamptz
                );
                CREATE TABLE registration (
                    competition_id integer NOT NULL REFERENCES competition (id) ON DELETE CASCADE,
                    pdga_number integer NOT NULL,
                    PRIMARY KEY (competition_id, pdga_number)
                );
                CREATE TABLE registration_read (
                    competition_id integer PRIMARY KEY REFERENCES competition (id) ON DELETE CASCADE,
                    at timestamptz NOT NULL
                );
                CREATE TABLE chat_message (
                    id serial PRIMARY KEY,
                    -- Always the main tournament
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    text text NOT NULL,
                    at timestamptz NOT NULL
                );
                CREATE INDEX chat_of_tournament ON chat_message (fantasy_tournament_id, id);
                CREATE TABLE chat_read (
                    fantasy_tournament_id integer NOT NULL
                        REFERENCES fantasy_tournament (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    latest integer NOT NULL,
                    PRIMARY KEY (fantasy_tournament_id, user_id)
                );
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
                DROP TABLE chat_read, chat_message, registration_read, registration, trade_offer, bid,
                    lineup, lineup_plan, bench_score, hole_result, season_part;
                ALTER TABLE "user"
                    DROP COLUMN email_deals, DROP COLUMN email_report, DROP COLUMN calendar_token;
                ALTER TABLE user_competition_score_in_fantasy_tournament DROP COLUMN multiplier;
                ALTER TABLE competition_in_fantasy_tournament DROP COLUMN season_id;
                ALTER TABLE fantasy_tournament DROP COLUMN rules, DROP COLUMN notice,
                    DROP COLUMN notice_at, DROP COLUMN bids_decided_at;
                DROP TABLE past_season;
                "#,
            )
            .await?;
        Ok(())
    }
}
