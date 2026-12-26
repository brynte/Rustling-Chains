//! Scores that change by themselves while a competition is on.

use crate::api::{Api, Load};
use crate::portrait::portrait;
use crate::theme;
use crate::types::{Live, RecentChange, User};
use crate::widgets;
use chrono::Local;
use egui::{RichText, Ui};

/// The server gets new results once a minute.
const EVERY: f64 = 20.0;

/// Asks what is on, again and again as long as the page is open.
pub struct Ticker {
    path: String,
    live: Load<Live>,
    fetched: Option<f64>,
}

impl Ticker {
    pub fn new(api: &Api, tournament: i32) -> Self {
        let path = format!("/fantasy-tournament/{tournament}/live");
        Self {
            live: Load::new(api.get(&path)),
            path,
            fetched: None,
        }
    }

    /// True when the scores should be fetched again: something is on, or was
    /// until now.
    pub fn poll(&mut self, ctx: &egui::Context, api: &Api) -> bool {
        let now = ctx.input(|i| i.time);
        let fetched = *self.fetched.get_or_insert(now);
        if now - fetched >= EVERY {
            self.live.update(api.get(&self.path));
            self.fetched = Some(now);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(EVERY));
        let before = self.any().is_some();
        self.live.poll(api) && (before || self.any().is_some())
    }

    pub fn any(&self) -> Option<&Live> {
        self.live.ok().filter(|l| !l.competitions.is_empty())
    }

    pub fn on(&self, competition: i32) -> Option<&Live> {
        self.any()
            .filter(|l| l.competitions.iter().any(|c| c.id == competition))
    }
}

fn sum(live: &Live, of: impl Fn(&RecentChange) -> bool) -> i32 {
    live.recent.iter().filter(|c| of(c)).map(|c| c.change).sum()
}

/// How the points that `of` picks out have changed lately, if they have.
pub fn change(live: &Live, of: impl Fn(&RecentChange) -> bool) -> Option<RichText> {
    let change = sum(live, of);
    (change != 0).then(|| signed(change))
}

fn signed(change: i32) -> RichText {
    if change < 0 {
        // A real minus sign
        RichText::new(format!("−{}", -change)).color(theme::error())
    } else {
        RichText::new(format!("+{change}")).color(theme::up())
    }
}

pub fn explain(ui: &mut Ui, live: &Live) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Live").strong().color(theme::up()));
        widgets::muted(
            ui,
            &format!(
                "Updated every minute. + and − are the last {} minutes.",
                live.recent_minutes
            ),
        );
    });
}

/// The competitions that are on. Returns the one that was clicked.
pub fn panel(ui: &mut Ui, live: &Live) -> Option<i32> {
    explain(ui, live);
    let mut clicked = None;
    for c in &live.competitions {
        if widgets::row(ui, &c.name, "On now · see the points of every player", None).clicked() {
            clicked = Some(c.id);
        }
    }
    clicked
}

/// The latest changes one by one, of one competition or all that are on.
pub fn latest(ui: &mut Ui, api: &Api, live: &Live, competition: Option<i32>, users: &[&User]) {
    let mut list = live
        .latest
        .iter()
        .filter(|c| competition.is_none_or(|id| c.competition_id == id))
        .peekable();
    if list.peek().is_none() {
        return;
    }
    ui.add_space(6.0);
    ui.label(RichText::new("Latest changes").strong().color(theme::accent()));
    for c in list {
        let who = users
            .iter()
            .find(|u| u.id == c.user_id)
            .map_or("", |u| u.username.as_str());
        ui.horizontal_wrapped(|ui| {
            widgets::muted(ui, &c.at.with_timezone(&Local).format("%H:%M").to_string());
            ui.label(signed(c.after - c.before));
            portrait(ui, api, c.pdga_number, 28.0);
            ui.label(&c.player);
            widgets::muted(ui, &format!("from {} to {} · {who}", c.before, c.after));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_of_what_the_server_sends() {
        let live: Live = serde_json::from_str(
            r#"{"competitions":[{"id":5,"name":"Ale Open"}],"recent_minutes":30,
            "recent":[{"competition_id":5,"user_id":1,"pdga_number":10,"change":15},
                      {"competition_id":5,"user_id":1,"pdga_number":11,"change":-4},
                      {"competition_id":6,"user_id":1,"pdga_number":10,"change":2},
                      {"competition_id":5,"user_id":2,"pdga_number":12,"change":3}],
            "latest":[{"at":"2027-04-09T15:04:00+00:00","competition_id":5,"user_id":1,
                       "pdga_number":10,"player":"A B","before":40,"after":55}]}"#,
        )
        .unwrap();
        assert_eq!(sum(&live, |c| c.user_id == 1), 13);
        assert_eq!(sum(&live, |c| c.user_id == 1 && c.competition_id == 5), 11);
        assert_eq!(change(&live, |c| c.pdga_number == 11).unwrap().text(), "−4");
        assert_eq!(change(&live, |c| c.pdga_number == 10).unwrap().text(), "+17");
        assert!(change(&live, |c| c.user_id == 3).is_none());
    }
}
