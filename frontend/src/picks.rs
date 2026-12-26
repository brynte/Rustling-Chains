//! A participant's picks, in one division or in all when they share the slots;
//! the user's own can be changed.

use crate::api::{Api, Load, Submit};
use crate::keepers::KeepersPanel;
use crate::league::Registered;
use crate::lineup::LineupPanel;
use crate::route::Route;
use crate::status;
use crate::theme;
use crate::tournament::status_path;
use crate::types::{Division, ExchangeWindow, Participant, Pick, Picks, TournamentStatus};
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};

pub struct PicksPage {
    tournament: i32,
    user: i32,
    participants: Load<Vec<Participant>>,
    divisions: Load<Vec<Division>>,
    max_picks: Load<i32>,
    status: Load<TournamentStatus>,
    /// None before it is known, and when the divisions share the slots.
    division: Option<Division>,
    picks: Option<Load<Picks>>,
    /// The picks as edited: each with the text of its number field.
    draft: Vec<(Pick, String)>,
    saved: Vec<Pick>,
    save: Submit,
    add: Option<(String, Submit)>,
    /// Only on the user's own page.
    lineup: Option<LineupPanel>,
    keepers: Option<KeepersPanel>,
    registered: Load<Option<Registered>>,
}

impl PicksPage {
    /// Something has happened to a trading window.
    pub fn refresh(&mut self, api: &Api) {
        self.status.reload(api.get(&status_path(self.tournament)));
    }

    pub fn new(cx: &Cx, tournament: i32, user: i32) -> Self {
        let base = format!("/fantasy-tournament/{tournament}");
        Self {
            tournament,
            user,
            participants: Load::new(cx.api.get(&format!("{base}/users"))),
            divisions: Load::new(cx.api.get(&format!("{base}/divisions"))),
            max_picks: Load::new(cx.api.get(&format!("{base}/max-picks"))),
            status: Load::new(cx.api.get(&status_path(tournament))),
            division: None,
            picks: None,
            draft: Vec::new(),
            saved: Vec::new(),
            save: Submit::default(),
            add: None,
            lineup: (user == cx.me).then(|| LineupPanel::new(cx, tournament)),
            keepers: None,
            registered: Load::new(cx.api.get(&format!("{base}/registered"))),
        }
    }

    /// `division` is None for all of them.
    fn path(&self, division: Option<Division>) -> String {
        let base = format!("/fantasy-tournament/{}/user/{}", self.tournament, self.user);
        match division {
            Some(d) => format!("{base}/picks/div/{}", d.label()),
            None => format!("{base}/roster"),
        }
    }

    fn fetch(&mut self, cx: &Cx, division: Option<Division>) {
        let pending = cx.api.get(&self.path(division));
        match &mut self.picks {
            Some(picks) if self.division == division => picks.reload(pending),
            _ => {
                self.picks = Some(Load::new(pending));
                self.draft.clear();
                self.saved.clear();
                self.save = Submit::default();
            }
        }
        self.division = division;
    }

    fn changed(&self) -> bool {
        self.draft.len() != self.saved.len()
            || self
                .draft
                .iter()
                .zip(&self.saved)
                .any(|((d, text), s)| d.slot != s.slot || text.trim() != s.pdga_number.to_string())
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.participants.poll(cx.api);
        self.max_picks.poll(cx.api);
        self.status.poll(cx.api);
        self.divisions.poll(cx.api);
        self.registered.poll(cx.api);
        if self.picks.is_none() && self.status.get().is_some() {
            let first = self
                .divisions
                .ok()
                .and_then(|l| l.iter().copied().find(|d| *d != Division::Unknown));
            if self.status.ok().is_some_and(|s| s.shared_slots) {
                self.fetch(cx, None);
            } else if first.is_some() {
                self.fetch(cx, first);
            }
        }
        if self.picks.as_mut().is_some_and(|p| p.poll(cx.api)) {
            if let Some(p) = self.picks.as_ref().and_then(|p| p.ok()) {
                self.saved = p.picks.clone();
                self.saved.sort_by_key(|p| p.slot);
                self.draft = self
                    .saved
                    .iter()
                    .map(|p| (p.clone(), p.pdga_number.to_string()))
                    .collect();
            }
        }
        if self.save.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Picks saved");
            self.status.reload(cx.api.get(&status_path(self.tournament)));
            if let Some(lineup) = &mut self.lineup {
                lineup.reload(cx);
            }
            self.fetch(cx, self.division);
        }

        let name = self
            .participants
            .ok()
            .and_then(|l| l.iter().find(|p| p.user.id == self.user))
            .map_or("Picks".to_owned(), |p| {
                if self.user == cx.me {
                    "Your picks".to_owned()
                } else {
                    format!("Picks by {}", p.user.username)
                }
            });
        ui.heading(name);
        if self.user == cx.me {
            if let Some(status) = self.status.ok().filter(|s| s.member) {
                if let Some(id) = status::draft(ui, status, None) {
                    *cx.go = Some(Route::Draft(id));
                }
                status::warning(ui, status, None, false);
                status::absent(ui, status, None);
                let bids = status.rules.bids.is_some();
                let keeps = status.rules.keepers.is_some();
                if status::panel(ui, status) {
                    self.status.reload(cx.api.get(&status_path(self.tournament)));
                }
                if bids && ui.button("Bid for free players").clicked() {
                    *cx.go = Some(Route::Bids(self.tournament));
                }
                if let Some(lineup) = &mut self.lineup {
                    lineup.show(ui, cx);
                }
                if keeps {
                    let id = self.tournament;
                    self.keepers
                        .get_or_insert_with(|| KeepersPanel::new(cx, id))
                        .show(ui, cx);
                }
            }
        }

        let divisions: Vec<Division> = self.divisions.ok().cloned().unwrap_or_default();
        if let Some(Err(e)) = self.divisions.get() {
            widgets::error(ui, e);
        }
        if divisions.len() > 1 && self.division.is_some() {
            // Changing division would throw away what was not saved.
            let locked = self.changed() || self.save.busy();
            let mut choice = self.division;
            ui.horizontal(|ui| {
                for d in divisions.into_iter().filter(|d| *d != Division::Unknown) {
                    let button = egui::Button::selectable(choice == Some(d), d.label());
                    if ui
                        .add_enabled(!locked || choice == Some(d), button)
                        .on_disabled_hover_text("Save or undo your changes first")
                        .clicked()
                    {
                        choice = Some(d);
                    }
                }
            });
            if choice != self.division {
                self.fetch(cx, choice);
            }
        }

        let own = match self.picks.as_ref().map(|p| p.get()) {
            None | Some(None) => {
                if self.divisions.get().is_none() || self.status.get().is_none() || self.picks.is_some() {
                    ui.spinner();
                }
                return;
            }
            Some(Some(Err(e))) => return widgets::error(ui, e),
            Some(Some(Ok(p))) => p.owner,
        };
        if self.draft.is_empty() {
            widgets::muted(ui, "No picks yet.");
        }
        // Nothing can be changed beside a draft.
        let window = self.status.ok().filter(|s| s.draft.is_none()).map(|s| &s.window);
        // Reordering is allowed when no competition is running.
        let editable = own
            && !self.save.busy()
            && matches!(
                window,
                Some(
                    ExchangeWindow::AllowedToExchange
                        | ExchangeWindow::AllowedToReorder { .. }
                        | ExchangeWindow::Bids { .. }
                )
            );
        let can_trade = window == Some(&ExchangeWindow::AllowedToExchange);
        let whole = self.status.ok().is_some_and(|s| !s.groups.is_empty());
        if let Some(status) = self.status.ok().filter(|_| whole) {
            crate::whole_roster::explain(ui, status);
        }
        self.list(ui, cx, own, editable, can_trade, whole);
        if own {
            self.buttons(ui, cx, editable, can_trade);
        }
        self.add_dialog(ui.ctx(), cx);
    }

    fn list(&mut self, ui: &mut Ui, cx: &mut Cx, own: bool, editable: bool, can_trade: bool, whole: bool) {
        let count = self.draft.len();
        let all = self.division.is_none();
        let mut swap = None;
        let captain = self.lineup.as_ref().and_then(|l| l.captain());
        let registered = self.registered.ok().and_then(|r| r.as_ref());
        for (i, (pick, text)) in self.draft.iter_mut().enumerate() {
            egui::Frame::new()
                .fill(theme::card())
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let mut who = cx.who(self.tournament, pick.pdga_number, "roster");
                    if own && ui.available_width() < 450.0 {
                        // Beside the buttons there must be room for the name
                        who.large = 72.0;
                    }
                    let mut right = 0.0;
                    let line = ui.horizontal(|ui| {
                        who.portrait(ui, 44.0);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if own {
                                let down = ui.add_enabled(editable && i + 1 < count, egui::Button::new("⏷"));
                                if down.on_hover_text("Move down").clicked() {
                                    swap = Some((i, i + 1));
                                }
                                let up = ui.add_enabled(editable && i > 0, egui::Button::new("⏶"));
                                if up.on_hover_text("Move up").clicked() {
                                    swap = Some((i - 1, i));
                                }
                                ui.add_enabled(
                                    editable && can_trade,
                                    widgets::field(text).desired_width(70.0),
                                )
                                .on_hover_text("PDGA number");
                            }
                            right = who.arrow(ui);
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                let same = text.trim() == pick.pdga_number.to_string();
                                let name = match &pick.name {
                                    _ if !same => "New player (save to see the name)",
                                    Some(name) => name,
                                    None => "Unknown player",
                                };
                                ui.add(egui::Label::new(RichText::new(name).strong()).truncate());
                                let word = if whole { "Priority" } else { "Slot" };
                                let mut under = format!("{word} {}", pick.slot);
                                if let Some(d) = pick.division.filter(|_| all && same) {
                                    under += &format!(" · {}", d.label());
                                }
                                if !own {
                                    under += &format!(" · PDGA #{}", pick.pdga_number);
                                }
                                if pick.benched {
                                    under += " · Bench";
                                }
                                if same && captain == Some(pick.pdga_number) {
                                    under += " · Captain";
                                }
                                if let Some(r) = registered.filter(|_| same) {
                                    under += r.mark(pick.pdga_number, pick.division);
                                }
                                ui.add(
                                    egui::Label::new(RichText::new(under).small().color(theme::muted()))
                                        .truncate(),
                                );
                            });
                        });
                    });
                    who.show(ui, line.response.rect, right);
                });
        }
        if let Some((a, b)) = swap {
            swap_players(&mut self.draft, a, b);
        }
    }

    fn buttons(&mut self, ui: &mut Ui, cx: &Cx, editable: bool, can_trade: bool) {
        let changed = self.changed();
        let numbers: Option<Vec<i32>> = self.draft.iter().map(|(_, t)| t.trim().parse().ok()).collect();
        let problem = match &numbers {
            None => Some("Every PDGA number must be digits only"),
            Some(n) if has_duplicates(n) => Some("The same player is picked twice"),
            _ => None,
        };
        if let Some(p) = problem {
            widgets::error(ui, p);
        }
        if let Some(e) = &self.save.error {
            widgets::error(ui, e);
        }
        ui.horizontal_wrapped(|ui| {
            let save = ui.add_enabled(
                editable && changed && problem.is_none(),
                widgets::primary_button("Save picks"),
            );
            if let (true, Some(numbers)) = (save.clicked(), &numbers) {
                let picks: Vec<Pick> = self
                    .draft
                    .iter()
                    .zip(numbers)
                    .map(|((p, _), n)| Pick {
                        pdga_number: *n,
                        name: None,
                        ..p.clone()
                    })
                    .collect();
                self.save
                    .start(cx.api.post(&self.path(self.division), Some(&picks)));
            }
            if ui
                .add_enabled(editable && changed, egui::Button::new("Undo"))
                .clicked()
            {
                self.draft = self
                    .saved
                    .iter()
                    .map(|p| (p.clone(), p.pdga_number.to_string()))
                    .collect();
                self.save.error = None;
            }
            let max = self.max_picks.ok().copied().unwrap_or(0);
            let room = (self.draft.len() as i32) < max;
            if ui
                .add_enabled(
                    editable && can_trade && room && !changed,
                    egui::Button::new("Add pick"),
                )
                .clicked()
            {
                self.add = Some(Default::default());
            }
            if self.save.busy() {
                ui.spinner();
            }
            widgets::muted(ui, &format!("{} of {max} picks", self.draft.len()));
        });
    }

    fn add_dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let path = self.path(self.division);
        let division = self.division;
        let Some((number, submit)) = &mut self.add else {
            return;
        };
        if submit.poll(cx.api) {
            cx.toasts.add(ctx, "Pick added");
            self.add = None;
            self.fetch(cx, division);
            self.status.reload(cx.api.get(&status_path(self.tournament)));
            return;
        }
        let ((send, cancel), close) = widgets::dialog(ctx, "Add pick", |ui| {
            ui.label(match division {
                Some(d) => format!("PDGA number of the {} player", d.label()),
                None => "PDGA number of the player, from any division".to_owned(),
            });
            let field = ui.add(widgets::field(number).desired_width(f32::INFINITY));
            if number.is_empty() && ui.memory(|m| m.focused().is_none()) {
                field.request_focus();
            }
            // Read after the field, which may get digits and Enter in one frame.
            let parsed = number.trim().parse::<i32>().ok();
            let taken = parsed.is_some_and(|n| self.saved.iter().any(|p| p.pdga_number == n));
            if parsed.is_none() && !number.trim().is_empty() {
                widgets::error(ui, "Only digits, please");
            }
            if taken {
                widgets::error(ui, "You have already picked this player");
            }
            if let Some(e) = &submit.error {
                let not_found = "No such player. Players are known once a competition they play in is added.";
                widgets::error(ui, if e == "Not found" { not_found } else { e });
            }
            let ready = parsed.is_some() && !taken;
            let (ok, cancel) = widgets::dialog_buttons(ui, "Add", ready, submit.busy());
            (
                ok || (ready && !submit.busy() && widgets::entered(ui, &field)),
                cancel,
            )
        });
        if let (true, Ok(n)) = (send, number.trim().parse::<i32>()) {
            let slot = free_slot(&self.saved);
            submit.start(match division {
                Some(_) => cx.api.put(&format!("{path}/{slot}/{n}")),
                None => {
                    let pick = Pick {
                        slot,
                        pdga_number: n,
                        name: None,
                        benched: false,
                        division: None,
                    };
                    cx.api.post(&path, Some(&[pick]))
                }
            });
        } else if (cancel || close) && !submit.busy() {
            self.add = None;
        }
    }
}

/// Moves two players between their slots; the slots (and the bench) stay put.
fn swap_players(draft: &mut [(Pick, String)], a: usize, b: usize) {
    draft.swap(a, b);
    let (slot, benched) = (draft[a].0.slot, draft[a].0.benched);
    draft[a].0.slot = draft[b].0.slot;
    draft[a].0.benched = draft[b].0.benched;
    draft[b].0.slot = slot;
    draft[b].0.benched = benched;
}

fn has_duplicates(numbers: &[i32]) -> bool {
    numbers.iter().enumerate().any(|(i, n)| numbers[..i].contains(n))
}

/// The lowest slot without a pick.
fn free_slot(picks: &[Pick]) -> i32 {
    (1..).find(|s| picks.iter().all(|p| p.slot != *s)).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(slot: i32, pdga_number: i32, benched: bool) -> Pick {
        Pick {
            slot,
            pdga_number,
            name: None,
            benched,
            division: None,
        }
    }

    #[test]
    fn swapping_keeps_slots_in_order() {
        let mut d = vec![
            (pick(1, 10, false), "10".into()),
            (pick(2, 20, true), "20".into()),
        ];
        swap_players(&mut d, 0, 1);
        assert_eq!(d[0].0, pick(1, 20, false));
        assert_eq!(d[1].0, pick(2, 10, true));
    }

    #[test]
    fn slots_and_duplicates() {
        assert_eq!(free_slot(&[]), 1);
        assert_eq!(free_slot(&[pick(1, 1, false), pick(3, 3, false)]), 2);
        assert!(has_duplicates(&[1, 2, 1]));
        assert!(!has_duplicates(&[1, 2, 3]));
    }
}
