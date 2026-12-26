//! A post on the bulletin board, with its comments as a tree.

use crate::api::{Load, Submit};
use crate::forum::{self, ago, votes, writer, writing, written, Post, LONGEST_POST};
use crate::links;
use crate::route::Route;
use crate::theme;
use crate::widgets::{self, Ask, Cx};
use chrono::{DateTime, Utc};
use egui::{RichText, Ui};
use serde::Deserialize;
use serde_json::json;
use std::collections::{HashMap, HashSet};

const EVERY: f64 = 15.0;
const LONGEST: usize = 5000;
/// Deeper ones are not moved further in.
const DEEPEST: usize = 8;

#[derive(Clone, Debug, Deserialize)]
struct Comment {
    id: i32,
    parent_id: Option<i32>,
    user_id: Option<i32>,
    user_name: Option<String>,
    text: String,
    created_at: DateTime<Utc>,
    edited_at: Option<DateTime<Utc>>,
    removed: bool,
    score: i64,
    vote: i32,
}

#[derive(Clone, Debug, Deserialize)]
struct Thread {
    post: Post,
    /// The oldest first.
    comments: Vec<Comment>,
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    Post,
    Comment(i32),
}

/// What is being written, under a comment or in its place.
struct Draft {
    what: What,
    /// Changes what is there, or else answers it.
    edit: bool,
    text: String,
}

enum Act {
    Vote(What, i32),
    Fold(i32),
    Write(Draft),
    Send,
    Cancel,
    AskRemove(What),
    Moderate { pinned: bool, locked: bool },
}

pub struct ForumPostPage {
    id: i32,
    thread: Load<Thread>,
    /// When it was opened the time before this one; later comments are new.
    seen_at: Option<Option<DateTime<Utc>>>,
    asked: f64,
    newest: bool,
    folded: HashSet<i32>,
    /// A comment on the post itself.
    text: String,
    comment: Submit,
    draft: Option<Draft>,
    send: Submit,
    /// Votes and what admins do.
    change: Submit,
    remove: Option<(What, Submit)>,
}

impl ForumPostPage {
    pub fn new(ui: &Ui, cx: &Cx, id: i32) -> Self {
        Self {
            id,
            thread: Load::new(cx.api.get(&path(id))),
            seen_at: None,
            asked: ui.input(|i| i.time),
            newest: false,
            folded: HashSet::new(),
            text: String::new(),
            comment: Submit::default(),
            draft: None,
            send: Submit::default(),
            change: Submit::default(),
            remove: None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx) {
        if self.thread.poll(cx.api) {
            if let (None, Some(t)) = (self.seen_at, self.thread.ok()) {
                self.seen_at = Some(t.post.seen_at);
                *cx.ask = Some(Ask::ReloadInbox);
            }
        }
        let mut again = self.change.poll(cx.api);
        if self.comment.poll(cx.api) {
            self.text.clear();
            again = true;
        }
        if self.send.poll(cx.api) {
            self.draft = None;
            again = true;
        }
        again |= self.removal(ui.ctx(), cx);
        let now = ui.input(|i| i.time);
        if again || now - self.asked > EVERY {
            self.asked = now;
            self.thread.update(cx.api.get(&path(self.id)));
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(EVERY));

        let mut act = None;
        let Some(t) = self.thread.ok() else {
            widgets::loaded(ui, &self.thread, |_, _| {});
            return;
        };
        let admin = cx.user.admin && !cx.plain;
        let draft = &mut self.draft;
        let sending = self.send.busy();
        widgets::card(ui, |ui| post(ui, &t.post, cx.me, admin, draft, sending, &mut act));
        for e in [&self.change.error, &self.send.error].into_iter().flatten() {
            widgets::error(ui, e);
        }

        if t.post.locked {
            widgets::muted(ui, "The post is locked, so it takes no more comments.");
        } else {
            writing(ui, &mut self.text, "Write a comment", 2, LONGEST);
            if let Some(e) = &self.comment.error {
                widgets::error(ui, e);
            }
            let ready = !self.text.trim().is_empty() && !self.comment.busy();
            if ui
                .add_enabled(ready, widgets::primary_button("Comment"))
                .clicked()
            {
                let body = json!({"text": self.text, "parent": null});
                self.comment
                    .start(cx.api.post(&format!("{}/comment", path(self.id)), Some(&body)));
            }
        }

        if t.comments.is_empty() {
            widgets::muted(ui, "No comments yet.");
        } else {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.newest, false, "Best");
                ui.selectable_value(&mut self.newest, true, "Newest");
            });
        }
        let seen = self.seen_at.flatten();
        for row in tree(&t.comments, self.newest, &self.folded) {
            let c = &t.comments[row.at];
            let new = seen.is_some_and(|s| c.created_at > s) && c.user_id != Some(cx.me);
            let look = Look {
                me: cx.me,
                admin,
                new,
                op: c.user_id.is_some() && c.user_id == t.post.user_id,
                locked: t.post.locked,
                sending,
            };
            comment(ui, c, &row, &look, draft, &mut act);
        }
        if let Some(act) = act {
            self.act(cx, act);
        }
    }

    fn act(&mut self, cx: &Cx, act: Act) {
        match act {
            Act::Vote(what, value) if !self.change.busy() => {
                let path = format!("{}/vote", address(self.id, what));
                self.change
                    .start(cx.api.post(&path, Some(&json!({"value": value}))));
            }
            Act::Moderate { pinned, locked } if !self.change.busy() => {
                let body = json!({"pinned": pinned, "locked": locked});
                let path = format!("{}/moderate", path(self.id));
                self.change.start(cx.api.post(&path, Some(&body)));
            }
            Act::Vote(..) | Act::Moderate { .. } => {}
            Act::Fold(id) => {
                if !self.folded.remove(&id) {
                    self.folded.insert(id);
                }
            }
            Act::Write(draft) => {
                self.send = Submit::default();
                self.draft = Some(draft);
            }
            Act::Send => {
                let Some(d) = &self.draft else { return };
                let (path, body) = match d.what {
                    What::Comment(id) if !d.edit => (
                        format!("{}/comment", path(self.id)),
                        json!({"text": d.text, "parent": id}),
                    ),
                    what => (address(self.id, what), json!({"text": d.text})),
                };
                self.send.start(cx.api.post(&path, Some(&body)));
            }
            Act::Cancel => self.draft = None,
            Act::AskRemove(what) => self.remove = Some((what, Submit::default())),
        }
    }

    /// Asks first. True when a comment has been removed.
    fn removal(&mut self, ctx: &egui::Context, cx: &mut Cx) -> bool {
        let Some((what, submit)) = &mut self.remove else {
            return false;
        };
        let what = *what;
        if submit.poll(cx.api) {
            self.remove = None;
            if what == What::Post {
                *cx.go = Some(Route::Forum);
                *cx.ask = Some(Ask::ReloadInbox);
            }
            return what != What::Post;
        }
        let (title, text) = match what {
            What::Post => (
                "Remove the post?",
                "All comments on it are removed too. It cannot be undone.",
            ),
            What::Comment(_) => ("Remove the comment?", "It cannot be undone. Answers to it stay."),
        };
        let ((ok, cancel), close) = widgets::dialog(ctx, title, |ui| {
            ui.label(text);
            if let Some(e) = &submit.error {
                widgets::error(ui, e);
            }
            widgets::dialog_buttons(ui, "Remove", true, submit.busy())
        });
        if ok {
            submit.start(cx.api.delete(&address(self.id, what)));
        } else if (cancel || close) && !submit.busy() {
            self.remove = None;
        }
        false
    }
}

fn path(id: i32) -> String {
    format!("/forum/post/{id}")
}

fn address(post: i32, what: What) -> String {
    match what {
        What::Post => path(post),
        What::Comment(id) => format!("/forum/comment/{id}"),
    }
}

/// A button that is only its text.
fn quiet(ui: &mut Ui, text: &str) -> bool {
    let text = RichText::new(text).size(14.0).color(theme::muted());
    ui.add(egui::Button::new(text).frame(false)).clicked()
}

fn post(
    ui: &mut Ui,
    p: &Post,
    me: i32,
    admin: bool,
    draft: &mut Option<Draft>,
    sending: bool,
    act: &mut Option<Act>,
) {
    forum::about(ui, p, me);
    ui.add(egui::Label::new(RichText::new(&p.title).strong().size(20.0)).wrap());
    if let Some(link) = &p.link {
        links::web(ui, link, link);
    }
    match draft.as_mut().filter(|d| d.what == What::Post) {
        Some(d) => editor(ui, d, "Save", LONGEST_POST, sending, act),
        None => written(ui, &p.text),
    }
    ui.horizontal_wrapped(|ui| {
        if let Some(value) = votes(ui, p.score, p.vote) {
            *act = Some(Act::Vote(What::Post, value));
        }
        ui.add_space(6.0);
        if p.comments > 0 {
            widgets::muted(ui, &forum::comments(p.comments));
        }
        let mine = p.user_id == Some(me);
        if mine && quiet(ui, "Edit") {
            *act = Some(Act::Write(Draft {
                what: What::Post,
                edit: true,
                text: p.text.clone(),
            }));
        }
        if (mine || admin) && quiet(ui, "Remove") {
            *act = Some(Act::AskRemove(What::Post));
        }
        if admin {
            let (pinned, locked) = (p.pinned, p.locked);
            if quiet(ui, if pinned { "Unpin" } else { "Pin" }) {
                *act = Some(Act::Moderate {
                    pinned: !pinned,
                    locked,
                });
            }
            if quiet(ui, if locked { "Unlock" } else { "Lock" }) {
                *act = Some(Act::Moderate {
                    pinned,
                    locked: !locked,
                });
            }
        }
    });
}

fn editor(ui: &mut Ui, d: &mut Draft, send: &str, longest: usize, sending: bool, act: &mut Option<Act>) {
    writing(ui, &mut d.text, "Write something", 3, longest);
    let ready = d.what == What::Post || !d.text.trim().is_empty();
    let (ok, cancel) = widgets::dialog_buttons(ui, send, ready, sending);
    if ok {
        *act = Some(Act::Send);
    } else if cancel {
        *act = Some(Act::Cancel);
    }
}

struct Look {
    me: i32,
    admin: bool,
    new: bool,
    /// By the one who wrote the post
    op: bool,
    locked: bool,
    sending: bool,
}

fn comment(
    ui: &mut Ui,
    c: &Comment,
    row: &Row,
    look: &Look,
    draft: &mut Option<Draft>,
    act: &mut Option<Act>,
) {
    // Narrower steps where there is little room
    let step = if ui.available_width() < 500.0 { 11.0 } else { 20.0 };
    let depth = row.depth.min(DEEPEST);
    let left = ui.available_rect_before_wrap().left();
    let shown = ui.horizontal_top(|ui| {
        ui.add_space(step * (depth + 1) as f32);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.spacing_mut().interact_size.y = 26.0;
            contents(ui, c, row, look, draft, act);
        });
    });
    let rect = shown.response.rect;
    for level in 0..=depth {
        let x = left + step * level as f32 + 3.0;
        let line = egui::Stroke::new(2.0, theme::line());
        // Without gaps between the comments of one thread
        let top = if level < depth {
            rect.top() - 8.0
        } else {
            rect.top()
        };
        ui.painter().vline(x, top..=rect.bottom(), line);
    }
}

fn contents(
    ui: &mut Ui,
    c: &Comment,
    row: &Row,
    look: &Look,
    draft: &mut Option<Draft>,
    act: &mut Option<Act>,
) {
    let small = |text: String| RichText::new(text).size(13.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let arrow = if row.folded { "⏵" } else { "⏷" };
        let fold = egui::Button::new(RichText::new(arrow).color(theme::muted())).frame(false);
        if ui.add(fold).on_hover_text("Hide or show the answers").clicked() {
            *act = Some(Act::Fold(c.id));
        }
        if c.removed {
            ui.label(small("Removed".into()).color(theme::muted()));
        } else {
            let mine = c.user_id == Some(look.me);
            let name = small(writer(c.user_name.as_deref()).into()).strong();
            ui.label(if mine { name.color(theme::accent()) } else { name });
            if look.op {
                ui.label(small("wrote the post".into()).color(theme::accent()));
            }
            let edited = if c.edited_at.is_some() { " · edited" } else { "" };
            let time = ago(Utc::now(), c.created_at);
            ui.label(small(format!("{time}{edited}")).color(theme::muted()));
            if look.new {
                ui.label(small("New".into()).strong().color(theme::up()));
            }
        }
        if row.folded && row.under > 0 {
            ui.label(small(format!("{} more", row.under)).color(theme::muted()));
        }
    });
    if row.folded || c.removed {
        return;
    }
    let what = What::Comment(c.id);
    let editing = draft.as_ref().is_some_and(|d| d.what == what && d.edit);
    match draft.as_mut().filter(|_| editing) {
        Some(d) => editor(ui, d, "Save", LONGEST, look.sending, act),
        None => written(ui, &c.text),
    }
    ui.horizontal_wrapped(|ui| {
        if let Some(value) = votes(ui, c.score, c.vote) {
            *act = Some(Act::Vote(what, value));
        }
        ui.add_space(6.0);
        if !look.locked && quiet(ui, "Reply") {
            *act = Some(Act::Write(Draft {
                what,
                edit: false,
                text: String::new(),
            }));
        }
        let mine = c.user_id == Some(look.me);
        if mine && quiet(ui, "Edit") {
            *act = Some(Act::Write(Draft {
                what,
                edit: true,
                text: c.text.clone(),
            }));
        }
        if (mine || look.admin) && quiet(ui, "Remove") {
            *act = Some(Act::AskRemove(what));
        }
    });
    if let Some(d) = draft.as_mut().filter(|d| d.what == what && !d.edit) {
        editor(ui, d, "Reply", LONGEST, look.sending, act);
    }
}

#[derive(Debug, PartialEq)]
struct Row {
    /// In the list of comments
    at: usize,
    depth: usize,
    folded: bool,
    /// How many there are under it, at any depth
    under: usize,
}

/// The comments in the order they are shown: each followed by its answers.
fn tree(comments: &[Comment], newest: bool, folded: &HashSet<i32>) -> Vec<Row> {
    let mut answers: HashMap<Option<i32>, Vec<usize>> = HashMap::new();
    for (at, c) in comments.iter().enumerate() {
        answers.entry(c.parent_id).or_default().push(at);
    }
    for all in answers.values_mut() {
        if newest {
            all.reverse();
        } else {
            // The older one first of those with the same score
            all.sort_by_key(|&at| std::cmp::Reverse(comments[at].score));
        }
    }
    // An answer comes after what it answers, so this meets the answers first
    let mut under: HashMap<i32, usize> = HashMap::new();
    for c in comments.iter().rev() {
        let mine = under.get(&c.id).copied().unwrap_or(0);
        if let Some(parent) = c.parent_id {
            *under.entry(parent).or_default() += mine + 1;
        }
    }
    let mut rows = Vec::new();
    let mut waiting: Vec<(usize, usize)> = Vec::new();
    let mut push = |waiting: &mut Vec<(usize, usize)>, parent, depth| {
        for at in answers.remove(&parent).unwrap_or_default().into_iter().rev() {
            waiting.push((at, depth));
        }
    };
    push(&mut waiting, None, 0);
    while let Some((at, depth)) = waiting.pop() {
        let id = comments[at].id;
        let folded = folded.contains(&id);
        rows.push(Row {
            at,
            depth,
            folded,
            under: under.get(&id).copied().unwrap_or(0),
        });
        if !folded {
            push(&mut waiting, Some(id), depth + 1);
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comment(id: i32, parent_id: Option<i32>, score: i64) -> Comment {
        Comment {
            id,
            parent_id,
            user_id: None,
            user_name: None,
            text: String::new(),
            created_at: Utc::now(),
            edited_at: None,
            removed: false,
            score,
            vote: 0,
        }
    }

    #[test]
    fn answers_follow_what_they_answer() {
        let all = [
            comment(1, None, 1),
            comment(2, None, 5),
            comment(3, Some(1), 1),
            comment(4, Some(1), 2),
            comment(5, Some(3), 1),
            comment(6, None, 5),
        ];
        let ids = |newest, folded: &[i32]| -> Vec<(i32, usize, usize)> {
            tree(&all, newest, &folded.iter().copied().collect())
                .iter()
                .map(|r| (all[r.at].id, r.depth, r.under))
                .collect()
        };
        assert_eq!(
            ids(false, &[]),
            [(2, 0, 0), (6, 0, 0), (1, 0, 3), (4, 1, 0), (3, 1, 1), (5, 2, 0)]
        );
        assert_eq!(
            ids(true, &[]),
            [(6, 0, 0), (2, 0, 0), (1, 0, 3), (4, 1, 0), (3, 1, 1), (5, 2, 0)]
        );
        assert_eq!(ids(false, &[1]), [(2, 0, 0), (6, 0, 0), (1, 0, 3)]);
        assert!(tree(&[], false, &HashSet::new()).is_empty());
    }
}
