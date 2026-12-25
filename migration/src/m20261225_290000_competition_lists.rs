use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Ready-made lists of competitions, see `service::competition_list`.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE competition_list (
                    id serial PRIMARY KEY,
                    name text NOT NULL UNIQUE
                );
                CREATE TABLE competition_in_list (
                    id serial PRIMARY KEY,
                    list_id integer NOT NULL REFERENCES competition_list (id) ON DELETE CASCADE,
                    event_id integer,
                    name text NOT NULL,
                    level competition_level NOT NULL,
                    start_date date NOT NULL,
                    end_date date,
                    UNIQUE (list_id, event_id)
                );",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE competition_in_list; DROP TABLE competition_list;")
            .await?;
        Ok(())
    }
}
