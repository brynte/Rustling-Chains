//! What the owner chooses before a draft.

use crate::api::Submit;
use crate::draft_plan::StartTime;
use crate::types::{
    division_names, Division, DraftModel, DraftPageData, DraftSettings, OrderBy, Participant, PoolPlayer,
    Roster, StartDraft,
};
use crate::widgets::{self, Cx};
use chrono::{DateTime, Utc};
use egui::Ui;
use std::collections::HashSet;

pub const PICK_TIMES: [(Option<i64>, &str); 9] = [
    (Some(30), "30 seconds"),
    (Some(60), "1 minute"),
    (Some(90), "90 seconds"),
    (Some(120), "2 minutes"),
    (Some(300), "5 minutes"),
    (Some(3600), "1 hour"),
    (Some(8 * 3600), "8 hours"),
    (Some(24 * 3600), "24 hours"),
    (None, "No limit"),
];

const BID_TIMES: [(i64, &str); 7] = [
    (10, "10 seconds"),
    (15, "15 seconds"),
    (30, "30 seconds"),
    (60, "1 minute"),
    (3600, "1 hour"),
    (8 * 3600, "8 hours"),
    (24 * 3600, "24 hours"),
];

pub struct Setup {
    settings: DraftSettings,
    remove_picks: bool,
    start: StartTime,
    /// The time of the plan that the form has been filled in from.
    planned: Option<DateTime<Utc>>,
    event: String,
    add: Submit,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            settings: DraftSettings {
                model: DraftModel::Snake,
                order_by: OrderBy::Random,
                order: Vec::new(),
                seconds: Some(90),
                bid_seconds: 15,
                budget: 200,
                all_rosters: false,
                share_players: false,
            },
            remove_picks: false,
            start: StartTime::default(),
            planned: None,
            event: String::new(),
            add: Submit::default(),
        }
    }
}

impl Setup {
    /// True once, when more players can be picked.
    pub fn players_added(&mut self, cx: &mut Cx) -> bool {
        let added = self.add.poll(cx.api);
        if added {
            self.event.clear();
        }
        added
    }

    /// Returns what to send when the draft is to start, and unless it is now, the time
    /// and whether it starts by itself then.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx,
        tournament: i32,
        page: &DraftPageData,
        participants: &[Participant],
        pool: Option<&[PoolPlayer]>,
        busy: bool,
        practice: bool,
    ) -> Option<(StartDraft, Option<(DateTime<Utc>, bool)>)> {
        let plan = page.planned.as_ref();
        if self.planned != plan.map(|p| p.starts_at) {
            self.planned = plan.map(|p| p.starts_at);
            if let Some(p) = plan {
                self.settings = p.draft.settings.clone();
                self.remove_picks = p.draft.remove_picks;
                self.start = StartTime::at(p.starts_at, p.automatic);
            }
        }
        let s = &mut self.settings;
        if page.rosters.len() > 1 {
            widgets::section(ui, "Rosters");
            ui.radio_value(&mut s.all_rosters, true, "All rosters in the same draft");
            ui.indent("all_rosters", |ui| {
                let names: Vec<&str> = page.rosters.iter().map(|r| r.name.as_str()).collect();
                widgets::muted(
                    ui,
                    &format!("With every pick you choose the roster: {}.", names.join(", ")),
                );
            });
            ui.radio_value(
                &mut s.all_rosters,
                false,
                format!("Only {}", page.rosters[0].name),
            );
            ui.indent("one_roster", |ui| {
                widgets::muted(ui, "Each sub-tournament can have a draft of its own.");
            });
            if s.all_rosters {
                widgets::section(ui, "The same player in several rosters");
                ui.radio_value(
                    &mut s.share_players,
                    false,
                    "No, a player can only be picked once",
                );
                ui.radio_value(&mut s.share_players, true, "Yes, once for each roster");
                ui.indent("share", |ui| {
                    widgets::muted(ui, "By the same participant or by different ones.");
                });
            }
        } else {
            s.all_rosters = false;
        }
        s.share_players &= s.all_rosters;
        let rosters = if s.all_rosters {
            &page.rosters[..]
        } else {
            &page.rosters[..1]
        };
        widgets::section(ui, "Draft model");
        for model in DraftModel::ALL {
            ui.radio_value(&mut s.model, model, model.label());
            ui.indent(model.label(), |ui| widgets::muted(ui, model.about()));
        }

        let auction = s.model == DraftModel::Auction;
        if auction {
            widgets::section(ui, "Budget for each participant");
            let least: i32 = rosters.iter().map(Roster::size).sum();
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::DragValue::new(&mut s.budget).range(least..=1_000_000));
                ui.label("to buy all players with");
            });
            widgets::muted(
                ui,
                &format!(
                    "Click the number to write your own, at least {least}. The lowest bid is 1, and 1 is kept \
                     for each empty slot, so that everyone can fill their roster."
                ),
            );
        }
        widgets::section(
            ui,
            if auction {
                "Time to put up a player"
            } else {
                "Time per pick"
            },
        );
        let now = PICK_TIMES
            .iter()
            .find(|(t, _)| *t == s.seconds)
            .map_or("", |t| t.1);
        egui::ComboBox::from_id_salt("pick_time")
            .selected_text(now)
            .show_ui(ui, |ui| {
                for (time, label) in PICK_TIMES {
                    ui.selectable_value(&mut s.seconds, time, label);
                }
            });
        widgets::muted(
            ui,
            if s.seconds.is_none() {
                "The draft waits for everyone. You can pick for someone who does not come."
            } else if auction {
                "For the one whose turn it is. When the time is up, a player is put up for them with a first \
                 bid of 1: the first free one on their own list, or else the best rated one."
            } else {
                "When the time is up, the first free player on their own list is chosen, or else the best \
                 rated one."
            },
        );
        if auction {
            widgets::section(ui, "Time after each bid");
            let now = BID_TIMES
                .iter()
                .find(|(t, _)| *t == s.bid_seconds)
                .map_or("", |t| t.1);
            egui::ComboBox::from_id_salt("bid_time")
                .selected_text(now)
                .show_ui(ui, |ui| {
                    for (time, label) in BID_TIMES {
                        ui.selectable_value(&mut s.bid_seconds, time, label);
                    }
                });
            widgets::muted(
                ui,
                "Every new bid starts this time again. When nobody bids more, the player is sold.",
            );
        }

        widgets::section(
            ui,
            if auction {
                "Order to put up players"
            } else {
                "Order"
            },
        );
        ui.horizontal_wrapped(|ui| {
            for by in OrderBy::ALL {
                ui.selectable_value(&mut s.order_by, by, by.label());
            }
        });
        if s.order_by == OrderBy::Manual {
            // Those who have joined last, and nobody who has left
            s.order.retain(|u| participants.iter().any(|p| p.user.id == *u));
            for p in participants {
                if !s.order.contains(&p.user.id) {
                    s.order.push(p.user.id);
                }
            }
            let mut swap = None;
            for (i, id) in s.order.iter().enumerate() {
                let name = participants
                    .iter()
                    .find(|p| p.user.id == *id)
                    .map_or("", |p| &p.user.username);
                ui.horizontal(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new("⏶")).clicked() {
                        swap = Some((i - 1, i));
                    }
                    let last = i + 1 == s.order.len();
                    if ui.add_enabled(!last, egui::Button::new("⏷")).clicked() {
                        swap = Some((i, i + 1));
                    }
                    ui.label(format!("{}. {name}", i + 1));
                });
            }
            if let Some((a, b)) = swap {
                s.order.swap(a, b);
            }
        }

        widgets::section(ui, "Before you start");
        ui.label(format!(
            "{} participants take part. The number of picks is changed under Settings in each tournament.",
            participants.len()
        ));
        for r in rosters {
            let several = r.divisions.len() > 1;
            let each = if several && !r.shared { " each" } else { "" };
            let s_ = if r.slots == 1 { "" } else { "s" };
            let end = if several && r.shared {
                ", as many from each as you like"
            } else {
                ""
            };
            widgets::muted(
                ui,
                &format!(
                    "{}: {} player{s_}{each} in {}{end}",
                    r.name,
                    r.slots,
                    division_names(&r.divisions)
                ),
            );
        }
        if participants.len() < 2 {
            widgets::error(ui, "A draft needs at least two participants.");
        }
        let mut enough = pool.is_some();
        let mut used: Vec<Division> = rosters.iter().flat_map(|r| r.divisions.clone()).collect();
        used.sort_unstable();
        used.dedup();
        let mut sets: Vec<&[Division]> = used.iter().map(std::slice::from_ref).collect();
        for r in rosters.iter().filter(|r| r.shared) {
            sets.extend([&r.divisions[..], &used[..]]);
        }
        let mut seen = Vec::new();
        sets.retain(|s| {
            let new = !seen.contains(s);
            seen.push(*s);
            new
        });
        for divisions in sets {
            let needs = rosters.iter().map(|r| r.needs(divisions));
            let each: usize = if self.settings.share_players {
                needs.max().unwrap_or(0)
            } else {
                needs.sum()
            };
            let there_are = count(pool, divisions);
            let needed = participants.len() * each;
            let name = if divisions.len() > 1 && divisions.len() == used.len() {
                "In all".to_owned()
            } else {
                division_names(divisions)
            };
            let text = format!("{name}: {there_are} players to choose from");
            if there_are < needed && pool.is_some() {
                enough = false;
                widgets::error(ui, &format!("{text}, but {needed} are needed."));
            } else {
                widgets::muted(ui, &text);
            }
        }
        if practice {
            ui.add_space(6.0);
            let ready = enough && participants.len() >= 2;
            let start = ui.add_enabled(ready, widgets::primary_button("Start the practice draft"));
            return start.clicked().then(|| {
                let draft = StartDraft {
                    settings: self.settings.clone(),
                    remove_picks: false,
                };
                (draft, None)
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Add everyone who played in event");
            ui.add(
                widgets::field(&mut self.event)
                    .hint_text("PDGA number")
                    .desired_width(110.0),
            );
            let event = self.event.trim().parse::<u32>().ok();
            let ready = event.is_some() && !self.add.busy();
            if ui.add_enabled(ready, egui::Button::new("Add players")).clicked() {
                if let Some(event) = event {
                    let path = format!("/fantasy-tournament/{tournament}/draft/players/{event}");
                    self.add.start(cx.api.post(&path, None::<&()>));
                }
            }
            if self.add.busy() {
                ui.spinner();
            }
        });
        if let Some(e) = &self.add.error {
            widgets::error(ui, e);
        }
        let picks: u64 = rosters.iter().map(|r| r.picks).sum();
        let when = self.start.show(ui);
        let later = self.start.later;
        ui.add_space(6.0);
        if later || picks > 0 {
            let text = if later {
                "Remove the picks that exist when it starts".to_owned()
            } else {
                format!("Remove the {picks} picks that exist now")
            };
            ui.checkbox(&mut self.remove_picks, text);
            widgets::muted(
                ui,
                if later {
                    "Everyone starts with an empty roster. Without this, the draft cannot start if there are \
                     picks."
                } else {
                    "Everyone starts with an empty roster. This cannot be undone."
                },
            );
        }
        ui.add_space(6.0);
        // More may join before a later start
        let possible = later || (enough && participants.len() >= 2);
        let ready = !busy && when && possible && (picks == 0 || self.remove_picks);
        let button = match (later, plan) {
            (true, Some(_)) => "Save the plan",
            (true, None) => "Plan the draft",
            _ => "Start the draft",
        };
        let start = ui.add_enabled(ready, widgets::primary_button(button));
        if busy {
            ui.spinner();
        }
        let at = self
            .start
            .get()
            .filter(|_| later)
            .map(|t| (t, self.start.automatic));
        start.clicked().then(|| {
            let draft = StartDraft {
                settings: self.settings.clone(),
                remove_picks: self.remove_picks,
            };
            (draft, at)
        })
    }
}

/// Somebody who is in two divisions can only be picked once.
fn count(pool: Option<&[PoolPlayer]>, divisions: &[Division]) -> usize {
    let within = pool
        .unwrap_or_default()
        .iter()
        .filter(|p| divisions.contains(&p.division));
    within.map(|p| p.pdga_number).collect::<HashSet<_>>().len()
}
