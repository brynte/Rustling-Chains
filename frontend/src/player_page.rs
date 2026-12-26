//! A disc golfer: who has them, whether they play next, and how they have done.

use crate::api::Load;
use crate::details;
use crate::league::Profile;
use crate::links;
use crate::portrait::portrait;
use crate::route::Route;
use crate::theme;
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};

pub struct PlayerPage {
    tournament: i32,
    player: i32,
    profile: Load<Profile>,
}

impl PlayerPage {
    pub fn new(cx: &Cx, tournament: i32, player: i32) -> Self {
        let path = format!("/fantasy-tournament/{tournament}/player/{player}");
        Self {
            tournament,
            player,
            profile: Load::new(cx.api.get(&path)),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.profile.poll(cx.api);
        let mut go = None;
        widgets::loaded(ui, &self.profile, |ui, p| {
            ui.horizontal(|ui| {
                portrait(ui, cx.api, self.player, 96.0);
                ui.vertical(|ui| {
                    ui.heading(&p.player.name);
                    let division = p.division.map_or("", |d| d.label());
                    let rating = p.rating.map_or(String::new(), |r| format!(" · Rating {r}"));
                    widgets::muted(ui, &format!("{division}{rating}"));
                    links::web(
                        ui,
                        format!("PDGA #{}", self.player),
                        &format!("https://www.pdga.com/player/{}", self.player),
                    );
                });
            });
            match &p.owner {
                Some(o) => {
                    ui.horizontal(|ui| {
                        ui.label("In the roster of");
                        let to = Route::Picks {
                            tournament: self.tournament,
                            user: o.id,
                        };
                        if links::page(ui, &o.name, to) {
                            go = Some(to);
                        }
                    });
                }
                None => {
                    ui.label("Nobody in the tournament has this player.");
                }
            }
            ui.scope(|ui| {
                details::compact(ui);
                details::coming(ui, &p.coming);
                cx.details.career(ui, cx.api, self.tournament, self.player);
            });
            widgets::section(ui, "Results");
            widgets::muted(ui, "In the competitions that have been added to the site.");
            if p.results.is_empty() {
                ui.label("None yet.");
            }
            for r in &p.results {
                widgets::card(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.horizontal_wrapped(|ui| {
                        if r.placement > 0 {
                            ui.label(RichText::new(format!("#{}", r.placement)).strong());
                        }
                        links::web(
                            ui,
                            RichText::new(&r.competition).strong(),
                            &format!("https://www.pdga.com/tour/event/{}", r.competition_id),
                        );
                    });
                    let s = if r.rounds == 1 { "" } else { "s" };
                    widgets::muted(
                        ui,
                        &format!(
                            "{} · {} · {} round{s}, {} throws",
                            r.start_date.format("%-d %B %Y"),
                            r.level.label(),
                            r.rounds,
                            r.throws
                        ),
                    );
                    if let Some(text) = r.holes.as_ref().map(|h| h.text()).filter(|t| !t.is_empty()) {
                        ui.label(text);
                    }
                    if let (Some(points), Some(to)) = (r.points, &r.points_to) {
                        ui.label(RichText::new(format!("{points} points to {to}")).color(theme::accent()));
                    }
                });
            }
        });
        if go.is_some() {
            *cx.go = go;
        }
    }
}
