//! The login is a real `<form>` in index.html, laid over the canvas, so that
//! browsers and password managers see it (egui's fields are only pixels).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Login,
    Register,
    Forgot,
    /// Choosing a new password after following a mailed link.
    Reset,
}

pub enum Sent {
    Fields {
        username: String,
        email: String,
        password: String,
    },
    /// A button that leads to another form.
    Switch(Mode),
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub struct State<'a> {
    pub mode: Mode,
    pub busy: bool,
    pub info: &'a str,
    pub error: &'a str,
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::{Mode, Sent, State};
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
            let button = e.submitter().and_then(|b| b.get_attribute("value"));
            let value = |name| input(name).map(|i| i.value()).unwrap_or_default();
            let sent = match button.as_deref() {
                Some("register") => Sent::Switch(Mode::Register),
                Some("forgot") => Sent::Switch(Mode::Forgot),
                Some("back") => Sent::Switch(Mode::Login),
                _ => Sent::Fields {
                    username: value("username"),
                    email: value("email"),
                    password: value("password"),
                },
            };
            SENT.with(|s| s.replace(Some(sent)));
            ctx.request_repaint();
        });
        form.add_event_listener_with_callback("submit", on_submit.as_ref().unchecked_ref())
            .ok();
        on_submit.forget();
    }

    fn set_text(selector: &str, text: &str) {
        if let Some(p) = find::<HtmlElement>(selector) {
            if p.text_content().as_deref() != Some(text) {
                p.set_text_content(Some(text));
            }
        }
    }

    pub fn show(state: State) {
        let Some(form) = find::<HtmlElement>("#login-form") else {
            return;
        };
        let (mode, button, first) = match state.mode {
            Mode::Login => ("login", "Log in", "username"),
            Mode::Register => ("register", "Register", "username"),
            Mode::Forgot => ("forgot", "Send link", "username"),
            Mode::Reset => ("reset", "Save password", "password"),
        };
        let changed = form.hidden() || form.get_attribute("data-mode").as_deref() != Some(mode);
        form.set_attribute("data-mode", mode).ok();
        form.set_hidden(false);
        for (name, used) in [
            ("username", state.mode != Mode::Reset),
            ("email", state.mode == Mode::Register),
            ("password", state.mode != Mode::Forgot),
        ] {
            if let Some(i) = input(name) {
                // A field out of sight must not stop the form for being empty.
                i.set_disabled(state.busy || !used);
            }
        }
        for value in ["send", "register", "forgot", "back"] {
            if let Some(b) = find::<HtmlButtonElement>(&format!("#login-form button[value={value}]")) {
                b.set_disabled(state.busy);
            }
        }
        set_text("#login-form button[value=send]", button);
        set_text("#login-form p[role=status]", state.info);
        set_text("#login-form p[role=alert]", state.error);
        if changed {
            let (who, new) = match state.mode {
                Mode::Login | Mode::Forgot => ("Username or e-mail address", false),
                Mode::Register | Mode::Reset => ("Username", true),
            };
            set_text("#login-form .username span", who);
            set_text(
                "#login-form .password span",
                if new {
                    "New password (at least 8 characters)"
                } else {
                    "Password"
                },
            );
            if let Some(i) = input("password") {
                let kind = if new { "new-password" } else { "current-password" };
                i.set_attribute("autocomplete", kind).ok();
                i.set_value("");
            }
            if let Some(i) = input(first) {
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
    pub fn show(_: super::State) {}
    pub fn hide() {}
    pub fn take() -> Option<super::Sent> {
        None
    }
}

pub use imp::{hide, install, show, take};
