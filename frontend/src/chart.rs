//! Lines, columns and small curves. What a chart says about one competition is
//! written under it, so that it works by touch as well as with a mouse.

use crate::theme::{self, Theme};
use egui::{pos2, vec2, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Ui};

const HEIGHT: f32 = 230.0;

const fn c(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// In an order where neighbours differ to the colour blind too.
const ON_DARK: [Color32; 8] = [
    c(0x338ced),
    c(0xe76624),
    c(0x00a888),
    c(0xd28e05),
    c(0xe24d8b),
    c(0x0aac23),
    c(0x9887ef),
    c(0xeb6263),
];
const ON_LIGHT: [Color32; 8] = [
    c(0x257de0),
    c(0xf47230),
    c(0x00b894),
    c(0xf2a600),
    c(0xee7fac),
    c(0x008a17),
    c(0x6a4ce2),
    c(0xec4647),
];
pub const COLOURS: usize = ON_DARK.len();

/// Those that there is no colour for are all grey.
pub fn colour(slot: Option<usize>) -> Color32 {
    let all = if theme::current() == Theme::Daylight {
        &ON_LIGHT
    } else {
        &ON_DARK
    };
    slot.and_then(|s| all.get(s)).copied().unwrap_or(theme::muted())
}

pub struct Line {
    pub name: String,
    /// Which of the colours.
    pub slot: Option<usize>,
    pub strong: bool,
    /// After each competition; it begins at 0 before the first.
    pub values: Vec<i32>,
}

/// Where on the way along the chart something is.
pub struct Stop {
    pub short: String,
    pub name: String,
}

/// Even steps that hold all the values.
fn ticks(low: i32, high: i32) -> Vec<i32> {
    let (low, high) = (low.min(0), high.max(1));
    let rough = f64::from(high - low) / 4.0;
    let size = 10_f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|m| m * size)
        .find(|s| *s >= rough)
        .unwrap_or(rough)
        .ceil()
        .max(1.0) as i32;
    let first = low.div_euclid(step);
    let last = (high + step - 1).div_euclid(step);
    (first..=last).map(|i| i * step).collect()
}

struct Plot {
    rect: Rect,
    low: f32,
    high: f32,
}
impl Plot {
    fn y(&self, v: i32) -> f32 {
        egui::remap(
            v as f32,
            self.low..=self.high,
            self.rect.bottom()..=self.rect.top(),
        )
    }
}

fn small() -> FontId {
    FontId::proportional(12.0)
}

/// The grid with its numbers.
fn frame(ui: &Ui, all: Rect, values: impl Iterator<Item = i32> + Clone, right: f32) -> Plot {
    let ticks = ticks(values.clone().min().unwrap_or(0), values.max().unwrap_or(0));
    let painter = ui.painter();
    let numbers: Vec<_> = ticks
        .iter()
        .map(|t| painter.layout_no_wrap(t.to_string(), small(), theme::muted()))
        .collect();
    let left = numbers.iter().map(|g| g.size().x).fold(0.0, f32::max) + 8.0;
    let plot = Plot {
        rect: Rect::from_min_max(all.min + vec2(left, 10.0), all.max - vec2(right, 22.0)),
        low: ticks[0] as f32,
        high: ticks[ticks.len() - 1] as f32,
    };
    for (t, number) in ticks.iter().zip(numbers) {
        let y = plot.y(*t);
        let line = if *t == 0 { theme::muted() } else { theme::line() };
        painter.hline(plot.rect.x_range(), y, Stroke::new(1.0, line));
        let at = pos2(
            plot.rect.left() - 8.0 - number.size().x,
            y - number.size().y / 2.0,
        );
        painter.galley(at, number, theme::muted());
    }
    plot
}

/// The dates that there is room for, and always the last.
fn dates(ui: &Ui, plot: &Plot, stops: &[Stop], x: impl Fn(usize) -> f32) {
    let mut free = f32::INFINITY;
    for (i, s) in stops.iter().enumerate().rev() {
        let text = ui
            .painter()
            .layout_no_wrap(s.short.clone(), small(), theme::muted());
        let half = text.size().x / 2.0;
        let middle = x(i).min(ui.clip_rect().right() - half - 2.0);
        if middle + half + 8.0 < free {
            free = middle - half;
            ui.painter().galley(
                pos2(middle - half, plot.rect.bottom() + 5.0),
                text,
                theme::muted(),
            );
        }
    }
}

/// The one pointed at, or else the one that was clicked.
fn chosen(ui: &Ui, response: &egui::Response, count: usize, x: impl Fn(usize) -> f32) -> Option<usize> {
    let nearest = |p: Pos2| (0..count).min_by(|a, b| (x(*a) - p.x).abs().total_cmp(&(x(*b) - p.x).abs()));
    if response.clicked() {
        let new = response.interact_pointer_pos().and_then(nearest);
        ui.data_mut(|d| {
            let old = d.get_temp::<Option<usize>>(response.id).flatten();
            d.insert_temp(response.id, if old == new { None } else { new });
        });
    }
    let kept = ui.data(|d| d.get_temp::<Option<usize>>(response.id)).flatten();
    response
        .hover_pos()
        .and_then(nearest)
        .or(kept)
        .filter(|i| *i < count)
}

/// Returns which competition to tell about.
pub fn lines(ui: &mut Ui, stops: &[Stop], lines: &[Line]) -> Option<usize> {
    let (all, response) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::click());
    let names = all.width() > 520.0 && lines.len() <= 4;
    let values = lines.iter().flat_map(|l| l.values.iter().copied());
    let plot = frame(ui, all, values, if names { 130.0 } else { 14.0 });
    let step = plot.rect.width() / stops.len().max(1) as f32;
    let x = |i: usize| plot.rect.left() + step * (i + 1) as f32;
    dates(ui, &plot, stops, x);
    let at = chosen(ui, &response, stops.len(), x);
    let painter = ui.painter();
    if let Some(i) = at {
        painter.vline(x(i), plot.rect.y_range(), Stroke::new(1.0, theme::muted()));
    }
    // Grey ones and then the strong ones on top
    let mut order: Vec<&Line> = lines.iter().collect();
    order.sort_by_key(|l| (l.slot.is_some(), l.strong));
    let mut ends: Vec<(f32, &str)> = Vec::new();
    for l in order {
        let colour = colour(l.slot);
        let width = if l.strong {
            3.0
        } else if l.slot.is_some() {
            2.0
        } else {
            1.0
        };
        let mut points = vec![pos2(plot.rect.left(), plot.y(0))];
        points.extend(l.values.iter().enumerate().map(|(i, v)| pos2(x(i), plot.y(*v))));
        painter.line(points, Stroke::new(width, colour));
        let last = at.unwrap_or(l.values.len().saturating_sub(1));
        if let Some(v) = l.values.get(last) {
            let p = pos2(x(last), plot.y(*v));
            painter.circle_filled(p, 6.0, theme::card());
            painter.circle_filled(p, 4.0, colour);
        }
        if let Some(v) = l.values.last() {
            ends.push((plot.y(*v), &l.name));
        }
    }
    ends.sort_by(|a, b| a.0.total_cmp(&b.0));
    if names && ends.windows(2).all(|w| w[1].0 - w[0].0 > 14.0) {
        for (y, name) in ends {
            let mut job =
                egui::text::LayoutJob::simple_singleline(name.to_owned(), small(), ui.visuals().text_color());
            job.wrap = egui::text::TextWrapping::truncate_at_width(116.0);
            let text = painter.layout_job(job);
            painter.galley(
                pos2(plot.rect.right() + 10.0, y - text.size().y / 2.0),
                text,
                theme::muted(),
            );
        }
    }
    at
}

/// What was got in each competition by itself.
pub fn columns(ui: &mut Ui, stops: &[Stop], values: &[i32]) -> Option<usize> {
    let (all, response) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT * 0.8), Sense::click());
    let plot = frame(ui, all, values.iter().copied(), 4.0);
    let step = plot.rect.width() / stops.len().max(1) as f32;
    let x = |i: usize| plot.rect.left() + step * (i as f32 + 0.5);
    dates(ui, &plot, stops, x);
    let at = chosen(ui, &response, stops.len(), x);
    let width = (step - 2.0).clamp(1.0, 24.0);
    for (i, v) in values.iter().enumerate() {
        let (a, b) = (plot.y(0), plot.y(*v));
        let bar = Rect::from_x_y_ranges(x(i) - width / 2.0..=x(i) + width / 2.0, a.min(b)..=a.max(b));
        let r = 4.0_f32.min(width / 2.0) as u8;
        let corners = if *v < 0 {
            egui::CornerRadius {
                sw: r,
                se: r,
                ..Default::default()
            }
        } else {
            egui::CornerRadius {
                nw: r,
                ne: r,
                ..Default::default()
            }
        };
        let mut colour = colour(Some(0));
        if at.is_some_and(|at| at != i) {
            colour = colour.gamma_multiply(0.55);
        }
        ui.painter().rect_filled(bar, corners, colour);
        // Only the best one, and only where it is
        if *v > 0 && values.iter().position(|o| Some(o) == values.iter().max()) == Some(i) {
            let above = pos2(x(i), bar.top() - 1.0);
            ui.painter().text(
                above,
                Align2::CENTER_BOTTOM,
                v,
                small(),
                ui.visuals().text_color(),
            );
        }
    }
    at
}

/// A curve as small as a word. All in a list have the same highest value.
pub fn spark(ui: &mut Ui, values: &[i32], highest: i32, colour: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(72.0, 24.0), Sense::hover());
    let rect = rect.shrink(3.0);
    let y = |v: i32| egui::remap_clamp(v as f32, 0.0..=highest.max(1) as f32, rect.bottom()..=rect.top());
    let step = rect.width() / values.len().max(1) as f32;
    let mut points = vec![pos2(rect.left(), y(0))];
    points.extend(
        values
            .iter()
            .enumerate()
            .map(|(i, v)| pos2(rect.left() + step * (i + 1) as f32, y(*v))),
    );
    if let Some(end) = points.last() {
        ui.painter().circle_filled(*end, 2.5, colour);
    }
    ui.painter().line(points, Stroke::new(1.5, colour));
}

/// The names of the lines and what they have after a competition, best first.
pub fn legend(ui: &mut Ui, lines: &[Line], at: Option<usize>) {
    let value = |l: &Line| {
        at.map_or(l.values.last(), |i| l.values.get(i))
            .copied()
            .unwrap_or(0)
    };
    let mut order: Vec<&Line> = lines.iter().collect();
    order.sort_by_key(|l| std::cmp::Reverse(value(l)));
    // Each stays in one piece, so the rows are laid out by hand
    let (gap, row, key) = (18.0, 24.0, 20.0);
    let widest = ui.available_width();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let (mut x, mut y) = (0.0, 0.0);
    let mut placed = Vec::new();
    for l in order {
        let ink = if l.strong {
            ui.visuals().strong_text_color()
        } else {
            theme::muted()
        };
        let number = ui.painter().layout_no_wrap(
            value(l).to_string(),
            font.clone(),
            ui.visuals().strong_text_color(),
        );
        let mut job = egui::text::LayoutJob::simple_singleline(l.name.clone(), font.clone(), ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(widest - key - number.size().x - 6.0);
        let name = ui.painter().layout_job(job);
        let width = key + number.size().x + 6.0 + name.size().x;
        if x > 0.0 && x + width > widest {
            (x, y) = (0.0, y + row);
        }
        placed.push((vec2(x, y), l, number, name));
        x += width + gap;
    }
    let (all, _) = ui.allocate_exact_size(vec2(widest, y + row), Sense::hover());
    for (at, l, number, name) in placed {
        let at = all.min + at;
        let line = Stroke::new(if l.strong { 4.0 } else { 3.0 }, colour(l.slot));
        ui.painter().hline(at.x..=at.x + 14.0, at.y + row / 2.0, line);
        let top = at.y + (row - name.size().y) / 2.0;
        let after = at.x + key + number.size().x + 6.0;
        ui.painter().galley(pos2(at.x + key, top), number, theme::muted());
        ui.painter().galley(pos2(after, top), name, theme::muted());
    }
}

/// The same numbers to read.
pub fn table(ui: &mut Ui, id: &str, stops: &[Stop], lines: &[Line]) {
    egui::ScrollArea::horizontal().id_salt(id).show(ui, |ui| {
        egui::Grid::new(id)
            .striped(true)
            .spacing([18.0, 6.0])
            .show(ui, |ui| {
                ui.label("");
                for l in lines {
                    ui.label(RichText::new(&l.name).strong());
                }
                ui.end_row();
                for (i, s) in stops.iter().enumerate() {
                    ui.label(format!("{} · {}", s.short, s.name));
                    for l in lines {
                        ui.label(l.values.get(i).map_or(String::new(), i32::to_string));
                    }
                    ui.end_row();
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::ticks;

    #[test]
    fn steps() {
        assert_eq!(ticks(0, 0), [0, 1]);
        assert_eq!(ticks(0, 100), [0, 25, 50, 75, 100]);
        assert_eq!(ticks(12, 1932), [0, 500, 1000, 1500, 2000]);
        assert_eq!(ticks(-30, 100), [-50, 0, 50, 100]);
        for high in 1..3000 {
            let t = ticks(0, high);
            assert!(
                t[0] == 0 && *t.last().unwrap() >= high && t.len() <= 6,
                "{high} {t:?}"
            );
        }
    }
}
