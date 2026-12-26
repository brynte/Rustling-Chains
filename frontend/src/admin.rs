//! The admin's overview of everything on the site.

use crate::admin_dialog::{Dialog, Editor};
use crate::api::Load;
use crate::broadcast::BroadcastAdmin;
use crate::list_admin::ListAdmin;
use crate::route::Route;
use crate::theme;
use crate::types::{is_placeholder, AdminCompetition, Overview};
use crate::widgets::{self, Cx};
use egui::{RichText, Ui};

pub const OVERVIEW: &str = "/admin/overview";

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Users,
    Tournaments,
    Competitions,
    Lists,
    Messages,
}

pub struct AdminPage {
    tab: Tab,
    overview: Load<Overview>,
    search: String,
    editor: Editor,
    lists: ListAdmin,
    messages: BroadcastAdmin,
}

impl AdminPage {
    pub fn new(cx: &Cx) -> Self {
        Self {
            tab: Tab::Users,
            overview: Load::new(cx.api.get(OVERVIEW)),
            search: String::new(),
            editor: Editor::default(),
            lists: ListAdmin::new(cx),
            messages: BroadcastAdmin::new(cx),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        ui.heading("Admin");
        if !cx.user.admin {
            return widgets::error(ui, "Only admins can see this page.");
        }
        self.overview.poll(cx.api);
        let editor = &mut self.editor;
        let tab = &mut self.tab;
        let search = &mut self.search;
        let lists = &mut self.lists;
        let messages = &mut self.messages;
        let mut changed = false;
        widgets::loaded(ui, &self.overview, |ui, all| {
            ui.horizontal_wrapped(|ui| {
                for (one, name, count) in [
                    (Tab::Users, "Users", all.users.len()),
                    (Tab::Tournaments, "Tournaments", all.tournaments.len()),
                    (Tab::Competitions, "Competitions", all.competitions.len()),
                ] {
                    ui.selectable_value(tab, one, format!("{name} ({count})"));
                }
                ui.selectable_value(tab, Tab::Lists, "Competition lists");
                ui.selectable_value(tab, Tab::Messages, "Messages");
            });
            if *tab == Tab::Messages {
                return messages.show(ui, cx);
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(widgets::field(search).hint_text("Search").desired_width(200.0));
                if *tab == Tab::Users && ui.add(widgets::primary_button("New user")).clicked() {
                    editor.open(Dialog::new_user());
                }
            });
            let wanted = search.trim().to_lowercase();
            let hit = |texts: &[&str]| texts.iter().any(|t| t.to_lowercase().contains(&wanted));
            match tab {
                Tab::Messages => {}
                Tab::Lists => lists.show(ui, cx, &wanted),
                Tab::Users => {
                    for u in &all.users {
                        let email = u.email.as_deref().unwrap_or("No e-mail address yet");
                        if !hit(&[&u.username, email]) {
                            continue;
                        }
                        let under = format!(
                            "{email} · {} · {}",
                            count(u.tournaments, "tournament"),
                            count(u.sessions, "session"),
                        );
                        let badge = u
                            .admin
                            .then(|| RichText::new("Admin").small().color(theme::accent()));
                        if widgets::row(ui, &u.username, &under, badge).clicked() {
                            editor.open(Dialog::user(u));
                        }
                    }
                }
                Tab::Tournaments => {
                    for t in &all.tournaments {
                        let owner = all.username(t.owner_id);
                        if !hit(&[&t.name, owner]) {
                            continue;
                        }
                        let main = t
                            .parent_id
                            .and_then(|p| all.tournaments.iter().find(|t| t.id == p));
                        let part = main.map_or(String::new(), |m| format!("Part of {} · ", m.name));
                        let under = format!(
                            "{part}Owner {owner} · {} · {} · {}",
                            count(t.participants, "participant"),
                            count(t.competitions.len(), "competition"),
                            crate::roster_fields::describe(
                                t.max_picks_per_user,
                                t.bench_size,
                                t.shared_slots,
                                t.divisions.len()
                            ),
                        );
                        if widgets::row(ui, &t.name, &under, None).clicked() {
                            *cx.go = Some(Route::AdminTournament(t.id));
                        }
                    }
                }
                Tab::Competitions => {
                    for c in &all.competitions {
                        let used = all
                            .tournaments
                            .iter()
                            .filter(|t| t.competitions.contains(&c.id))
                            .count();
                        let under = format!("{} · in {}", describe(c), count(used, "tournament"));
                        if hit(&[&c.name, &c.id.to_string()])
                            && widgets::row(ui, &c.name, &under, None).clicked()
                        {
                            editor.open(Dialog::competition(c));
                        }
                    }
                }
            }
            changed = editor.show(ui.ctx(), cx, all).is_some();
        });
        if changed {
            self.overview.reload(cx.api.get(OVERVIEW));
        }
    }
}

pub fn describe(c: &AdminCompetition) -> String {
    let id = if is_placeholder(c.id) {
        "Placeholder".to_owned()
    } else {
        format!("PDGA {}", c.id)
    };
    format!(
        "{id} · {} · {} · {}",
        c.start_date,
        c.level.label(),
        c.status.label()
    )
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}
