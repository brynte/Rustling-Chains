//! The login is a real `<form>` in index.html, laid over the canvas, so that
//! browsers and password managers see it (egui's fields are only pixels).

pub struct Sent {
    pub register: bool,
    pub username: String,
    pub password: String,
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::Sent;
    use eframe::wasm_bindgen::{closure::Closure, JsCast};
    use std::cell::RefCell;
    use web_sys::{HtmlButtonElement, HtmlElement, HtmlInputElement, SubmitEvent};

    thread_local! {
        static SENT: RefCell<Option<Sent>> = const { RefCell::new(None) };
    }

    fn find<T: JsCast>(selector: &str) -> Option<T> {
        web_sys::window()?
            .document()?
            .query_selector(selector)
            .ok()??
            .dyn_into()
            .ok()
    }

    fn input(name: &str) -> Option<HtmlInputElement> {
        find(&format!("#login-form input[name={name}]"))
    }

    pub fn install(ctx: &egui::Context) {
        let Some(form) = find::<HtmlElement>("#login-form") else {
            return;
        };
        let ctx = ctx.clone();
        let on_submit = Closure::<dyn FnMut(SubmitEvent)>::new(move |e: SubmitEvent| {
            // The page must not reload; the app sends the request itself.
            e.prevent_default();
            let register = e
                .submitter()
                .and_then(|b| b.get_attribute("value"))
                .is_some_and(|v| v == "register");
            let value = |name| input(name).map(|i| i.value()).unwrap_or_default();
            let sent = Sent {
                register,
                username: value("username"),
                password: value("password"),
            };
            SENT.with(|s| s.replace(Some(sent)));
            ctx.request_repaint();
        });
        form.add_event_listener_with_callback("submit", on_submit.as_ref().unchecked_ref())
            .ok();
        on_submit.forget();
    }

    pub fn show(busy: bool, error: &str) {
        let Some(form) = find::<HtmlElement>("#login-form") else {
            return;
        };
        let appearing = form.hidden();
        form.set_hidden(false);
        for name in ["username", "password"] {
            if let Some(i) = input(name) {
                i.set_disabled(busy);
            }
        }
        for value in ["login", "register"] {
            if let Some(b) = find::<HtmlButtonElement>(&format!("#login-form button[value={value}]")) {
                b.set_disabled(busy);
            }
        }
        if let Some(p) = find::<HtmlElement>("#login-form p") {
            if p.text_content().as_deref() != Some(error) {
                p.set_text_content(Some(error));
            }
        }
        if appearing {
            if let Some(i) = input("username") {
                i.focus().ok();
            }
        }
    }

    pub fn hide() {
        let Some(form) = find::<HtmlElement>("#login-form") else {
            return;
        };
        if !form.hidden() {
            form.set_hidden(true);
            if let Some(i) = input("password") {
                i.set_value("");
            }
        }
    }

    pub fn take() -> Option<Sent> {
        SENT.with(|s| s.take())
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    pub fn install(_: &egui::Context) {}
    pub fn show(_: bool, _: &str) {}
    pub fn hide() {}
    pub fn take() -> Option<super::Sent> {
        None
    }
}

pub use imp::{hide, install, show, take};
