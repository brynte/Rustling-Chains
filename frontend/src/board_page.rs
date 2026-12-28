//! The results of a competition hole by hole, live or as far as one wants.

use crate::api::Load;
use crate::holes::{owner_names, to_par, Board, Card, Position, Row};
use crate::portrait;
use crate::route::Route;
use crate::theme;
use crate::types::{Division, User};
use crate::widgets::{self, Cx};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui};

/// The server gets new results once a minute.
const EVERY: f64 = 20.0;
const ROW: f32 = 42.0;
const HEAD: f32 = 58.0;
const CELL: f32 = 38.0;

const ACE: Color32 = Color32::from_rgb(0x8A, 0x5A, 0x00);
const EAGLE: Color32 = Color32::from_rgb(0x0F, 0x5A, 0x3C);
const BIRDIE: Color32 = Color32::from_rgb(0x2B, 0x7D, 0x46);
const BOGEY: Color32 = Color32::from_rgb(0x9A, 0x4A, 0x2C);
const WORSE: Color32 = Color32::from_rgb(0x8E, 0x1F, 0x2D);

pub struct BoardPage {
    tournament: i32,
    path: String,
    board: Load<Board>,
    fetched: Option<f64>,
    division: Option<Division>,
    /// None until the results are there.
    position: Option<Position>,
    ours: bool,
    /// The last hole that is shown has moved, and may be outside a narrow screen.
    moved: bool,
    /// Where the position is remembered while the app is open.
    memory: egui::Id,
}

impl BoardPage {
    pub fn new(cx: &Cx, tournament: i32, competition: i32) -> Self {
        let path = format!("/fantasy-tournament/{tournament}/competition/{competition}/board");
        Self {
            tournament,
            board: Load::new(cx.api.get(&path)),
            path,
            fetched: None,
            division: None,
            position: None,
            ours: false,
            moved: true,
            memory: egui::Id::new(("board", competition)),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let now = ui.input(|i| i.time);
        self.board.poll(cx.api);
        let fetched = *self.fetched.get_or_insert(now);
        let live = self.position.is_some_and(|p| p.after.is_none());
        if live && self.board.ok().is_some_and(|b| b.running) {
            if now - fetched >= EVERY {
                self.board.update(cx.api.get(&self.path));
                self.fetched = Some(now);
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(EVERY));
        }
        let Some(board) = self.board.ok() else {
            widgets::loaded(ui, &self.board, |_, _| {});
            widgets::muted(ui, "Old results are fetched from PDGA the first time.");
            return;
        };
        ui.heading(&board.name);
        if board.paused {
            ui.label("You have paused the results before the week of this competition.");
            if ui.button("Choose week").clicked() {
                *cx.go = Some(Route::Tournaments);
            }
            return;
        }
        let divisions = board.divisions();
        let Some(&first) = divisions.first() else {
            ui.label("There are no results yet.");
            return;
        };
        let mut division = self.division.filter(|d| divisions.contains(d)).unwrap_or(first);
        if divisions.len() > 1 {
            widgets::choice(ui, &mut division, &divisions, Division::label);
        }
        self.division = Some(division);
        let rounds = board.rounds(division);
        let remembered = ui.data(|d| d.get_temp::<Position>(self.memory));
        let before = *self
            .position
            .get_or_insert_with(|| match cx.user.results_from_start {
                true => remembered.unwrap_or_else(|| Position::start(&rounds)),
                false => Position::LIVE,
            });
        let position = controls(ui, before, &rounds, board.running);
        let card = rounds[position.index(&rounds)];
        widgets::choice(ui, &mut self.ours, &[false, true], |ours| match ours {
            false => "All players",
            true => "Only in our tournament",
        });
        if !card.course.is_empty() {
            widgets::muted(ui, &card.course);
        }
        let me = User {
            id: cx.me,
            username: String::new(),
        };
        let rows: Vec<(Row, String)> = card
            .rows(position.after)
            .into_iter()
            .map(|r| {
                let owners = owner_names(board.owners(r.player.id), &me);
                (r, owners)
            })
            .filter(|(_, owners)| !self.ours || !owners.is_empty())
            .collect();
        if rows.is_empty() {
            ui.label("Nobody in the tournament plays in this round.");
        } else {
            let last = position.after.unwrap_or(card.played());
            let moved = std::mem::take(&mut self.moved).then_some(last);
            table(ui, cx, self.tournament, card, &rows, moved);
            legend(ui);
        }
        if position != before {
            self.moved = true;
            self.position = Some(position);
            ui.data_mut(|d| d.insert_temp(self.memory, position));
            // There may be more to step to by now
            if board.running {
                self.board.update(cx.api.get(&self.path));
                self.fetched = Some(now);
            }
        }
    }
}

/// The rounds, and how much of the round is shown.
fn controls(ui: &mut Ui, now: Position, rounds: &[&Card], running: bool) -> Position {
    let mut new = now;
    let shown = now.index(rounds);
    if rounds.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            for (i, card) in rounds.iter().enumerate() {
                if ui.selectable_label(i == shown, &card.label).clicked() && i != shown {
                    new = Position {
                        round: Some(card.round),
                        // Someone who steps forward does not want to know how it ended
                        after: now.after.map(|_| 0),
                    };
                }
            }
        });
    }
    let card = rounds[shown];
    ui.horizontal_wrapped(|ui| {
        let back = now.back(rounds);
        let forward = now.forward(rounds);
        let button = |text: &str| egui::Button::new(text.to_owned()).min_size(vec2(44.0, 36.0));
        let step = ui.add_enabled(back.is_some(), button("⏴"));
        if step.on_hover_text("One hole back").clicked() {
            new = back.unwrap_or(now);
        }
        let step = ui.add_enabled(forward.is_some(), button("⏵"));
        if step.on_hover_text("One hole forward").clicked() {
            new = forward.unwrap_or(now);
        }
        match now.after {
            Some(_) => {
                let all = if running { "Show live" } else { "Show everything" };
                if ui.add(button(all)).clicked() {
                    new = Position::LIVE;
                }
                if ui.add(button("From the start")).clicked() {
                    new = Position::start(rounds);
                }
            }
            None if running => {
                if ui.add(button("⏸ Pause")).clicked() {
                    new = now.paused(rounds);
                }
            }
            None => {
                if ui.add(button("From the start")).clicked() {
                    new = Position::start(rounds);
                }
            }
        }
    });
    let text = match now.after {
        Some(n) => format!("{} · after {n} of {} holes", card.label, card.holes.len()),
        None if running => format!("{} · live, updated every minute", card.label),
        None => format!("{} · all holes", card.label),
    };
    ui.label(RichText::new(text).strong().color(theme::accent()));
    if running && now.after.is_some() && now.forward(rounds).is_none() {
        widgets::muted(ui, "Nobody has played further yet.");
    }
    new
}

/// `moved` is how many holes to bring into view.
fn table(
    ui: &mut Ui,
    cx: &mut Cx,
    tournament: i32,
    card: &Card,
    rows: &[(Row, String)],
    moved: Option<usize>,
) {
    let height = HEAD + ROW * rows.len() as f32;
    let wide = ui.available_width() > 620.0;
    // Place, name, total, round and holes played
    let columns: [f32; 5] = if wide {
        [44.0, 250.0, 48.0, 48.0, 58.0]
    } else {
        [34.0, 104.0, 36.0, 34.0, 38.0]
    };
    let left: f32 = columns.iter().sum();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (rect, _) = ui.allocate_exact_size(vec2(left, height), Sense::hover());
        players(ui, cx, tournament, rect, &columns, rows);
        let mut area = egui::ScrollArea::horizontal()
            .id_salt("holes")
            .auto_shrink([false, true]);
        if let Some(holes) = moved {
            let right = CELL * holes as f32;
            area = area.horizontal_scroll_offset((right - ui.available_width()).max(0.0));
        }
        area.show(ui, |ui| {
            let size = vec2(CELL * card.holes.len() as f32, height);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            holes(ui, rect, card, rows);
        });
    });
}

fn stripe(ui: &Ui, rect: Rect, i: usize) -> Rect {
    let row = Rect::from_min_size(
        pos2(rect.left(), rect.top() + HEAD + ROW * i as f32),
        vec2(rect.width(), ROW),
    );
    if i % 2 == 0 {
        ui.painter().rect_filled(row, 0.0, theme::card());
    }
    row
}

/// As much of the text as there is room for.
fn cut(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    ui.fonts_mut(|f| f.layout_job(job))
}

fn players(
    ui: &mut Ui,
    cx: &mut Cx,
    tournament: i32,
    rect: Rect,
    columns: &[f32; 5],
    rows: &[(Row, String)],
) {
    let small = FontId::proportional(12.0);
    let normal = FontId::proportional(15.0);
    let mut x = [0.0; 5];
    for i in 1..5 {
        x[i] = x[i - 1] + columns[i - 1];
    }
    let middle = |i: usize| rect.left() + x[i] + columns[i] / 2.0;
    for (i, title) in ["#", "", "Total", "Round", "Thru"].iter().enumerate() {
        let at = pos2(middle(i), rect.top() + HEAD - 8.0);
        ui.painter()
            .text(at, Align2::CENTER_BOTTOM, title, small.clone(), theme::muted());
    }
    let wide = columns[1] > 200.0;
    for (i, (r, owners)) in rows.iter().enumerate() {
        let row = stripe(ui, rect, i);
        if !ui.is_rect_visible(row) {
            continue;
        }
        let text = |ui: &Ui, i: usize, text: String, color| {
            let at = pos2(middle(i), row.center().y);
            ui.painter()
                .text(at, Align2::CENTER_CENTER, text, normal.clone(), color);
        };
        text(ui, 0, r.place.clone(), theme::muted());
        let mut name = Rect::from_min_size(pos2(rect.left() + x[1], row.top()), vec2(columns[1], ROW));
        if wide {
            let picture = Rect::from_center_size(pos2(name.left() + 17.0, row.center().y), vec2(32.0, 32.0));
            portrait::paint(ui, cx.api, r.player.id.unwrap_or(0), picture);
            name.min.x += 40.0;
        }
        let color = if owners.is_empty() {
            theme::text()
        } else {
            theme::accent()
        };
        let galley = cut(ui, &r.player.name, normal.clone(), color, name.width() - 4.0);
        let y = if owners.is_empty() {
            row.center().y - galley.size().y / 2.0
        } else {
            let under = cut(ui, owners, small.clone(), theme::muted(), name.width() - 4.0);
            ui.painter()
                .galley(pos2(name.left(), row.center().y + 3.0), under, theme::muted());
            row.center().y - galley.size().y + 3.0
        };
        ui.painter().galley(pos2(name.left(), y), galley, color);
        text(ui, 2, to_par(r.total), theme::text());
        // Not begun: when they do, if that is known
        let begun = r.thru > 0;
        text(
            ui,
            3,
            if begun { to_par(r.round) } else { "–".into() },
            theme::text(),
        );
        let thru = match (&r.player.tee_time, begun) {
            _ if r.thru == r.scores.len() => "F".to_owned(),
            (Some(time), false) if wide => time.clone(),
            (_, false) => "–".to_owned(),
            _ => r.thru.to_string(),
        };
        text(ui, 4, thru, theme::muted());
        let Some(id) = r.player.id else { continue };
        let link = ui
            .interact(name, ui.id().with(("board", id)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&r.player.name);
        link.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Link, true, &r.player.name));
        if link.clicked() {
            *cx.go = Some(Route::Player {
                tournament,
                player: id,
            });
        }
    }
}

fn holes(ui: &Ui, rect: Rect, card: &Card, rows: &[(Row, String)]) {
    let small = FontId::proportional(11.0);
    let normal = FontId::proportional(15.0);
    let x = |i: usize| rect.left() + CELL * (i as f32 + 0.5);
    for (i, h) in card.holes.iter().enumerate() {
        let line = |y: f32, text: String, font: &FontId, color| {
            let at = pos2(x(i), rect.top() + y);
            ui.painter()
                .text(at, Align2::CENTER_CENTER, text, font.clone(), color);
        };
        line(10.0, h.label.clone(), &normal, theme::text());
        line(28.0, format!("par {}", h.par), &small, theme::muted());
        let length = h.length.map_or(String::new(), |l| format!("{l} m"));
        line(43.0, length, &small, theme::muted());
    }
    for (row, (r, _)) in rows.iter().enumerate() {
        let line = stripe(ui, rect, row);
        if !ui.is_rect_visible(line) {
            continue;
        }
        for (i, (score, hole)) in r.scores.iter().zip(&card.holes).enumerate() {
            let at = pos2(x(i), line.center().y);
            match score {
                Some(throws) => mark(ui, at, *throws, hole.par, &throws.to_string()),
                None => {
                    ui.painter().circle_filled(at, 1.5, theme::line());
                }
            }
        }
    }
}

/// Round for better than par and square for worse, so that the colour is not
/// needed to tell them apart.
fn mark(ui: &Ui, at: egui::Pos2, throws: u8, par: i32, text: &str) {
    let p = ui.painter();
    let to_par = i32::from(throws) - par;
    let square = |size: f32| Rect::from_center_size(at, vec2(size, size));
    let mut color = Color32::WHITE;
    match to_par {
        _ if throws == 1 => {
            p.circle_filled(at, 13.0, ACE);
            p.circle_stroke(at, 10.5, Stroke::new(1.0, color));
        }
        ..=-2 => {
            p.circle_filled(at, 13.0, EAGLE);
            p.circle_stroke(at, 10.5, Stroke::new(1.0, color));
        }
        -1 => {
            p.circle_filled(at, 12.0, BIRDIE);
        }
        0 => color = theme::text(),
        1 => {
            p.rect_filled(square(22.0), 3.0, BOGEY);
        }
        _ => {
            p.rect_filled(square(25.0), 3.0, WORSE);
            p.rect_stroke(square(20.0), 2.0, Stroke::new(1.0, color), StrokeKind::Inside);
        }
    }
    p.text(at, Align2::CENTER_CENTER, text, FontId::proportional(14.0), color);
}

fn legend(ui: &mut Ui) {
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        for (name, throws, par) in [
            ("Ace", 1, 3),
            ("Eagle or better", 2, 4),
            ("Birdie", 2, 3),
            ("Bogey", 4, 3),
            ("Double bogey or worse", 5, 3),
        ] {
            let text = egui::WidgetText::from(RichText::new(name).small().color(theme::muted()));
            let galley = text.into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Small,
            );
            let size = vec2(34.0 + galley.size().x + 8.0, 30.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            mark(
                ui,
                pos2(rect.left() + 15.0, rect.center().y),
                throws,
                par,
                &throws.to_string(),
            );
            let at = pos2(rect.left() + 34.0, rect.center().y - galley.size().y / 2.0);
            ui.painter().galley(at, galley, theme::muted());
        }
    });
}
