//! Adding all the competitions of a ready-made list to a tournament.

use crate::api::Load;
use crate::background::Work;
use crate::types::{Competition, CompetitionList, ListedCompetition};
use crate::widgets::{self, Cx};
use chrono::NaiveDate;
use serde_json::json;
use std::collections::HashSet;

pub const LISTS: &str = "/competition-lists";

pub struct ListDialog {
    lists: Load<Vec<CompetitionList>>,
    list: Option<i32>,
    /// Those in the list that the user does not want.
    without: HashSet<i32>,
}

pub enum Outcome {
    Open,
    Closed,
    Add(Vec<Work>),
}

/// Why one in a list cannot be added.
fn hinder(
    c: &ListedCompetition,
    there: &[Competition],
    coming: &[Work],
    today: NaiveDate,
) -> Option<&'static str> {
    let added = match c.event_id {
        Some(id) => {
            there.iter().any(|t| t.competition_id == id)
                || coming.iter().any(|w| w.event.map(|e| e as i32) == Some(id))
        }
        None => {
            there
                .iter()
                .any(|t| t.name == c.name && t.start_date == c.start_date)
                || coming.iter().any(|w| w.event.is_none() && w.name == c.name)
        }
    };
    if added {
        Some("Already added")
    } else if c.start_date < today {
        Some("Has started")
    } else {
        None
    }
}

fn work(tournament: i32, c: &ListedCompetition) -> Work {
    let base = format!("/fantasy-tournament/{tournament}");
    let (path, body) = match c.event_id {
        Some(id) => (
            format!("{base}/competition/add"),
            json!({"competition_id": id, "level": c.level}),
        ),
        None => (
            format!("{base}/placeholder"),
            json!({"name": c.name, "level": c.level, "start_date": c.start_date}),
        ),
    };
    Work {
        tournament,
        name: c.name.clone(),
        event: c.event_id.map(|id| id as u32),
        replaces: None,
        path,
        body,
    }
}

impl ListDialog {
    pub fn new(cx: &Cx) -> Self {
        Self {
            lists: Load::new(cx.api.get(LISTS)),
            list: None,
            without: HashSet::new(),
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, cx: &Cx, tournament: i32, there: &[Competition]) -> Outcome {
        self.lists.poll(cx.api);
        let coming: Vec<Work> = cx.background.of(tournament).cloned().collect();
        let today = chrono::Utc::now().date_naive();
        let mut chosen = Vec::new();
        let ((send, cancel), close) = widgets::dialog(ctx, "Add a list", |ui| {
            widgets::loaded(ui, &self.lists, |ui, lists| {
                if lists.is_empty() {
                    widgets::muted(ui, "There are no lists yet. An admin of the site can make them.");
                }
                ui.horizontal_wrapped(|ui| {
                    for l in lists {
                        let text = format!("{} ({})", l.name, l.competitions.len());
                        if ui.selectable_label(self.list == Some(l.id), text).clicked() {
                            self.list = Some(l.id);
                            self.without.clear();
                        }
                    }
                });
                let Some(list) = lists.iter().find(|l| Some(l.id) == self.list) else {
                    return;
                };
                egui::ScrollArea::vertical()
                    .id_salt("list")
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for c in &list.competitions {
                            let hinder = hinder(c, there, &coming, today);
                            let mut on = hinder.is_none() && !self.without.contains(&c.id);
                            let about = hinder.map_or_else(|| c.about(), |h| format!("{h} · {}", c.about()));
                            let text = format!("{}\n{about}", c.name);
                            let one = egui::Checkbox::new(&mut on, text);
                            if ui.add_enabled(hinder.is_none(), one).changed() {
                                if on {
                                    self.without.remove(&c.id);
                                } else {
                                    self.without.insert(c.id);
                                }
                            }
                            if on {
                                chosen.push(work(tournament, c));
                            }
                        }
                    });
            });
            let button = match chosen.len() {
                0 => "Add".to_owned(),
                1 => "Add 1 competition".to_owned(),
                n => format!("Add {n} competitions"),
            };
            widgets::dialog_buttons(ui, &button, !chosen.is_empty(), false)
        });
        if send {
            Outcome::Add(chosen)
        } else if cancel || close {
            Outcome::Closed
        } else {
            Outcome::Open
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Level;

    #[test]
    fn what_can_be_added() {
        let day = |d: &str| d.parse::<NaiveDate>().unwrap();
        let one = |event_id, start: &str| ListedCompetition {
            id: 1,
            event_id,
            name: "Open".into(),
            level: Level::ALL[0],
            start_date: day(start),
            end_date: None,
        };
        let today = day("2027-01-01");
        let (event, later) = (one(Some(7), "2027-05-01"), one(None, "2027-05-01"));
        assert_eq!(hinder(&event, &[], &[], today), None);
        assert_eq!(
            hinder(&one(Some(7), "2026-05-01"), &[], &[], today),
            Some("Has started")
        );
        // What is on its way counts
        assert_eq!(
            hinder(&event, &[], &[work(2, &event)], today),
            Some("Already added")
        );
        assert_eq!(
            hinder(&later, &[], &[work(2, &later)], today),
            Some("Already added")
        );
        assert_eq!(hinder(&later, &[], &[work(2, &event)], today), None);
        assert_eq!(work(2, &event).path, "/fantasy-tournament/2/competition/add");
        assert_eq!(work(2, &later).path, "/fantasy-tournament/2/placeholder");
    }
}
