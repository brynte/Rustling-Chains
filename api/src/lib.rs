#[macro_use]
pub extern crate rocket;

use dotenvy::dotenv;

use rocket::fs::FileServer;

use rocket::{Build, Rocket, Route};
use rocket_cors::AllowedOrigins;
use rocket_okapi::openapi_get_routes;
use rocket_okapi::rapidoc::{make_rapidoc, GeneralConfig, HideShowConfig, RapiDocConfig};
use rocket_okapi::settings::UrlObject;
use rocket_okapi::swagger_ui::{make_swagger_ui, SwaggerUIConfig};
use sea_orm::{ConnectOptions, Database, DatabaseConnection};

use account::*;
use admin::*;
use authenticate::*;
use broadcast::*;
use competition_list::*;
use draft::*;
use formats::*;
use forum::*;
use invitation::*;
use league::*;
use live::*;
use mutation::*;
use notifications::*;
use parts::*;
use placeholder::*;
use query::*;
use roster::*;
use rules::*;
use scoring::*;
use service::*;
use settings::*;

pub mod account;
pub mod admin;
pub mod authenticate;
pub mod broadcast;
pub mod competition_list;
pub mod draft;
pub mod formats;
pub mod forum;
pub mod invitation;
pub mod league;
pub mod live;
pub mod mutation;
pub mod notifications;
pub mod parts;
pub mod placeholder;
pub mod query;
pub mod roster;
pub mod rules;
pub mod scoring;
pub mod settings;
pub mod utils;

pub mod endpoints {
    pub use super::authenticate;
    pub use super::mutation;
    pub use super::query;
    pub use super::utils;
}

#[catch(404)]
fn general_not_found() -> &'static str {
    "Api endpoint not found"
}

pub async fn get_db() -> DatabaseConnection {
    #[cfg(test)]
    let url = std::env::var("DEV_DATABASE_URL").expect("DEV_DATABASE_URL not set");
    #[cfg(not(test))]
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL not set");

    let mut opt = ConnectOptions::new(url);
    #[cfg(debug_assertions)]
    {
        opt.sqlx_logging(true);
        opt.sqlx_logging_level(rocket::log::private::LevelFilter::Debug);
    }
    #[cfg(not(debug_assertions))]
    opt.sqlx_logging(false);

    Database::connect(opt).await.expect("CAN'T CONNECT TO DB")
}

pub fn routes() -> Vec<Route> {
    openapi_get_routes![
        create_tournament,
        create_user,
        login,
        add_pick,
        add_picks,
        see_tournaments,
        see_participants,
        invite_user,
        answer_invite,
        get_user_picks,
        check_cookie,
        logout,
        get_my_id,
        get_tournament,
        logout_all,
        get_max_picks,
        get_user_pick,
        get_divisions,
        add_competition,
        get_competitions,
        add_placeholder,
        get_parts,
        get_draft,
        get_draft_players,
        add_draft_players,
        start_draft,
        draft_pick,
        draft_bid,
        set_draft_wishes,
        set_draft_note,
        control_draft,
        my_status,
        my_tournament_status,
        my_notifications,
        read_notifications,
        my_mail_settings,
        set_my_mail_settings,
        get_settings,
        set_settings,
        add_sub_tournament,
        remove_sub_tournament,
        get_live,
        invite_by_email,
        get_invitations,
        withdraw_invitation,
        claim_invitation,
        get_invite_link,
        make_invite_link,
        remove_invite_link,
        get_roster,
        plan_draft,
        remove_draft_plan,
        start_planned_draft,
        competition_lists,
        create_competition_list,
        rename_competition_list,
        delete_competition_list,
        add_to_competition_list,
        remove_from_competition_list,
        save_roster,
        get_scoring,
        set_scoring,
        get_season,
        set_season,
        end_season,
        get_history,
        get_report,
        get_registered,
        get_bids,
        place_bid,
        withdraw_bid,
        get_offers,
        offer_trade,
        answer_trade,
        withdraw_trade,
        get_board,
        set_notice,
        get_chat,
        write_chat,
        remove_chat,
        admin_broadcasts,
        admin_send_broadcast,
        admin_remove_broadcast,
        close_broadcast,
        forum_posts,
        write_forum_post,
        forum_thread,
        write_forum_comment,
        edit_forum_post,
        edit_forum_comment,
        remove_forum_post,
        remove_forum_comment,
        vote_forum_post,
        vote_forum_comment,
        moderate_forum_post,
        get_profile,
        get_career,
        my_calendar,
        new_calendar,
        calendar_feed,
        get_rules,
        set_rules,
        get_total,
        get_progress,
        get_score_board,
        my_results,
        set_my_results,
        set_my_results_from_start,
        get_sides,
        choose_side,
        get_matches,
        get_guillotine,
        get_keepers,
        set_keepers,
        get_computers,
        add_computers,
        remove_computer,
        set_autopilot,
        push_key,
        push_subscribe,
        push_unsubscribe,
        get_lineup,
        set_lineup,
        get_lineups,
        connect_placeholder,
        remove_placeholder,
        get_upcoming_events,
        proxy_image,
        get_competition_scores,
        change_passsword,
        get_exchange_window,
        get_trade_log,
        get_all_picks,
        get_me,
        set_my_email,
        set_my_theme,
        change_my_password,
        request_password_reset,
        confirm_password_reset,
        admin_overview,
        admin_tournament,
        admin_create_user,
        admin_update_user,
        admin_delete_user,
        admin_logout_user,
        admin_update_tournament,
        admin_delete_tournament,
        admin_set_member,
        admin_remove_member,
        admin_set_pick,
        admin_remove_pick,
        admin_update_competition,
        admin_remove_competition,
        admin_recalculate,
        admin_set_score,
        admin_remove_score,
    ]
}

pub async fn launch() -> Rocket<Build> {
    dotenv().ok();

    let frontend_path = std::env::var("FRONTEND_PATH").expect("FRONTEND_PATH not set");

    rocket::build()
        .manage(get_db().await)
        .mount("/api", routes())
        .mount(
            "/api/swagger",
            make_swagger_ui(&SwaggerUIConfig {
                url: "../openapi.json".to_owned(),
                ..Default::default()
            }),
        )
        .mount(
            "/api",
            make_rapidoc(&RapiDocConfig {
                general: GeneralConfig {
                    spec_urls: vec![UrlObject::new("General", "./openapi.json")],
                    ..Default::default()
                },
                hide_show: HideShowConfig {
                    allow_spec_url_load: false,
                    allow_spec_file_load: false,
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .attach(
            rocket_cors::CorsOptions::default()
                .allowed_origins(AllowedOrigins::All)
                .to_cors()
                .unwrap(),
        )
        .register("/api", catchers![general_not_found])
        .mount("/", FileServer::from(frontend_path))

    //.configure(conf)
}
