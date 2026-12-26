//! HTTP calls to the server that also serves this app. The session is a cookie
//! the browser keeps; the app never sees it.

use poll_promise::Promise;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::cell::Cell;
use std::rc::Rc;

pub type Pending<T> = Promise<Result<T, String>>;

#[derive(Clone)]
pub struct Api {
    base: String,
    ctx: egui::Context,
    /// Set when the server answered 401, so the app returns to the login.
    unauthorized: Rc<Cell<bool>>,
}

impl Api {
    pub fn new(origin: &str, ctx: egui::Context) -> Self {
        Self {
            base: format!("{origin}/api"),
            ctx,
            unauthorized: Rc::default(),
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub fn take_unauthorized(&self) -> bool {
        self.unauthorized.replace(false)
    }

    fn send<T: Send + 'static>(
        &self,
        #[cfg_attr(not(target_arch = "wasm32"), allow(unused_mut))] mut request: ehttp::Request,
        read: impl Fn(&str) -> Result<T, String> + Send + 'static,
    ) -> Pending<T> {
        #[cfg(target_arch = "wasm32")]
        {
            request.credentials = ehttp::Credentials::SameOrigin;
        }
        let (sender, promise) = Promise::new();
        let ctx = self.ctx.clone();
        ehttp::fetch(request, move |response| {
            sender.send(match response {
                Ok(r) => check(r.status, r.text().unwrap_or_default()).and_then(&read),
                Err(e) => Err(format!("Cannot reach the server: {e}")),
            });
            ctx.request_repaint();
        });
        promise
    }

    pub fn get<T: DeserializeOwned + Send + 'static>(&self, path: &str) -> Pending<T> {
        self.send(ehttp::Request::get(self.url(path)), |text| {
            serde_json::from_str(text).map_err(|e| format!("Unexpected answer from the server: {e}"))
        })
    }

    /// The page that starts the app, as the site has it now.
    pub fn front_page(&self) -> Pending<String> {
        let url = format!("{}/", self.base.trim_end_matches("/api"));
        let mut request = ehttp::Request::get(url);
        request.headers.insert("Cache-Control", "no-cache");
        self.send(request, |text| Ok(text.to_owned()))
    }

    /// Sends a change. The server answers with a sentence that is not needed.
    pub fn post(&self, path: &str, body: Option<&impl Serialize>) -> Pending<()> {
        self.change(ehttp::Method::POST, path, body)
    }

    pub fn delete(&self, path: &str) -> Pending<()> {
        self.change(ehttp::Method::DELETE, path, None::<&()>)
    }

    pub fn put(&self, path: &str) -> Pending<()> {
        self.change(ehttp::Method::PUT, path, None::<&()>)
    }

    fn change(&self, method: ehttp::Method, path: &str, body: Option<&impl Serialize>) -> Pending<()> {
        let body = body.map_or_else(Vec::new, |b| serde_json::to_vec(b).unwrap_or_default());
        let request = ehttp::Request::new(method, self.url(path), &[("Content-Type", "application/json")])
            .with_body(body);
        self.send(request, |_| Ok(()))
    }

    /// Called with every error shown; a lost session leads back to the login.
    pub fn note_error(&self, error: &str) {
        if error == NOT_LOGGED_IN {
            self.unauthorized.set(true);
        }
    }
}

const NOT_LOGGED_IN: &str = "You are not logged in";

/// The body of a good answer, or what to tell the user.
fn check(status: u16, body: &str) -> Result<&str, String> {
    match status {
        // The server says "not found" with 204, which the browser strips of its text.
        204 => Err("Not found".into()),
        200..=299 => Ok(body),
        401 => Err(NOT_LOGGED_IN.into()),
        429 | 503 => Err("Too many attempts. Wait a moment and try again.".into()),
        _ if body.is_empty() || body.len() > 300 || body.starts_with(['<', '{']) => {
            Err(format!("Something went wrong on the server ({status})"))
        }
        _ => Err(body.to_owned()),
    }
}

/// Percent-encodes one segment of a path.
pub fn segment(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Data for a page: loading, then a value or an error. Keeps the old value
/// while it is fetched again.
pub struct Load<T: Send + 'static> {
    pending: Option<Pending<T>>,
    value: Option<Result<T, String>>,
    /// Keep the value if fetching it again fails.
    keep: bool,
}

impl<T: Send + 'static> Load<T> {
    pub fn new(pending: Pending<T>) -> Self {
        Self {
            pending: Some(pending),
            value: None,
            keep: false,
        }
    }

    pub fn reload(&mut self, pending: Pending<T>) {
        self.pending = Some(pending);
        self.keep = false;
    }

    /// Fetches again without being asked to, so a failure is not shown.
    pub fn update(&mut self, pending: Pending<T>) {
        self.pending = Some(pending);
        self.keep = true;
    }

    /// True once, when an answer has just arrived.
    pub fn poll(&mut self, api: &Api) -> bool {
        let Some(pending) = self.pending.take() else {
            return false;
        };
        match pending.try_take() {
            Ok(value) => {
                if let Err(e) = &value {
                    api.note_error(e);
                    if self.keep && self.ok().is_some() {
                        return false;
                    }
                }
                self.value = Some(value);
                true
            }
            Err(pending) => {
                self.pending = Some(pending);
                false
            }
        }
    }

    pub fn get(&self) -> Option<&Result<T, String>> {
        self.value.as_ref()
    }

    pub fn ok(&self) -> Option<&T> {
        self.value.as_ref()?.as_ref().ok()
    }
}

/// A change being sent, with the error to show if it failed.
#[derive(Default)]
pub struct Submit {
    pending: Option<Pending<()>>,
    pub error: Option<String>,
}

impl Submit {
    pub fn start(&mut self, pending: Pending<()>) {
        self.error = None;
        self.pending = Some(pending);
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    /// True once, when the change has succeeded.
    pub fn poll(&mut self, api: &Api) -> bool {
        let Some(pending) = self.pending.take() else {
            return false;
        };
        match pending.try_take() {
            Ok(Ok(())) => return true,
            Ok(Err(e)) => {
                api.note_error(&e);
                self.error = Some(e);
            }
            Err(pending) => self.pending = Some(pending),
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{check, segment};

    #[test]
    fn answers() {
        assert_eq!(check(200, ""), Ok(""));
        assert!(check(204, "").is_err());
        assert_eq!(
            check(409, "Username already taken"),
            Err("Username already taken".into())
        );
        assert_eq!(
            check(500, "<html>"),
            Err("Something went wrong on the server (500)".into())
        );
    }

    #[test]
    fn encodes_segments() {
        assert_eq!(segment("björn /x"), "bj%C3%B6rn%20%2Fx");
    }
}
