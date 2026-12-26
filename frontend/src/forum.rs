//! The bulletin board that all users share: the list of posts.

use crate::api::{Load, Submit};
use crate::links;
use crate::route::Route;
use crate::theme;
use crate::widgets::{self, Cx};
use chrono::{DateTime, Utc};
use egui::{Id, RichText, Ui};
use serde::Deserialize;
use serde_json::json;

const EVERY: f64 = 60.0;
const LONGEST_TITLE: usize = 200;
pub const LONGEST_POST: usize = 10_000;

/// As the server knows them, and as the user does.
const TOPICS: [(&str, &str); 5] = [
    ("general", "General"),
    ("competitions", "Competitions"),
    ("players", "Players"),
    ("discs", "Discs & gear"),
    ("site", "About the site"),
];

#[derive(Clone, Debug, Deserialize)]
pub struct Post {
    pub id: i32,
    pub user_id: Option<i32>,
    pub user_name: Option<String>,
    pub topic: String,
    pub title: String,
    /// Only the beginning in the list.
    pub text: String,
    pub link: Option<String>,
    pub created_at: DateTime<Utc>,
    pub edited_at: Option<DateTime<Utc>>,
    pub pinned: bool,
    pub locked: bool,
    pub score: i64,
    pub vote: i32,
    pub comments: i64,
    pub seen_at: Option<DateTime<Utc>>,
    pub new_comments: i64,
    pub replies: i64,
}

#[derive(Clone, Debug, Deserialize)]
struct Posts {
    posts: Vec<Post>,
    more: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Sort {
    #[default]
    Hot,
    New,
    Top,
}

impl Sort {
    fn id(self) -> &'static str {
        match self {
            Self::Hot => "hot",
            Self::New => "new",
            Self::Top => "top",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Hot => "Hot",
            Self::New => "New",
            Self::Top => "Top",
        }
    }
}

/// What is listed. Remembered while the user reads a post.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct View {
    sort: Sort,
    topic: Option<&'static str>,
    page: u32,
}

impl View {
    fn path(self) -> String {
        let topic = self.topic.map_or(String::new(), |t| format!("&topic={t}"));
        format!("/forum?sort={}&page={}{topic}", self.sort.id(), self.page)
    }
}

struct NewPost {
    topic: &'static str,
    title: String,
    text: String,
    link: String,
    submit: Submit,
}

pub struct ForumPage {
    view: View,
    posts: Load<Posts>,
    asked: f64,
    new: Option<NewPost>,
    vote: Submit,
}

impl ForumPage {
    pub fn new(ui: &Ui, cx: &Cx) -> Self {
        let view = ui.data(|d| d.get_temp(Id::new("forum"))).unwrap_or_default();
        Self {
            view,
            posts: Load::new(cx.api.get(&View::path(view))),
            asked: ui.input(|i| i.time),
            new: None,
            vote: Submit::default(),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        self.posts.poll(cx.api);
        let now = ui.input(|i| i.time);
        if self.vote.poll(cx.api) || now - self.asked > EVERY {
            self.asked = now;
            self.posts.update(cx.api.get(&self.view.path()));
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(EVERY));

        let mut view = self.view;
        ui.horizontal_wrapped(|ui| {
            ui.heading("Bulletin board");
            if self.new.is_none() && ui.add(widgets::primary_button("New post")).clicked() {
                self.new = Some(NewPost {
                    topic: view.topic.unwrap_or(TOPICS[0].0),
                    title: String::new(),
                    text: String::new(),
                    link: String::new(),
                    submit: Submit::default(),
                });
            }
        });
        widgets::muted(
            ui,
            "For everyone at Rustling Chains, whatever tournament they play in.",
        );
        if self.compose(ui, cx) {
            // Where it is the first
            view = View {
                sort: Sort::New,
                topic: None,
                page: 0,
            };
            self.posts.reload(cx.api.get(&view.path()));
            self.view = view;
        }

        ui.horizontal_wrapped(|ui| {
            for sort in [Sort::Hot, Sort::New, Sort::Top] {
                if ui.selectable_label(view.sort == sort, sort.label()).clicked() {
                    view = View {
                        sort,
                        page: 0,
                        ..view
                    };
                }
            }
            let name = view.topic.map_or("All topics", topic_name);
            egui::ComboBox::from_id_salt("topic")
                .selected_text(name)
                .show_ui(ui, |ui| {
                    let all = [(None, "All topics")];
                    let all = all.into_iter().chain(TOPICS.map(|(id, name)| (Some(id), name)));
                    for (topic, name) in all {
                        if ui.selectable_label(view.topic == topic, name).clicked() {
                            view = View {
                                topic,
                                page: 0,
                                ..view
                            };
                        }
                    }
                });
        });
        if let Some(e) = &self.vote.error {
            widgets::error(ui, e);
        }

        let mut vote = None;
        widgets::loaded(ui, &self.posts, |ui, list| {
            if list.posts.is_empty() {
                widgets::muted(ui, "Nothing here yet. Write the first post!");
            }
            for p in &list.posts {
                if let Some(value) = row(ui, cx, p) {
                    vote = Some((p.id, value));
                }
            }
            if view.page > 0 || list.more {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(view.page > 0, egui::Button::new("⏴ Newer page"))
                        .clicked()
                    {
                        view.page -= 1;
                    }
                    if ui
                        .add_enabled(list.more, egui::Button::new("Next page ⏵"))
                        .clicked()
                    {
                        view.page += 1;
                    }
                });
            }
        });
        if let Some((id, value)) = vote.filter(|_| !self.vote.busy()) {
            let path = format!("/forum/post/{id}/vote");
            self.vote
                .start(cx.api.post(&path, Some(&json!({"value": value}))));
        }
        if view != self.view {
            self.view = view;
            self.posts.reload(cx.api.get(&view.path()));
        }
        ui.data_mut(|d| d.insert_temp(Id::new("forum"), view));
    }

    /// The form for a new post. True when it has been sent.
    fn compose(&mut self, ui: &mut Ui, cx: &mut Cx) -> bool {
        let Some(new) = &mut self.new else { return false };
        if new.submit.poll(cx.api) {
            cx.toasts.add(ui.ctx(), "Posted");
            self.new = None;
            return true;
        }
        let mut cancel = false;
        widgets::card(ui, |ui| {
            ui.label(RichText::new("New post").strong());
            ui.horizontal_wrapped(|ui| {
                for (id, name) in TOPICS {
                    ui.selectable_value(&mut new.topic, id, name);
                }
            });
            ui.add(
                widgets::field(&mut new.title)
                    .hint_text("Title")
                    .char_limit(LONGEST_TITLE)
                    .desired_width(f32::INFINITY),
            );
            writing(ui, &mut new.text, "Text (optional)", 5, LONGEST_POST);
            ui.add(
                widgets::field(&mut new.link)
                    .hint_text("Link (optional), https://…")
                    .char_limit(500)
                    .desired_width(f32::INFINITY),
            );
            if let Some(e) = &new.submit.error {
                widgets::error(ui, e);
            }
            let (post, no) =
                widgets::dialog_buttons(ui, "Post", !new.title.trim().is_empty(), new.submit.busy());
            cancel = no;
            if post {
                let body = json!({
                    "topic": new.topic,
                    "title": new.title,
                    "text": new.text,
                    "link": new.link,
                });
                new.submit.start(cx.api.post("/forum", Some(&body)));
            }
        });
        if cancel {
            self.new = None;
        }
        false
    }
}

/// A post in the list. Returns a new vote.
fn row(ui: &mut Ui, cx: &mut Cx, p: &Post) -> Option<i32> {
    let mut vote = None;
    let to = Route::ForumPost(p.id);
    widgets::card(ui, |ui| {
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(34.0);
                vote = votes_down(ui, p.score, p.vote);
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                about(ui, p, cx.me);
                if links::page(ui, RichText::new(&p.title).strong().size(17.0), to) {
                    *cx.go = Some(to);
                }
                if let Some(link) = &p.link {
                    links::web(ui, RichText::new(host(link)).size(14.0), link);
                }
                if !p.text.is_empty() {
                    let start = p.text.split_whitespace().collect::<Vec<_>>().join(" ");
                    let text = RichText::new(start).size(14.0).color(theme::muted());
                    let label = egui::Label::new(text).truncate().sense(egui::Sense::click());
                    if ui
                        .add(label)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        *cx.go = Some(to);
                    }
                }
                ui.horizontal_wrapped(|ui| {
                    if links::page(ui, RichText::new(comments(p.comments)).size(14.0), to) {
                        *cx.go = Some(to);
                    }
                    if p.replies > 0 {
                        ui.label(RichText::new(replies(p.replies)).size(14.0).color(theme::up()));
                    } else if p.seen_at.is_some() && p.new_comments > 0 {
                        let text = format!("{} new", p.new_comments);
                        ui.label(RichText::new(text).size(14.0).color(theme::up()));
                    }
                });
            });
        });
    });
    vote
}

/// Who wrote it, when and about what.
pub fn about(ui: &mut Ui, p: &Post, me: i32) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let small = |text: &str| RichText::new(text).size(13.0);
        for (is, text) in [(p.pinned, "Pinned"), (p.locked, "Locked")] {
            if is {
                ui.label(small(text).strong().color(theme::accent()));
            }
        }
        if p.seen_at.is_none() && p.user_id != Some(me) {
            ui.label(small("New").strong().color(theme::up()));
        }
        ui.label(small(topic_name(&p.topic)).strong());
        let edited = if p.edited_at.is_some() { " · edited" } else { "" };
        let text = format!(
            "{} · {}{edited}",
            writer(p.user_name.as_deref()),
            ago(Utc::now(), p.created_at)
        );
        ui.label(small(&text).color(theme::muted()));
    });
}

fn topic_name(id: &str) -> &'static str {
    TOPICS
        .iter()
        .find(|(t, _)| *t == id)
        .map_or("General", |(_, n)| n)
}

pub fn writer(name: Option<&str>) -> &str {
    name.unwrap_or("[deleted user]")
}

/// The arrows above and below the score. Returns a new vote: the same one again
/// takes it back.
fn votes_down(ui: &mut Ui, score: i64, vote: i32) -> Option<i32> {
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        arrows(ui, score, vote)
    })
    .inner
}

/// The arrows on both sides of the score.
pub fn votes(ui: &mut Ui, score: i64, vote: i32) -> Option<i32> {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        arrows(ui, score, vote)
    })
    .inner
}

fn arrows(ui: &mut Ui, score: i64, vote: i32) -> Option<i32> {
    let mut new = None;
    let color = |value: i32| match value {
        v if v != vote => theme::muted(),
        1 => theme::accent(),
        _ => theme::error(),
    };
    let mut arrow = |ui: &mut Ui, text: &str, value: i32, name: &str| {
        let text = RichText::new(text).size(18.0).color(color(value));
        let button = ui.add(egui::Button::new(text).frame(false));
        button
            .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, vote == value, name));
        if button.on_hover_text(name).clicked() {
            new = Some(if vote == value { 0 } else { value });
        }
    };
    arrow(ui, "⏶", 1, "Vote up");
    let text = RichText::new(score.to_string()).strong();
    ui.label(if vote == 0 { text } else { text.color(color(vote)) });
    arrow(ui, "⏷", -1, "Vote down");
    new
}

/// A field of several lines.
pub fn writing(ui: &mut Ui, text: &mut String, hint: &str, rows: usize, longest: usize) -> egui::Response {
    ui.add(
        egui::TextEdit::multiline(text)
            .hint_text(hint)
            .char_limit(longest)
            .desired_rows(rows)
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(9, 8)),
    )
}

/// What someone has written, where addresses are links.
pub fn written(ui: &mut Ui, text: &str) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        for line in text.lines() {
            let pieces = pieces(line);
            if pieces.iter().all(|(link, _)| !link) {
                ui.add(egui::Label::new(line).wrap());
                continue;
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.spacing_mut().interact_size.y = 18.0;
                for (link, piece) in pieces {
                    if link {
                        links::web(ui, piece, piece);
                    } else {
                        ui.label(piece);
                    }
                }
            });
        }
    });
}

/// The text in order, with whether each piece is an address.
fn pieces(line: &str) -> Vec<(bool, &str)> {
    let mut all = Vec::new();
    let mut rest = line;
    let start = |s: &str| {
        ["https://", "http://"]
            .into_iter()
            .filter_map(|p| s.find(p).map(|at| (at, p.len())))
            .min()
    };
    while let Some((at, scheme)) = start(rest) {
        let address = &rest[at..];
        let end = address.find(char::is_whitespace).unwrap_or(address.len());
        // What ends the sentence is not a part of it
        let address = address[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '"', '\'']);
        let whole = address.len() > scheme;
        let to = at + if whole { address.len() } else { scheme };
        if whole {
            if at > 0 {
                all.push((false, &rest[..at]));
            }
            all.push((true, address));
        } else {
            all.push((false, &rest[..to]));
        }
        rest = &rest[to..];
    }
    if !rest.is_empty() {
        all.push((false, rest));
    }
    all
}

/// "www.pdga.com" of an address.
pub fn host(link: &str) -> &str {
    let rest = link.split_once("://").map_or(link, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

pub fn comments(n: i64) -> String {
    match n {
        0 => "Comment".into(),
        1 => "1 comment".into(),
        n => format!("{n} comments"),
    }
}

fn replies(n: i64) -> String {
    match n {
        1 => "1 new reply to you".into(),
        n => format!("{n} new replies to you"),
    }
}

/// "3 h ago", or the date when it is long ago.
pub fn ago(now: DateTime<Utc>, at: DateTime<Utc>) -> String {
    let minutes = (now - at).num_minutes();
    match minutes {
        ..=0 => "just now".into(),
        1..=59 => format!("{minutes} min ago"),
        60..=1439 => format!("{} h ago", minutes / 60),
        1440..=43199 => format!("{} d ago", minutes / 1440),
        _ => at.with_timezone(&chrono::Local).format("%-d %b %Y").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_in_text() {
        assert_eq!(pieces("no links"), [(false, "no links")]);
        assert_eq!(
            pieces("See https://a.se/x?y=1, or (http://b.se)."),
            [
                (false, "See "),
                (true, "https://a.se/x?y=1"),
                (false, ", or ("),
                (true, "http://b.se"),
                (false, ").")
            ]
        );
        assert_eq!(pieces("https:// x"), [(false, "https://"), (false, " x")]);
        assert_eq!(
            pieces("åäö https://å.se/ö"),
            [(false, "åäö "), (true, "https://å.se/ö")]
        );
        assert!(pieces("").is_empty());
        assert_eq!(host("https://www.pdga.com/tour?x"), "www.pdga.com");
    }

    #[test]
    fn times() {
        let now = Utc::now();
        let t = |minutes| ago(now, now - chrono::Duration::minutes(minutes));
        assert_eq!(t(-3), "just now");
        assert_eq!((t(1), t(59)), ("1 min ago".into(), "59 min ago".into()));
        assert_eq!((t(60), t(1439)), ("1 h ago".into(), "23 h ago".into()));
        assert_eq!(t(1440 * 29), "29 d ago");
        assert!(!t(1440 * 30).contains("ago"));
    }

    #[test]
    fn paths() {
        assert_eq!(View::default().path(), "/forum?sort=hot&page=0");
        let v = View {
            sort: Sort::Top,
            topic: Some("discs"),
            page: 2,
        };
        assert_eq!(v.path(), "/forum?sort=top&page=2&topic=discs");
    }
}
