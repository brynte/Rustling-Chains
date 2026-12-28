pub use sea_orm_migration::prelude::*;
mod enums;
mod m20240101_000001_create_users_and_players;
mod m20240101_164644_create_tournaments;
mod m20240101_231414_fantasy_tournament_picks_and_user_score;
mod m20240102_175842_add_authentication;
mod m20240106_182527_make_usernames_more_unique;
mod m20240106_191136_users_in_fantasy_tournament;
mod m20240317_131336_log_exchanges;
mod m20240506_172259_add_round_type;
mod m20261225_120000_manual_scores;
mod m20261225_130000_emails_and_password_resets;
mod m20261225_170000_pdga_tiers;
mod m20261225_180000_jomez_instead_of_silver;
mod m20261225_190000_points_systems;
mod m20261225_200000_sub_tournaments;
mod m20261225_210000_notifications;
mod m20261225_220000_drafts;
mod m20261225_230000_saved_calendar;
mod m20261225_240000_competition_end_date;
mod m20261225_250000_score_changes;
mod m20261225_260000_mailed_invitations;
mod m20261225_270000_invite_links;
mod m20261225_280000_shared_slots;
mod m20261225_290000_competition_lists;
mod m20261225_300000_planned_drafts;
mod m20261225_310000_draft_start_by_owner;
mod m20261226_100000_league_features;
mod m20261226_110000_player_starts;
mod m20261226_120000_more_divisions;
mod m20261226_130000_careers;
mod m20261226_140000_themes;
mod m20261226_150000_forum;
mod m20261226_160000_broadcasts;
mod m20261226_170000_draft_notes;
mod m20261226_170000_rankings;
mod m20261226_180000_player_countries;
mod m20261226_190000_whole_roster;
mod m20261226_200000_more_formats;
mod m20261228_100000_results;
mod macros;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20240101_000001_create_users_and_players::Migration),
            Box::new(m20240101_164644_create_tournaments::Migration),
            Box::new(m20240101_231414_fantasy_tournament_picks_and_user_score::Migration),
            Box::new(m20240102_175842_add_authentication::Migration),
            Box::new(m20240106_182527_make_usernames_more_unique::Migration),
            Box::new(m20240106_191136_users_in_fantasy_tournament::Migration),
            Box::new(m20240317_131336_log_exchanges::Migration),
            Box::new(m20240506_172259_add_round_type::Migration),
            Box::new(m20261225_120000_manual_scores::Migration),
            Box::new(m20261225_130000_emails_and_password_resets::Migration),
            Box::new(m20261225_170000_pdga_tiers::Migration),
            Box::new(m20261225_180000_jomez_instead_of_silver::Migration),
            Box::new(m20261225_190000_points_systems::Migration),
            Box::new(m20261225_200000_sub_tournaments::Migration),
            Box::new(m20261225_210000_notifications::Migration),
            Box::new(m20261225_220000_drafts::Migration),
            Box::new(m20261225_230000_saved_calendar::Migration),
            Box::new(m20261225_240000_competition_end_date::Migration),
            Box::new(m20261225_250000_score_changes::Migration),
            Box::new(m20261225_260000_mailed_invitations::Migration),
            Box::new(m20261225_270000_invite_links::Migration),
            Box::new(m20261225_280000_shared_slots::Migration),
            Box::new(m20261225_290000_competition_lists::Migration),
            Box::new(m20261225_300000_planned_drafts::Migration),
            Box::new(m20261225_310000_draft_start_by_owner::Migration),
            Box::new(m20261226_100000_league_features::Migration),
            Box::new(m20261226_110000_player_starts::Migration),
            Box::new(m20261226_120000_more_divisions::Migration),
            Box::new(m20261226_130000_careers::Migration),
            Box::new(m20261226_140000_themes::Migration),
            Box::new(m20261226_150000_forum::Migration),
            Box::new(m20261226_160000_broadcasts::Migration),
            Box::new(m20261226_170000_draft_notes::Migration),
            Box::new(m20261226_170000_rankings::Migration),
            Box::new(m20261226_180000_player_countries::Migration),
            Box::new(m20261226_190000_whole_roster::Migration),
            Box::new(m20261226_200000_more_formats::Migration),
            Box::new(m20261228_100000_results::Migration),
        ]
    }
}
