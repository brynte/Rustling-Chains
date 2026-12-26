//! Notifications on this phone or computer. The browser's part is in index.html.

use crate::widgets;
use egui::Ui;

#[cfg(target_arch = "wasm32")]
mod page {
    use wasm_bindgen::prelude::wasm_bindgen;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = pushes)]
        pub fn state() -> String;
        #[wasm_bindgen(js_namespace = pushes)]
        pub fn on();
        #[wasm_bindgen(js_namespace = pushes)]
        pub fn off();
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod page {
    pub fn state() -> String {
        "unsupported".to_owned()
    }
    pub fn on() {}
    pub fn off() {}
}

pub fn section(ui: &mut Ui) {
    widgets::section(ui, "Notifications on this device");
    let state = page::state();
    match state.as_str() {
        "on" => {
            ui.label("They are on.");
            if ui.button("Turn off notifications").clicked() {
                page::off();
            }
        }
        "busy" => {
            ui.spinner();
        }
        "unsupported" => widgets::muted(
            ui,
            "This browser cannot show them. On an iPhone, first add the app to the home screen from \
             Safari's share menu, and open it from there.",
        ),
        "denied" => widgets::muted(
            ui,
            "They are blocked. Allow notifications from this site in the browser's settings, and reload \
             the page.",
        ),
        other => {
            if let Some(e) = other.strip_prefix("error:") {
                widgets::error(ui, e);
            }
            if ui.add(widgets::primary_button("Turn on notifications")).clicked() {
                page::on();
            }
        }
    }
    widgets::muted(
        ui,
        "For example when it is your turn in the draft, or when someone offers you a trade. You turn them \
         on in each browser where you want them.",
    );
}

/// When logging out, so that the next one here does not get them.
pub fn stop() {
    page::off();
}
