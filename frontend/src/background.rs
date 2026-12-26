//! Competitions that are being added while the user goes on with other things.
//! The server reads them from PDGA, which takes a while, so they are sent one
//! at a time.

use crate::api::{Api, Pending};
use crate::theme;
use crate::widgets;
use egui::Ui;
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub tournament: i32,
    /// What to call it: the name of the competition.
    pub name: String,
    /// The PDGA event, unless it is a placeholder.
    pub event: Option<u32>,
    /// The placeholder that it takes the place of.
    pub replaces: Option<i32>,
    pub path: String,
    pub body: Value,
}

#[derive(Default)]
pub struct Background {
    running: Option<(Work, Pending<()>)>,
    waiting: VecDeque<Work>,
    failed: Vec<(Work, String)>,
}

impl Background {
    pub fn add(&mut self, api: &Api, work: Work) {
        self.waiting.push_back(work);
        self.start_next(api);
    }

    fn start_next(&mut self, api: &Api) {
        if self.running.is_none() {
            if let Some(work) = self.waiting.pop_front() {
                let pending = api.post(&work.path, Some(&work.body));
                self.running = Some((work, pending));
            }
        }
    }

    /// What is on its way to a tournament.
    pub fn of(&self, tournament: i32) -> impl Iterator<Item = &Work> {
        self.running
            .iter()
            .map(|(w, _)| w)
            .chain(&self.waiting)
            .filter(move |w| w.tournament == tournament)
    }

    /// Returns what has just been added.
    pub fn poll(&mut self, api: &Api) -> Option<Work> {
        let (work, pending) = self.running.take()?;
        let done = match pending.try_take() {
            Ok(Ok(())) => Some(work),
            Ok(Err(e)) => {
                api.note_error(&e);
                self.failed.push((work, e));
                None
            }
            Err(pending) => {
                self.running = Some((work, pending));
                None
            }
        };
        self.start_next(api);
        done
    }

    /// Something is being added, or waits for it. It ends if the page is left.
    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// A strip at the bottom of the page, when there is something to tell.
    /// Returns its height.
    pub fn show(&mut self, ui: &mut Ui, api: &Api) -> f32 {
        if self.running.is_none() && self.failed.is_empty() {
            return 0.0;
        }
        let frame = egui::Frame::new()
            .fill(theme::card())
            .inner_margin(egui::Margin::symmetric(14, 8));
        let (mut again, mut close) = (None, None);
        let strip = egui::Panel::bottom("background").frame(frame).show(ui, |ui| {
            for (i, (work, error)) in self.failed.iter().enumerate() {
                widgets::error(ui, &format!("{} was not added: {error}", work.name));
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("Try again").clicked() {
                            again = Some(i);
                        }
                        if ui.button("Close").clicked() {
                            close = Some(i);
                        }
                    });
                });
            }
            if let Some((work, _)) = &self.running {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let many = match self.waiting.len() {
                        0 => String::new(),
                        n => format!("{} competitions: ", n + 1),
                    };
                    ui.add(egui::Label::new(format!("Adding {many}{}", work.name)).truncate());
                });
            }
        });
        if let Some(i) = again {
            let (work, _) = self.failed.remove(i);
            self.add(api, work);
        } else if let Some(i) = close {
            self.failed.remove(i);
        }
        strip.response.rect.height()
    }
}
