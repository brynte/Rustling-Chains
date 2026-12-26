//! The user's own comments on the players on their list.

use crate::api::{Api, Submit};
use crate::forum::writing;
use crate::theme;
use crate::types::DraftNote;
use crate::widgets;
use egui::{CursorIcon, RichText, Sense, Ui};
use serde_json::json;
use std::collections::HashMap;

const LONGEST: usize = 500;

struct Edit {
    /// The row that it is written in
    row: egui::Id,
    player: i32,
    text: String,
}

#[derive(Default)]
pub struct Notes {
    all: HashMap<i32, String>,
    edit: Option<Edit>,
    save: Submit,
}

impl Notes {
    /// What the server has, unless a change is on its way there.
    pub fn arrived(&mut self, notes: &[DraftNote]) {
        if !self.save.busy() {
            self.all = notes.iter().map(|n| (n.pdga_number, n.text.clone())).collect();
        }
    }

    pub fn poll(&mut self, api: &Api) {
        if self.save.poll(api) {
            if let Some(e) = self.edit.take() {
                self.put(e.player, &e.text);
            }
        }
    }

    fn put(&mut self, player: i32, text: &str) {
        match text.trim() {
            "" => self.all.remove(&player),
            text => self.all.insert(player, text.to_owned()),
        };
    }

    /// The comment under a player, or a way to write one. `path` is where it is
    /// saved, without the player's number.
    pub fn show(&mut self, ui: &mut Ui, api: &Api, path: &str, player: i32) {
        let row = ui.id().with("note");
        let Some(edit) = self.edit.as_mut().filter(|e| e.row == row) else {
            let note = self.all.get(&player);
            let text = match note {
                Some(text) => RichText::new(format!("💬 {text}")).color(theme::up()),
                None => RichText::new("💬 Add a comment").color(theme::muted()),
            };
            let label = egui::Label::new(text.size(14.0)).wrap().sense(Sense::click());
            let label = ui.add(label).on_hover_cursor(CursorIcon::PointingHand);
            // Not while another one is being saved
            if label.on_hover_text("Only you see it").clicked() && !self.save.busy() {
                self.save = Submit::default();
                self.edit = Some(Edit {
                    row,
                    player,
                    text: note.cloned().unwrap_or_default(),
                });
            }
            return;
        };
        writing(ui, &mut edit.text, "Only you see this comment", 2, LONGEST);
        if let Some(e) = &self.save.error {
            widgets::error(ui, e);
        }
        let (save, cancel) = widgets::dialog_buttons(ui, "Save", true, self.save.busy());
        if save {
            let body = json!({"text": edit.text});
            self.save
                .start(api.post(&format!("{path}/{player}"), Some(&body)));
        } else if cancel {
            self.edit = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_comment_is_removed() {
        let mut notes = Notes::default();
        notes.arrived(&[DraftNote {
            pdga_number: 5,
            text: "Good in wind".into(),
        }]);
        notes.put(7, "  Long arm ");
        assert_eq!(
            (notes.all[&5].as_str(), notes.all[&7].as_str()),
            ("Good in wind", "Long arm")
        );
        notes.put(5, " \n");
        assert!(!notes.all.contains_key(&5));
    }
}
