//! The dialogs in which an admin changes things. One is open at a time.

use crate::api::{Api, Pending, Submit};
use crate::event_picker::EventPicker;
use crate::types::*;
use crate::widgets::{self, Cx};
use chrono::{NaiveDate, NaiveDateTime};
use egui::Ui;
use serde_json::{json, Value};

/// A change to send. Without a body it is a deletion.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    pub body: Option<Value>,
}

impl Change {
    fn post(path: String, body: Value) -> Self {
        Self {
            path,
            body: Some(body),
        }
    }

    pub fn delete(path: String) -> Self {
        Self { path, body: None }
    }

    fn send(&self, api: &Api) -> Pending<()> {
        match &self.body {
            Some(body) => api.post(&self.path, Some(body)),
            None => api.delete(&self.path),
        }
    }
}

pub enum Dialog {
    User {
        /// None for a new user.
        id: Option<i32>,
        name: String,
        email: String,
        password: String,
        admin: bool,
    },
    Password {
        id: i32,
        name: String,
        password: String,
    },
    Tournament(AdminTournament),
    Member {
        tournament: i32,
        /// None when someone is added.
        user: Option<i32>,
        adding: bool,
        status: InvitationStatus,
    },
    Pick {
        tournament: AdminTournament,
        members: Vec<i32>,
        user: Option<i32>,
        division: Division,
        slot: i32,
        number: String,
        /// The pick being changed, which can be removed.
        id: Option<i32>,
    },
    AddCompetition {
        tournament: i32,
        /// The competitions it already has.
        added: Vec<i32>,
        picker: EventPicker,
    },
    Competition {
        id: i32,
        name: String,
        level: Level,
        status: CompetitionStatus,
        start: String,
        end: String,
    },
    Score {
        tournament: i32,
        competition: i32,
        members: Vec<i32>,
        user: Option<i32>,
        number: String,
        score: i32,
        /// The score being changed, and whether an admin set it.
        old: Option<(i32, bool)>,
    },
    Confirm {
        title: String,
        text: String,
        button: &'static str,
        change: Change,
    },
}

const TIME: &str = "%Y-%m-%d %H:%M";

impl Dialog {
    pub fn new_user() -> Self {
        Self::User {
            id: None,
            name: String::new(),
            email: String::new(),
            password: String::new(),
            admin: false,
        }
    }

    pub fn user(u: &AdminUser) -> Self {
        Self::User {
            id: Some(u.id),
            name: u.username.clone(),
            email: u.email.clone().unwrap_or_default(),
            password: String::new(),
            admin: u.admin,
        }
    }

    pub fn competition(c: &AdminCompetition) -> Self {
        Self::Competition {
            id: c.id,
            name: c.name.clone(),
            level: c.level,
            status: c.status,
            start: c.start_date.to_string(),
            end: c
                .ended_at
                .map_or(String::new(), |t| t.naive_utc().format(TIME).to_string()),
        }
    }

    pub fn delete_tournament(t: &AdminTournament) -> Self {
        Self::Confirm {
            title: format!("Delete {}?", t.name),
            text: "All its picks, trades and scores are deleted too. This cannot be undone.".into(),
            button: "Delete",
            change: Change::delete(format!("/admin/tournament/{}", t.id)),
        }
    }

    pub fn remove_competition(tournament: i32, c: &AdminCompetition) -> Self {
        Self::Confirm {
            title: format!("Remove {}?", c.name),
            text: "Everyone loses the points they got from it in this tournament.".into(),
            button: "Remove",
            change: Change::delete(format!("/admin/tournament/{tournament}/competition/{}", c.id)),
        }
    }

    pub fn recalculate(tournament: i32, c: &AdminCompetition) -> Self {
        Self::Confirm {
            title: format!("Recalculate {}?", c.name),
            text: "Fetches the results from PDGA and gives points for the picks as they are now, \
                   also if they have changed since the competition. Points you have set by hand stay."
                .into(),
            button: "Recalculate",
            change: Change::post(
                format!("/admin/tournament/{tournament}/competition/{}/recalculate", c.id),
                Value::Null,
            ),
        }
    }

    fn title(&self) -> &str {
        match self {
            Self::User { id: None, .. } => "New user",
            Self::User { .. } => "Edit user",
            Self::Password { .. } => "New password",
            Self::Tournament(_) => "Tournament settings",
            Self::Member { adding: true, .. } => "Add participant",
            Self::Member { .. } => "Edit participant",
            Self::Pick { .. } => "Set pick",
            Self::AddCompetition { picker, .. } => picker.title(),
            Self::Competition { .. } => "Edit competition",
            Self::Score { .. } => "Set points",
            Self::Confirm { title, .. } => title,
        }
    }

    /// The change to send, or None while something is missing or wrong.
    fn change(&self) -> Option<Change> {
        let filled = |s: &str| !s.trim().is_empty();
        Some(match self {
            Self::User {
                id,
                name,
                email,
                password,
                admin,
            } => {
                if !filled(name) || (id.is_none() && (!filled(email) || password.chars().count() < 8)) {
                    return None;
                }
                let mut body = json!({"username": name.trim(), "email": email.trim(), "admin": admin});
                match id {
                    Some(id) => Change::post(format!("/admin/user/{id}"), body),
                    None => {
                        body["password"] = json!(password);
                        Change::post("/admin/user".into(), body)
                    }
                }
            }
            Self::Password { id, password, .. } => {
                if password.chars().count() < 8 {
                    return None;
                }
                Change::post(format!("/user/{id}/change_password"), json!(password))
            }
            Self::Tournament(t) => {
                if !filled(&t.name) || t.divisions.is_empty() || t.bench_size >= t.max_picks_per_user {
                    return None;
                }
                Change::post(
                    format!("/admin/tournament/{}", t.id),
                    json!({
                        "name": t.name.trim(),
                        "owner_id": t.owner_id,
                        "max_picks_per_user": t.max_picks_per_user,
                        "bench_size": t.bench_size,
                        "divisions": t.divisions,
                    }),
                )
            }
            Self::Member {
                tournament,
                user,
                status,
                ..
            } => Change::post(
                format!("/admin/tournament/{tournament}/member"),
                json!({"user_id": (*user)?, "status": status}),
            ),
            Self::Pick {
                tournament,
                user,
                division,
                slot,
                number,
                ..
            } => Change::post(
                format!("/admin/tournament/{}/pick", tournament.id),
                json!({
                    "user_id": (*user)?,
                    "division": division,
                    "slot": slot,
                    "pdga_number": number.trim().parse::<i32>().ok()?,
                }),
            ),
            Self::AddCompetition {
                tournament, picker, ..
            } => {
                let (path, body) = picker.request(*tournament)?;
                Change::post(path, body)
            }
            Self::Competition {
                id,
                name,
                level,
                status,
                start,
                end,
            } => {
                if !filled(name) {
                    return None;
                }
                let start: NaiveDate = start.trim().parse().ok()?;
                let end = if *status == CompetitionStatus::Finished && filled(end) {
                    Some(NaiveDateTime::parse_from_str(end.trim(), TIME).ok()?.and_utc())
                } else {
                    None
                };
                Change::post(
                    format!("/admin/competition/{id}"),
                    json!({
                        "name": name.trim(),
                        "level": level,
                        "status": status,
                        "start_date": start,
                        "ended_at": end,
                    }),
                )
            }
            Self::Score {
                tournament,
                competition,
                user,
                number,
                score,
                ..
            } => Change::post(
                format!("/admin/tournament/{tournament}/score"),
                json!({
                    "user_id": (*user)?,
                    "competition_id": competition,
                    "pdga_number": number.trim().parse::<i32>().ok()?,
                    "score": score,
                }),
            ),
            Self::Confirm { change, .. } => change.clone(),
        })
    }

    /// Draws the fields. Returns another dialog that a button leads to.
    fn fields(&mut self, ui: &mut Ui, me: i32, all: &Overview, coming: &[i32]) -> Option<Self> {
        let wide = f32::INFINITY;
        let mut next = None;
        match self {
            Self::User {
                id,
                name,
                email,
                password,
                admin,
            } => {
                ui.label("Username");
                ui.add(widgets::field(name).desired_width(wide));
                ui.label("E-mail address");
                ui.add(widgets::field(email).desired_width(wide));
                if id.is_none() {
                    ui.label("Password (at least 8 characters)");
                    ui.add(widgets::field(password).desired_width(wide));
                }
                let own = *id == Some(me);
                ui.add_enabled(!own, egui::Checkbox::new(admin, "Admin"))
                    .on_disabled_hover_text("You cannot remove your own admin rights");
                if let Some(id) = *id {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("New password").clicked() {
                            next = Some(Self::Password {
                                id,
                                name: name.clone(),
                                password: String::new(),
                            });
                        }
                        if ui.button("Log out everywhere").clicked() {
                            next = Some(Self::Confirm {
                                title: format!("Log out {name}?"),
                                text: "They must log in again in every browser.".into(),
                                button: "Log out",
                                change: Change::post(format!("/admin/user/{id}/logout"), Value::Null),
                            });
                        }
                        if !own && ui.button("Delete").clicked() {
                            next = Some(Self::Confirm {
                                title: format!("Delete {name}?"),
                                text: "Their picks, trades and scores in every tournament are deleted \
                                       too. This cannot be undone."
                                    .into(),
                                button: "Delete",
                                change: Change::delete(format!("/admin/user/{id}")),
                            });
                        }
                    });
                }
            }
            Self::Password { id, name, password } => {
                ui.label(format!("New password for {name} (at least 8 characters)"));
                ui.add(widgets::field(password).desired_width(wide));
                if *id != me {
                    widgets::muted(ui, "They are logged out everywhere.");
                }
            }
            Self::Tournament(t) => {
                ui.label("Name");
                ui.add(widgets::field(&mut t.name).desired_width(wide));
                ui.label("Owner");
                let mut owner = Some(t.owner_id);
                user_box(ui, all, &mut owner, all.users.iter().map(|u| u.id));
                t.owner_id = owner.unwrap_or(t.owner_id);
                ui.horizontal(|ui| {
                    ui.label("Picks per player");
                    ui.add(egui::DragValue::new(&mut t.max_picks_per_user).range(1..=50));
                });
                ui.horizontal(|ui| {
                    ui.label("Of them on the bench");
                    ui.add(egui::DragValue::new(&mut t.bench_size).range(0..=t.max_picks_per_user - 1));
                });
                ui.horizontal(|ui| {
                    ui.label("Divisions");
                    for d in Division::ALL {
                        let mut on = t.divisions.contains(&d);
                        if ui.checkbox(&mut on, d.label()).changed() {
                            t.divisions.retain(|x| *x != d);
                            if on {
                                t.divisions.push(d);
                            }
                        }
                    }
                });
            }
            Self::Member {
                tournament,
                user,
                adding,
                status,
            } => {
                if *adding {
                    user_box(ui, all, user, all.users.iter().map(|u| u.id));
                } else if let Some(id) = *user {
                    ui.label(all.username(id));
                }
                widgets::choice(ui, status, &InvitationStatus::ALL, InvitationStatus::label);
                if let (false, Some(id)) = (*adding, *user) {
                    ui.separator();
                    if ui.button("Remove from tournament").clicked() {
                        next = Some(Self::Confirm {
                            title: format!("Remove {}?", all.username(id)),
                            text: "Their picks and points in this tournament are deleted. This cannot be undone."
                                .into(),
                            button: "Remove",
                            change: Change::delete(format!("/admin/tournament/{tournament}/member/{id}")),
                        });
                    }
                }
            }
            Self::Pick {
                tournament,
                members,
                user,
                division,
                slot,
                number,
                id,
            } => {
                if id.is_none() {
                    user_box(ui, all, user, members.iter().copied());
                    if tournament.divisions.len() > 1 {
                        widgets::choice(ui, division, &tournament.divisions, Division::label);
                    }
                    ui.horizontal(|ui| {
                        ui.label("Slot");
                        ui.add(egui::DragValue::new(slot).range(1..=tournament.max_picks_per_user));
                    });
                } else {
                    let name = user.map_or("", |u| all.username(u));
                    ui.label(format!("{name}, {} slot {slot}", division.label()));
                }
                ui.label("The player's PDGA number");
                ui.add(widgets::field(number).desired_width(wide));
                widgets::muted(ui, "Works also when the trading window is closed.");
                if let Some(id) = id {
                    ui.separator();
                    if ui.button("Remove pick").clicked() {
                        next = Some(Self::Confirm {
                            title: "Remove the pick?".into(),
                            text: "The slot becomes empty. Points already given stay.".into(),
                            button: "Remove",
                            change: Change::delete(format!("/admin/tournament/{}/pick/{id}", tournament.id)),
                        });
                    }
                }
            }
            Self::AddCompetition { added, picker, .. } => {
                picker.show(ui, &[added.as_slice(), coming].concat());
                widgets::muted(ui, "If the competition is already on the site it keeps its tier.");
            }
            Self::Competition {
                name,
                level,
                status,
                start,
                end,
                ..
            } => {
                widgets::muted(ui, "Applies to every tournament that has this competition.");
                ui.label("Name");
                ui.add(widgets::field(name).desired_width(wide));
                ui.label("Level");
                widgets::choice(ui, level, &Level::ALL, Level::label);
                widgets::muted(ui, "Points already given change only when you recalculate.");
                ui.label("Status");
                widgets::choice(ui, status, &CompetitionStatus::ALL, CompetitionStatus::label);
                if *status != CompetitionStatus::Finished {
                    widgets::muted(ui, "Once it has started, the status follows PDGA by itself.");
                }
                ui.label("Starts (year-month-day)");
                ui.add(widgets::field(start).desired_width(wide));
                if start.trim().parse::<NaiveDate>().is_err() {
                    widgets::error(ui, "Write the date like 2026-06-28");
                }
                if *status == CompetitionStatus::Finished {
                    ui.label("Ended (UTC, empty for now)");
                    ui.add(widgets::field(end).desired_width(wide));
                    if !end.trim().is_empty() && NaiveDateTime::parse_from_str(end.trim(), TIME).is_err() {
                        widgets::error(ui, "Write the time like 2026-06-28 18:00");
                    }
                    widgets::muted(ui, "Decides when the trading windows open.");
                }
            }
            Self::Score {
                tournament,
                competition,
                members,
                user,
                number,
                score,
                old,
            } => {
                let name = all.competition(*competition).map_or("", |c| &c.name);
                widgets::muted(ui, name);
                if old.is_none() {
                    user_box(ui, all, user, members.iter().copied());
                    ui.label("The player's PDGA number");
                    ui.add(widgets::field(number).desired_width(wide));
                } else {
                    let name = user.map_or("", |u| all.username(u));
                    ui.label(format!("{name}, PDGA #{number}"));
                }
                ui.horizontal(|ui| {
                    ui.label("Points");
                    ui.add(egui::DragValue::new(score).range(-10_000..=10_000));
                });
                widgets::muted(
                    ui,
                    "Points set by hand are never changed by the automatic calculation.",
                );
                if let Some((id, manual)) = old {
                    ui.separator();
                    if ui.button("Remove points").clicked() {
                        next = Some(Self::Confirm {
                            title: "Remove the points?".into(),
                            text: if *manual {
                                "The automatic points come back if the competition is running or you \
                                 recalculate it."
                            } else {
                                "They come back if the competition is running or you recalculate it. \
                                 Set them to 0 instead to keep them away."
                            }
                            .into(),
                            button: "Remove",
                            change: Change::delete(format!("/admin/tournament/{tournament}/score/{id}")),
                        });
                    }
                }
            }
            Self::Confirm { text, .. } => {
                ui.label(text.as_str());
            }
        }
        next
    }
}

fn user_box(ui: &mut Ui, all: &Overview, user: &mut Option<i32>, ids: impl Iterator<Item = i32>) {
    egui::ComboBox::from_id_salt("user")
        .width(ui.available_width() - 10.0)
        .selected_text(user.map_or("Choose a user", |id| all.username(id)))
        .show_ui(ui, |ui| {
            for id in ids {
                ui.selectable_value(user, Some(id), all.username(id));
            }
        });
}

/// The open dialog, if any, and the change it is sending.
#[derive(Default)]
pub struct Editor {
    dialog: Option<Dialog>,
    submit: Submit,
}

impl Editor {
    pub fn open(&mut self, dialog: Dialog) {
        self.dialog = Some(dialog);
        self.submit = Submit::default();
    }

    /// Returns what was changed, once it has been.
    pub fn show(&mut self, ctx: &egui::Context, cx: &mut Cx, all: &Overview) -> Option<Change> {
        let dialog = self.dialog.as_mut()?;
        if self.submit.poll(cx.api) {
            let change = dialog.change();
            self.dialog = None;
            cx.toasts.add(ctx, "Saved");
            return change;
        }
        let mut coming: Vec<i32> = Vec::new();
        if let Dialog::AddCompetition {
            picker, tournament, ..
        } = dialog
        {
            picker.poll(ctx, cx.api);
            coming = cx
                .background
                .of(*tournament)
                .filter_map(|w| w.event)
                .map(|e| e as i32)
                .collect();
        }
        let title = dialog.title().to_owned();
        let change = dialog.change();
        let busy = self.submit.busy();
        let button = match dialog {
            Dialog::Confirm { button, .. } => button,
            Dialog::AddCompetition { picker, .. } => picker.button(),
            _ => "Save",
        };
        let ((next, (send, cancel)), close) = widgets::dialog(ctx, &title, |ui| {
            let next = ui
                .add_enabled_ui(!busy, |ui| dialog.fields(ui, cx.me, all, &coming))
                .inner;
            if let Some(e) = &self.submit.error {
                widgets::error(ui, e);
            }
            (next, widgets::dialog_buttons(ui, button, change.is_some(), busy))
        });
        if let (
            true,
            Dialog::AddCompetition {
                tournament, picker, ..
            },
        ) = (send, &*dialog)
        {
            if let Some(work) = picker.work(*tournament) {
                cx.background.add(cx.api, work);
                self.dialog = None;
            }
            return None;
        }
        // Built again: the fields may have changed in this very frame.
        if let (true, Some(change)) = (send, dialog.change()) {
            self.submit.start(change.send(cx.api));
        } else if let Some(next) = next {
            self.open(next);
        } else if (cancel || close) && !busy {
            self.dialog = None;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn competition(status: CompetitionStatus, start: &str, end: &str) -> Dialog {
        Dialog::Competition {
            id: 7,
            name: " Open ".into(),
            level: Level::Elite,
            status,
            start: start.into(),
            end: end.into(),
        }
    }

    #[test]
    fn competition_times() {
        use CompetitionStatus::*;
        let body = competition(Finished, "2026-06-28", "2026-06-30 18:05")
            .change()
            .unwrap()
            .body
            .unwrap();
        assert_eq!(body["name"], "Open");
        assert_eq!(body["start_date"], "2026-06-28");
        assert_eq!(body["ended_at"], "2026-06-30T18:05:00Z");
        // Only a finished competition has an end.
        let body = competition(Running, "2026-06-28", "2026-06-30 18:05")
            .change()
            .unwrap()
            .body;
        assert_eq!(body.unwrap()["ended_at"], Value::Null);
        assert!(competition(Finished, "28 June", "").change().is_none());
        assert!(competition(Finished, "2026-06-28", "yesterday")
            .change()
            .is_none());
    }

    #[test]
    fn new_users_need_everything() {
        let mut d = Dialog::new_user();
        assert!(d.change().is_none());
        if let Dialog::User {
            name,
            email,
            password,
            ..
        } = &mut d
        {
            (*name, *email, *password) = ("a".into(), "a@b.se".into(), "12345678".into());
        }
        assert_eq!(d.change().unwrap().path, "/admin/user");
    }
}
