use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

/// PDGA's divisions for pros and amateurs, by age and skill.
#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        let db = manager.get_connection();
        for sex in ["M", "F"] {
            let ages = ["40", "50", "55", "60", "65", "70", "75", "80"];
            let pros = ages.iter().map(|n| format!("{sex}p{n}"));
            let amateurs = ["1", "2", "3", "4"]
                .iter()
                .chain(&ages)
                .map(|n| format!("{sex}a{n}"));
            for division in pros.chain(amateurs) {
                db.execute_unprepared(&format!(
                    "ALTER TYPE division ADD VALUE IF NOT EXISTS '{division}';"
                ))
                .await?;
            }
        }
        // Who is registered is read again, now with the divisions
        db.execute_unprepared(
            "ALTER TABLE known_player DROP CONSTRAINT known_player_pkey,
                 ADD PRIMARY KEY (pdga_number, division);
             CREATE TABLE division_read (division division PRIMARY KEY, at timestamptz NOT NULL);
             INSERT INTO division_read
                 SELECT d.division, max(r.at) FROM known_players_read r,
                     (VALUES ('Mpo'::division), ('Fpo'::division)) AS d (division)
                 GROUP BY d.division;
             DROP TABLE known_players_read;
             DELETE FROM registration;
             DELETE FROM registration_read;
             ALTER TABLE registration ADD COLUMN division division NOT NULL;",
        )
        .await?;
        Ok(())
    }

    /// Postgres cannot take a value out of an enum, and an unused one does no harm.
    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE registration DROP COLUMN division;
                 CREATE TABLE known_players_read (at timestamptz PRIMARY KEY);
                 INSERT INTO known_players_read SELECT DISTINCT at FROM division_read WHERE division = 'Mpo';
                 DROP TABLE division_read;
                 DELETE FROM known_player WHERE division NOT IN ('Mpo', 'Fpo');
                 DELETE FROM known_player a USING known_player b
                     WHERE a.pdga_number = b.pdga_number AND a.division > b.division;
                 ALTER TABLE known_player DROP CONSTRAINT known_player_pkey, ADD PRIMARY KEY (pdga_number);",
            )
            .await?;
        Ok(())
    }
}
