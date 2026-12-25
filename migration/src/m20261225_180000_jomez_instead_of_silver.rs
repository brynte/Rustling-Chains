use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// Adds the level for the DGPT JomezPro series and takes away Silver, whose
/// competitions become A-tiers. The type is made anew, since Postgres cannot
/// take a value out of an enum.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        change(
            manager,
            "'Major', 'Playoff', 'ElitePlus', 'Elite', 'Jomez', 'ATier', 'BTier', 'CTier', 'League'",
            "CASE WHEN name ILIKE '%jomezpro%' THEN 'Jomez'
                  WHEN level::text = 'Silver' THEN 'ATier'
                  ELSE level::text END",
        )
        .await
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        change(
            manager,
            "'Major', 'Playoff', 'ElitePlus', 'Elite', 'Silver', 'ATier', 'BTier', 'CTier', 'League'",
            "CASE WHEN level::text = 'Jomez' THEN 'ATier' ELSE level::text END",
        )
        .await
    }
}

async fn change(manager: &SchemaManager<'_>, values: &str, level: &str) -> Result<(), DbErr> {
    let db = manager.get_connection();
    db.execute_unprepared("ALTER TYPE competition_level RENAME TO old_competition_level;")
        .await?;
    db.execute_unprepared(&format!("CREATE TYPE competition_level AS ENUM ({values});"))
        .await?;
    for table in ["competition", "phantom_competition"] {
        db.execute_unprepared(&format!(
            "ALTER TABLE {table} ALTER COLUMN level TYPE competition_level
             USING ({level})::competition_level;"
        ))
        .await?;
    }
    db.execute_unprepared("DROP TYPE old_competition_level;").await?;
    Ok(())
}
