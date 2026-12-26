use api::launch;
use dotenvy::dotenv;
use migration::MigratorTrait;
use sea_orm::DatabaseConnection;

use chrono::Days;
use rocket::error;
use sea_orm::{ColumnTrait, EntityTrait, QueryFilter};
use service::dto::CompetitionInfo;
use std::time::Duration;

#[rocket::main]
async fn main() -> Result<(), rocket::Error> {
    dotenv().ok();

    // Create or update the schema before anything reads from it
    migration::Migrator::up(&api::get_db().await, None)
        .await
        .expect("database migration failed");

    let mut round_update_interval = tokio::time::interval(Duration::from_secs(60));
    let mut player_insert_interval = tokio::time::interval(Duration::from_secs(60 * 10));

    // Start the background task to update the scores of all active competitions
    tokio::spawn(async move {
        let db = api::get_db().await;
        loop {
            round_update_interval.tick().await;
            check_active_rounds(&db).await;
        }
    });

    // Upcoming events to choose from when adding a competition
    tokio::spawn(async { service::calendar::keep_updated(api::get_db().await).await });

    // The last day of competitions that were added before it was saved
    tokio::spawn(async { service::dates::fill_in(api::get_db().await).await });

    // Tell participants about their trading windows and rosters
    tokio::spawn(async { service::notify::keep_running(api::get_db().await).await });

    // And to those who want it on their phones
    tokio::spawn(async { service::push::keep_sending(api::get_db().await).await });

    // The clock of the drafts, and the players to pick from
    tokio::spawn(async { service::draft::keep_time(api::get_db().await).await });
    tokio::spawn(async { service::pool::keep_updated(api::get_db().await).await });

    // The standings of the Disc Golf Pro Tour
    tokio::spawn(async { service::dgpt::keep_updated(api::get_db().await).await });

    // The other rankings at StatMando
    tokio::spawn(async { service::rankings::keep_updated(api::get_db().await).await });

    // Who plays in the coming competitions
    tokio::spawn(async { service::registration::keep_updated(api::get_db().await).await });

    // Start the background task to insert new players into the database
    tokio::spawn(async move {
        let db = api::get_db().await;
        loop {
            if let Ok(comps) = entity::competition::Entity::find()
                .filter(
                    entity::competition::Column::Status
                        .eq(entity::sea_orm_active_enums::CompetitionStatus::NotStarted),
                )
                // Not the placeholders
                .filter(entity::competition::Column::Id.gt(0))
                // From the day they start they are updated above
                .filter(entity::competition::Column::StartDate.gt(chrono::Utc::now().date_naive()))
                .all(&db)
                .await
            {
                for comp in comps {
                    if chrono::Local::now().naive_local().date()
                        > comp.start_date.checked_sub_days(Days::new(2)).unwrap()
                    {
                        // A PDGA hiccup must not end this background task
                        let divisions = service::divisions::of_competition(&db, comp.id, None)
                            .await
                            .unwrap_or_default();
                        match CompetitionInfo::from_web(comp.id as u32, &divisions).await {
                            Ok(comp_info) => {
                                if let Err(e) = comp_info.save_round_scores(&db).await {
                                    error!("Unable to save scores for competition {}: {:#?}", comp.id, e);
                                }
                            }
                            Err(e) => error!("Unable to fetch competition {}: {:#?}", comp.id, e),
                        }
                    }
                }
            };
            player_insert_interval.tick().await;
        }
    });

    launch().await.launch().await.unwrap();

    Ok(())
}
async fn check_active_rounds(db: &DatabaseConnection) {
    let _ = service::mutation::update_active_competitions(db)
        .await
        .map_err(|e| {
            error!("Unable to update active competitions {:#?}", e);
        });
}
