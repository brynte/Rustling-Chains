//! Notices that the site has a newer build than the one that is running, which
//! a page that has been open for long does not otherwise find out.

use crate::api::{Api, Load};

/// Seconds between the checks. A hidden page checks when it is shown again.
const EVERY: f64 = 300.0;

#[derive(Default)]
pub struct Version {
    page: Option<Load<String>>,
    asked: f64,
    newer: bool,
}

impl Version {
    /// True once the site has another build.
    pub fn newer(&mut self, ctx: &egui::Context, api: &Api) -> bool {
        if self.newer {
            return true;
        }
        let now = ctx.input(|i| i.time);
        if self.page.is_none() || now - self.asked > EVERY {
            self.asked = now;
            self.page = Some(Load::new(api.front_page()));
        }
        if let Some(page) = &mut self.page {
            if page.poll(api) {
                self.newer = page.ok().is_some_and(|p| differs(&running(), p));
            }
        }
        self.newer
    }
}

/// The name of the program that a page starts. Trunk puts a hash of its
/// contents in it.
fn build(page: &str) -> Option<&str> {
    let end = page.find("_bg.wasm")?;
    let start = page[..end].rfind(['/', '\'', '"'])? + 1;
    Some(&page[start..end])
}

/// Only if both are known: an error page is not a new version.
fn differs(running: &str, served: &str) -> bool {
    matches!((build(running), build(served)), (Some(a), Some(b)) if a != b)
}

#[cfg(target_arch = "wasm32")]
fn running() -> String {
    web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.query_selector("script[type=module]").ok().flatten())
        .and_then(|s| s.text_content())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn running() -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_build() {
        let page = |hash: &str| {
            format!(
                "import init from '/rustling_chains-0{hash}.js';\n\
                 await init({{ module_or_path: '/rustling_chains-{hash}_bg.wasm' }});"
            )
        };
        assert_eq!(build(&page("3e98")), Some("rustling_chains-3e98"));
        assert!(differs(&page("3e98"), &page("77aa")));
        assert!(!differs(&page("3e98"), &page("3e98")));
        assert!(!differs(&page("3e98"), "<html>Bad gateway</html>"));
        assert!(!differs("", &page("3e98")));
    }
}
