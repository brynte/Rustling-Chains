use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// What StatMando knows of disc golfers, for those that someone has looked at,
/// and the DGPT World Standings.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "CREATE TABLE career (
                     pdga_number integer PRIMARY KEY REFERENCES player (pdga_number) ON DELETE CASCADE,
                     page text,
                     events text NOT NULL,
                     fetched_at timestamptz NOT NULL
                 );
                 CREATE TABLE dgpt_standing (
                     season integer NOT NULL,
                     division text NOT NULL,
                     player text NOT NULL,
                     place integer NOT NULL,
                     points double precision NOT NULL,
                     PRIMARY KEY (season, division, player)
                 );
                 CREATE INDEX ON dgpt_standing (player);",
            )
            .await?;
        // How the season before the first one that is read ended: place, PDGA number
        // and points of the 150 best, from dgpt.com
        for (division, list) in [
            ("MPO", include_str!("../data/dgpt_2025_mpo.csv")),
            ("FPO", include_str!("../data/dgpt_2025_fpo.csv")),
        ] {
            let rows: Vec<String> = list
                .lines()
                .filter_map(|l| {
                    let (place, rest) = l.split_once(',')?;
                    let (player, points) = rest.split_once(',')?;
                    Some(format!("(2025, '{division}', '{player}', {place}, {points})"))
                })
                .collect();
            manager
                .get_connection()
                .execute_unprepared(&format!("INSERT INTO dgpt_standing VALUES {};", rows.join(", ")))
                .await?;
        }
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE career; DROP TABLE dgpt_standing;")
            .await?;
        Ok(())
    }
}
