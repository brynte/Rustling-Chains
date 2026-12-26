use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// The bulletin board that all users share, see `service::forum`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
                CREATE TABLE forum_post (
                    id serial PRIMARY KEY,
                    -- What is written stays when the user is deleted
                    user_id integer REFERENCES "user" (id) ON DELETE SET NULL,
                    topic text NOT NULL,
                    title text NOT NULL,
                    text text NOT NULL,
                    link text,
                    created_at timestamptz NOT NULL DEFAULT now(),
                    edited_at timestamptz,
                    pinned boolean NOT NULL DEFAULT false,
                    locked boolean NOT NULL DEFAULT false
                );
                CREATE INDEX forum_post_by_time ON forum_post (created_at);
                CREATE TABLE forum_comment (
                    id serial PRIMARY KEY,
                    post_id integer NOT NULL REFERENCES forum_post (id) ON DELETE CASCADE,
                    parent_id integer REFERENCES forum_comment (id) ON DELETE CASCADE,
                    user_id integer REFERENCES "user" (id) ON DELETE SET NULL,
                    text text NOT NULL,
                    created_at timestamptz NOT NULL DEFAULT now(),
                    edited_at timestamptz,
                    -- Has answers, so its place is kept
                    removed boolean NOT NULL DEFAULT false
                );
                CREATE INDEX forum_comment_of_post ON forum_comment (post_id);
                CREATE INDEX forum_comment_of_parent ON forum_comment (parent_id);
                CREATE TABLE forum_post_vote (
                    post_id integer NOT NULL REFERENCES forum_post (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    value integer NOT NULL CHECK (value IN (-1, 1)),
                    PRIMARY KEY (post_id, user_id)
                );
                CREATE TABLE forum_comment_vote (
                    comment_id integer NOT NULL REFERENCES forum_comment (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    value integer NOT NULL CHECK (value IN (-1, 1)),
                    PRIMARY KEY (comment_id, user_id)
                );
                -- When each user last opened a post
                CREATE TABLE forum_seen (
                    post_id integer NOT NULL REFERENCES forum_post (id) ON DELETE CASCADE,
                    user_id integer NOT NULL REFERENCES "user" (id) ON DELETE CASCADE,
                    at timestamptz NOT NULL DEFAULT now(),
                    PRIMARY KEY (post_id, user_id)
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
                "DROP TABLE forum_seen, forum_comment_vote, forum_post_vote, forum_comment, forum_post",
            )
            .await?;
        Ok(())
    }
}
