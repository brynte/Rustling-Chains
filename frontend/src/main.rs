//! The Rustling Chains web app: fantasy disc golf in egui.
// The app only runs in a browser; natively this crate is built for its tests.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod account;
mod admin;
mod admin_dialog;
mod admin_tournament;
mod api;
mod app;
mod background;
mod bidding;
mod bids_page;
mod board_page;
/// The server's own, for practice drafts.
#[allow(dead_code)]
#[path = "../../service/src/brain.rs"]
mod brain;
mod calendar;
mod chart;
mod charts_page;
mod chat_page;
mod computers_page;
mod countries;
mod create_dialog;
mod details;
mod division_fields;
mod draft_notes;
mod draft_page;
mod draft_plan;
#[path = "../../service/src/draft_rules.rs"]
mod draft_rules;
mod draft_setup;
/// What `draft_rules` needs, under the names that the server has.
mod dto {
    pub use crate::types::Division;
}
mod error {
    #[derive(Debug)]
    pub enum GenericError {
        BadRequest(&'static str),
        Conflict(&'static str),
    }

    impl GenericError {
        pub fn text(self) -> String {
            let (Self::BadRequest(text) | Self::Conflict(text)) = self;
            text.to_owned()
        }
    }
}
mod broadcast;
mod event_picker;
mod formats;
mod formats_page;
mod forum;
mod forum_post;
mod holes;
mod invite_dialog;
mod keepers;
mod league;
mod lineup;
mod links;
mod list_admin;
mod list_dialog;
mod live;
mod login_form;
mod notice;
mod notifications;
mod pick_order;
mod picks;
mod player_order;
mod player_page;
mod points_page;
mod portrait;
mod practice;
mod push;
mod report_page;
mod results;
mod roster_fields;
mod rosters;
mod route;
mod rules_page;
mod scores;
mod season_page;
mod settings_dialog;
mod sides_page;
mod status;
mod theme;
mod tournament;
mod tournaments;
mod trades_page;
mod types;
mod version;
mod whole_roster;
mod widgets;

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("This is a web app: run `trunk serve` in this folder.");
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;
    eframe::WebLogger::init(log::LevelFilter::Info).ok();
    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window().and_then(|w| w.document()).expect("no document");
        let canvas = document
            .get_element_by_id("canvas")
            .expect("no canvas")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("not a canvas");
        let started = eframe::WebRunner::new()
            .start(
                canvas,
                eframe::WebOptions::default(),
                Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
            )
            .await;
        if let Some(loading) = document.get_element_by_id("loading") {
            match started {
                Ok(()) => loading.remove(),
                Err(e) => {
                    log::error!("{e:?}");
                    loading.set_text_content(Some("This browser cannot show the app (WebGL is needed)."));
                }
            }
        }
    });
}
