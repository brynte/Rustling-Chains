//! The trading window with its countdown, and the warning about empty slots.

use crate::draft_plan;
use crate::league::names;
use crate::theme;
use crate::types::{DraftNow, ExchangeWindow, Missing, TournamentStatus};
use chrono::{DateTime, Local, Utc};
use egui::{Color32, RichText, Ui};

/// Less than this left is shown as urgent.
const URGENT: i64 = 24 * 3600;

struct Panel {
    color: Color32,
    title: String,
    /// What is counted down to.
    until: Option<DateTime<Utc>>,
    text: String,
}

pub fn seconds_to(time: DateTime<Utc>) -> i64 {
    time.signed_duration_since(Utc::now()).num_seconds()
}

pub fn local(time: DateTime<Utc>) -> String {
    time.with_timezone(&Local).format("%A %-d %B, %H:%M").to_string()
}

fn describe(status: &TournamentStatus) -> Panel {
    let next = status.next.as_ref();
    match &status.window {
        ExchangeWindow::AllowedToExchange => {
            let title = "Your trading window is open".to_owned();
            let Some(next) = next else {
                return Panel {
                    color: theme::good(),
                    title,
                    until: None,
                    text: "It closes when the next competition starts. None is planned yet.".into(),
                };
            };
            let left = seconds_to(next.starts_at);
            let date = next.start_date.format("%A %-d %B %Y");
            Panel {
                color: if left < URGENT {
                    theme::warn()
                } else {
                    theme::good()
                },
                title,
                until: (left > 0).then_some(next.starts_at),
                text: if left > 0 {
                    format!(
                        "left until the day {} starts: {date}. The window closes when play begins.",
                        next.name
                    )
                } else {
                    format!("{} starts today. The window closes when play begins.", next.name)
                },
            }
        }
        ExchangeWindow::AllowedToReorder { window_opens_at } => {
            let opens = window_opens_at.to_utc();
            let when = if status.opens_after_draft {
                format!(
                    "It opens when the draft is done, or at the latest {}.",
                    local(opens)
                )
            } else {
                format!("It opens {}.", local(opens))
            };
            let mut text = format!("{when} Until then you can only change the order of your picks.");
            if let Some(next) = next {
                text += &format!(
                    " Next competition: {}, {}.",
                    next.name,
                    next.start_date.format("%-d %B %Y")
                );
            }
            Panel {
                color: theme::info(),
                title: "Your trading window opens in".into(),
                until: Some(opens),
                text,
            }
        }
        ExchangeWindow::Closed => Panel {
            color: theme::bad(),
            title: "Trading is closed".into(),
            until: None,
            text: format!(
                "{} is being played. The windows open again when it is over.",
                status.running.as_deref().unwrap_or("A competition")
            ),
        },
        ExchangeWindow::Bids { decided_next } => Panel {
            color: theme::info(),
            title: if decided_next.is_some() {
                "The bids are decided in"
            } else {
                "The bids wait until the competition is over"
            }
            .into(),
            until: *decided_next,
            text: "Free players are won by secret bids. There are no trading windows.".into(),
        },
        ExchangeWindow::NotScheduled => Panel {
            color: theme::info(),
            title: "No trading window yet".into(),
            until: None,
            text: if status.opens_after_draft {
                "It opens when the draft is done."
            } else {
                "It is set by the competitions, and none is planned."
            }
            .into(),
        },
    }
}

/// True when the countdown has ended, so that the status should be fetched again.
pub fn panel(ui: &mut Ui, status: &TournamentStatus) -> bool {
    if status.draft.is_some() {
        return false;
    }
    let p = describe(status);
    egui::Frame::new()
        .fill(p.color)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            let white = |text: String| RichText::new(text).color(Color32::WHITE);
            ui.label(white(p.title).strong().size(16.0));
            if let Some(until) = p.until {
                ui.label(white(countdown(seconds_to(until))).strong().size(30.0));
            }
            ui.label(white(p.text).size(14.0));
        });
    let Some(until) = p.until else { return false };
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    if seconds_to(until) > 0 {
        return false;
    }
    // Ask again now and then until the server agrees.
    let id = egui::Id::new(("window_refetch", status.tournament_id));
    let now = ui.input(|i| i.time);
    let last = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(f64::MIN);
    if now - last <= 10.0 {
        return false;
    }
    ui.data_mut(|d| d.insert_temp(id, now));
    true
}

/// For example "2 empty MPO slots and 1 empty FPO slot".
fn slots(missing: &[Missing]) -> String {
    let all: Vec<String> = missing
        .iter()
        .map(|m| {
            let s = if m.empty == 1 { "" } else { "s" };
            let division = m.division.map_or(String::new(), |d| format!("{} ", d.label()));
            format!("{} empty {division}slot{s}", m.empty)
        })
        .collect();
    match all.split_last() {
        Some((last, others)) if !others.is_empty() => format!("{} and {last}", others.join(", ")),
        _ => all.concat(),
    }
}

/// Warns about empty slots, if there are any. True when the button is clicked.
/// `name` is said where several tournaments are shown.
pub fn warning(ui: &mut Ui, status: &TournamentStatus, name: Option<&str>, button: bool) -> bool {
    if status.missing.is_empty() || status.draft.is_some() {
        return false;
    }
    let open = status.window == ExchangeWindow::AllowedToExchange;
    let left = status.next.as_ref().map(|n| seconds_to(n.starts_at));
    let urgent = open && left.is_some_and(|l| l < 3 * URGENT);
    let color = if urgent { theme::bad() } else { theme::warn() };
    let mut title = "Your roster is not full".to_owned();
    if let Some(name) = name {
        title = format!("Your roster in {name} is not full");
    }
    let slots = slots(&status.missing);
    let text = match (&status.window, &status.next) {
        (ExchangeWindow::AllowedToExchange, Some(next)) => format!(
            "You have {slots}. Fill them before {} starts on {}. Empty slots give no points.",
            next.name,
            next.start_date.format("%A %-d %B")
        ),
        (ExchangeWindow::AllowedToExchange, None) => {
            format!("You have {slots}. Fill them before the next competition.")
        }
        (ExchangeWindow::AllowedToReorder { window_opens_at }, _) => format!(
            "You have {slots}. You can fill them {}from {}.",
            if status.opens_after_draft {
                "in a draft, or "
            } else {
                ""
            },
            local(window_opens_at.to_utc())
        ),
        (ExchangeWindow::Closed, _) => {
            format!("You have {slots}. You can fill them when the competition is over.")
        }
        (ExchangeWindow::Bids { .. }, _) => {
            format!("You have {slots}. You can win free players by bids. Empty slots give no points.")
        }
        (ExchangeWindow::NotScheduled, _) if status.opens_after_draft => {
            format!("You have {slots}. You can fill them in a draft.")
        }
        (ExchangeWindow::NotScheduled, _) => {
            format!("You have {slots}. You can fill them when a trading window opens.")
        }
    };
    egui::Frame::new()
        .stroke(egui::Stroke::new(2.0, color))
        .fill(theme::card())
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!("⚠ {title}"))
                    .strong()
                    .size(16.0)
                    .color(theme::error()),
            );
            ui.label(text);
            button
                && ui
                    .button(if open { "Fill the roster" } else { "See your picks" })
                    .clicked()
        })
        .inner
}

/// Warns about players who are not registered for the next competition.
pub fn absent(ui: &mut Ui, status: &TournamentStatus, name: Option<&str>) {
    let Some(next) = status.next.as_ref().filter(|_| !status.not_playing.is_empty()) else {
        return;
    };
    let place = name.map_or(String::new(), |n| format!(" in {n}"));
    let (who, are) = (
        names(&status.not_playing),
        if status.not_playing.len() == 1 {
            "is"
        } else {
            "are"
        },
    );
    egui::Frame::new()
        .stroke(egui::Stroke::new(2.0, theme::warn()))
        .fill(theme::card())
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!("⚠ Not everyone in your roster{place} plays next"))
                    .strong()
                    .size(16.0)
                    .color(theme::error()),
            );
            ui.label(format!(
                "{who} {are} not registered for {} on {}. Those who do not play give no points.",
                next.name,
                next.start_date.format("%A %-d %B")
            ));
        });
}

fn draft_title(draft: &DraftNow) -> &'static str {
    match draft {
        DraftNow { paused: true, .. } => "The draft is paused",
        DraftNow { my_turn: true, .. } => "It is your turn in the draft",
        _ => "The draft is going on",
    }
}

/// Leads to the draft while it is going on, or when it has a time. Returns where it is when the button
/// is clicked.
pub fn draft(ui: &mut Ui, status: &TournamentStatus, name: Option<&str>) -> Option<i32> {
    let place = name.map_or(String::new(), |n| format!(" · {n}"));
    let Some(draft) = &status.draft else {
        let soon = status.draft_soon.as_ref()?;
        let open = draft_plan::panel(ui, &place, soon.starts_at, soon.automatic, |ui| {
            ui.button("Open the draft").clicked()
        });
        return open.then_some(soon.tournament_id);
    };
    let clicked = egui::Frame::new()
        .fill(if draft.my_turn {
            theme::warn()
        } else {
            theme::info()
        })
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!("{}{place}", draft_title(draft)))
                    .strong()
                    .size(16.0)
                    .color(Color32::WHITE),
            );
            ui.button("Open the draft").clicked()
        })
        .inner;
    clicked.then_some(draft.tournament_id)
}

/// One line about the window, for a list.
pub fn summary(status: &TournamentStatus) -> String {
    if let Some(draft) = &status.draft {
        return draft_title(draft).to_owned();
    }
    let mut text = match &status.window {
        ExchangeWindow::AllowedToExchange => match &status.next {
            Some(n) if seconds_to(n.starts_at) > 0 => {
                format!(
                    "Trading open · {} to {}",
                    countdown(seconds_to(n.starts_at)),
                    n.name
                )
            }
            Some(n) => format!("Trading open until {} starts today", n.name),
            None => "Trading open".to_owned(),
        },
        ExchangeWindow::AllowedToReorder { window_opens_at } => {
            format!(
                "Trading opens in {}",
                countdown(seconds_to(window_opens_at.to_utc()))
            )
        }
        ExchangeWindow::Closed => "Trading closed".to_owned(),
        ExchangeWindow::Bids { decided_next } => decided_next.map_or("Bids wait".to_owned(), |at| {
            format!("Bids decided in {}", countdown(seconds_to(at)))
        }),
        ExchangeWindow::NotScheduled => "No trading window yet".to_owned(),
    };
    if !status.missing.is_empty() {
        // Short, so that the countdown has room on a phone.
        let empty: i32 = status.missing.iter().map(|m| m.empty).sum();
        let s = if empty == 1 { "" } else { "s" };
        text = format!("⚠ {empty} empty slot{s} · {text}");
    }
    text
}

pub fn countdown(seconds: i64) -> String {
    let s = seconds.max(0);
    let (days, h, m, s) = (s / 86400, s / 3600 % 24, s / 60 % 60, s % 60);
    if days > 0 {
        format!("{days} d {h:02}:{m:02}:{s:02}")
    } else {
        format!("{h:02}:{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Division, NextCompetition};

    #[test]
    fn counts_down() {
        assert_eq!(countdown(3661), "01:01:01");
        assert_eq!(countdown(90000), "1 d 01:00:00");
        assert_eq!(countdown(-5), "00:00:00");
    }

    #[test]
    fn colours_and_slots() {
        let status = |hours: i64| {
            let starts_at = Utc::now() + chrono::Duration::hours(hours);
            TournamentStatus {
                tournament_id: 1,
                parent_id: None,
                name: "A".into(),
                member: true,
                draft: None,
                draft_soon: None,
                window: ExchangeWindow::AllowedToExchange,
                opens_after_draft: false,
                shared_slots: false,
                running: None,
                next: Some(NextCompetition {
                    name: "Open".into(),
                    start_date: starts_at.date_naive(),
                    starts_at,
                }),
                missing: vec![Missing {
                    division: Some(Division::Fpo),
                    empty: 1,
                }],
                not_playing: Vec::new(),
                rules: Default::default(),
                roster_in: 1,
                groups: Vec::new(),
            }
        };
        assert!(describe(&status(48)).color == theme::good());
        assert!(describe(&status(5)).color == theme::warn());
        // The day has begun: nothing left to count.
        assert!(describe(&status(-5)).until.is_none());
        assert!(summary(&status(-5)).starts_with("⚠ 1 empty slot · "));
    }
}
