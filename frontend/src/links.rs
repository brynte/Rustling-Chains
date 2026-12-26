//! Links that the browser knows of. egui draws them itself, so a real <a> with
//! nothing in it is laid over the one under the mouse, see #link in index.html.
//! That gives the address in the status bar, the menu on a right click and new
//! tabs with Cmd or Ctrl.

use crate::route::Route;
use egui::{Rect, Response, Ui, WidgetText};
use std::cell::RefCell;

#[derive(Clone, PartialEq)]
struct Link {
    address: String,
    /// In the browser's points
    rect: Rect,
}

thread_local! {
    /// Under the mouse in this frame.
    static HOVERED: RefCell<Option<Link>> = const { RefCell::new(None) };
    static SHOWN: RefCell<Option<Link>> = const { RefCell::new(None) };
}

fn note(link: &Response, address: &str) {
    if link.hovered() {
        let rect = link.interact_rect * link.ctx.zoom_factor();
        let address = address.to_owned();
        HOVERED.set(Some(Link { address, rect }));
    }
}

/// To another site, in a new tab.
pub fn web(ui: &mut Ui, text: impl Into<WidgetText>, address: &str) {
    let link = ui.add(egui::Hyperlink::from_label_and_url(text, address).open_in_new_tab(true));
    note(&link, address);
}

/// To a page of the app. True when clicked, and then the caller goes there.
pub fn page(ui: &mut Ui, text: impl Into<WidgetText>, to: Route) -> bool {
    let link = ui.link(text);
    note(&link, &to.hash());
    link.clicked()
}

/// After everything has been drawn.
pub fn finish() {
    let hovered = HOVERED.take();
    if SHOWN.with_borrow(|shown| *shown == hovered) {
        return;
    }
    place(hovered.as_ref());
    SHOWN.set(hovered);
}

#[cfg(target_arch = "wasm32")]
fn place(link: Option<&Link>) {
    let Some(a) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id("link"))
    else {
        return;
    };
    let _ = match link {
        Some(Link { address, rect }) => {
            let _ = a.set_attribute("href", address);
            let style = format!(
                "left:{}px;top:{}px;width:{}px;height:{}px",
                rect.left(),
                rect.top(),
                rect.width(),
                rect.height()
            );
            let _ = a.set_attribute("style", &style);
            a.remove_attribute("hidden")
        }
        None => a.set_attribute("hidden", ""),
    };
}

#[cfg(not(target_arch = "wasm32"))]
fn place(_: Option<&Link>) {}
