//! Where admins make lists of competitions for the owners of tournaments.

use crate::api::{Load, Submit};
use crate::event_picker::EventPicker;
use crate::list_dialog::LISTS;
use crate::types::CompetitionList;
use crate::widgets::{self, Cx};
use egui::Ui;

enum Dialog {
    /// None is a new list.
    Name(Option<i32>, String),
    Add(i32, EventPicker),
    Delete(i32, String),
}

pub struct ListAdmin {
    lists: Load<Vec<CompetitionList>>,
    dialog: Option<Dialog>,
    submit: Submit,
    /// The one whose cross has been clicked, as list and competition.
    remove: Submit,
}

impl ListAdmin {
    pub fn new(cx: &Cx) -> Self {
        Self {
            lists: Load::new(cx.api.get(LISTS)),
            dialog: None,
            submit: Submit::default(),
            remove: Submit::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx, search: &str) {
        self.lists.poll(cx.api);
        if self.remove.poll(cx.api) {
            self.lists.reload(cx.api.get(LISTS));
        }
        widgets::muted(
            ui,
            "Those who own a tournament can add a whole list under Add competition. \
             Changing a list does not change the tournaments that have used it.",
        );
        if ui.add(widgets::primary_button("New list")).clicked() {
            self.open(Dialog::Name(None, String::new()));
        }
        if let Some(e) = &self.remove.error {
            widgets::error(ui, e);
        }
        let (mut open, mut remove) = (None, None);
        let busy = self.remove.busy();
        widgets::loaded(ui, &self.lists, |ui, lists| {
            if lists.is_empty() {
                widgets::muted(ui, "No lists yet.");
            }
            for list in lists.iter().filter(|l| l.name.to_lowercase().contains(search)) {
                widgets::section(ui, &list.name);
                ui.push_id(list.id, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Add competition").clicked() {
                            open = Some(Dialog::Add(list.id, EventPicker::default()));
                        }
                        if ui.button("Rename").clicked() {
                            open = Some(Dialog::Name(Some(list.id), list.name.clone()));
                        }
                        if ui.button("Delete list").clicked() {
                            open = Some(Dialog::Delete(list.id, list.name.clone()));
                        }
                    });
                    if list.competitions.is_empty() {
                        widgets::muted(ui, "Nothing in it yet.");
                    }
                    for c in &list.competitions {
                        ui.horizontal(|ui| {
                            let button = egui::Button::new("Remove");
                            if ui
                                .push_id(c.id, |ui| ui.add_enabled(!busy, button))
                                .inner
                                .clicked()
                            {
                                remove = Some((list.id, c.id));
                            }
                            ui.vertical(|ui| {
                                ui.add(egui::Label::new(&c.name).wrap());
                                widgets::muted(ui, &c.about());
                            });
                        });
                    }
                });
            }
        });
        if let Some((list, id)) = remove {
            let path = format!("/admin/competition-list/{list}/competition/{id}");
            self.remove.start(cx.api.delete(&path));
        }
        if let Some(dialog) = open {
            self.open(dialog);
        }
        self.dialog(ui.ctx(), cx);
    }

    fn open(&mut self, dialog: Dialog) {
        self.dialog = Some(dialog);
        self.submit = Submit::default();
    }

    fn dialog(&mut self, ctx: &egui::Context, cx: &mut Cx) {
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        if self.submit.poll(cx.api) {
            self.lists.reload(cx.api.get(LISTS));
            if let Dialog::Add(_, picker) = dialog {
                // There are usually more to add
                cx.toasts.add(ctx, "Added to the list");
                picker.next();
            } else {
                self.dialog = None;
                return;
            }
        }
        let submit = &mut self.submit;
        let busy = submit.busy();
        let (title, button) = match dialog {
            Dialog::Name(None, _) => ("New list", "Create"),
            Dialog::Name(..) => ("Rename list", "Save"),
            Dialog::Add(_, picker) => {
                picker.poll(ctx, cx.api, None);
                ("Add to the list", "Add")
            }
            Dialog::Delete(..) => ("Delete list", "Delete"),
        };
        let lists = self.lists.ok().map_or(&[][..], |l| l.as_slice());
        let ((send, cancel), close) = widgets::dialog(ctx, title, |ui| {
            let ready = match dialog {
                Dialog::Name(_, name) => {
                    ui.label("Name");
                    ui.add(
                        widgets::field(name)
                            .hint_text("e.g. DGPT 2027")
                            .desired_width(f32::INFINITY),
                    );
                    !name.trim().is_empty()
                }
                Dialog::Add(list, picker) => {
                    let added: Vec<i32> = lists
                        .iter()
                        .filter(|l| l.id == *list)
                        .flat_map(|l| l.competitions.iter().filter_map(|c| c.event_id))
                        .collect();
                    ui.add_enabled_ui(!busy, |ui| picker.show(ui, &added));
                    picker.request(0).is_some()
                }
                Dialog::Delete(_, name) => {
                    ui.label(format!("Delete {name}?"));
                    widgets::muted(ui, "Tournaments keep the competitions they have got from it.");
                    true
                }
            };
            if let Some(e) = &submit.error {
                widgets::error(ui, e);
            }
            widgets::dialog_buttons(ui, button, ready, busy)
        });
        if send {
            let base = "/admin/competition-list";
            match dialog {
                Dialog::Name(None, name) => submit.start(cx.api.post(base, Some(&name.trim()))),
                Dialog::Name(Some(id), name) => {
                    submit.start(cx.api.post(&format!("{base}/{id}"), Some(&name.trim())));
                }
                Dialog::Add(id, picker) => {
                    // The same body as when it is added to a tournament
                    if let Some((_, body)) = picker.request(0) {
                        submit.start(cx.api.post(&format!("{base}/{id}/competition"), Some(&body)));
                    }
                }
                Dialog::Delete(id, _) => submit.start(cx.api.delete(&format!("{base}/{id}"))),
            }
        } else if (cancel || close) && !busy {
            self.dialog = None;
        }
    }
}
