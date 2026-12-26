//! The bulletin board that all users share: posts, votes and threaded comments.

use crate::admin::db_error;
use crate::error::GenericError;
use chrono::{DateTime, Utc};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::{ConnectionTrait, DbBackend, FromQueryResult, Statement, Value};
use serde::Serialize;

type Result<T> = std::result::Result<T, GenericError>;

const PAGE: i64 = 25;
const LONGEST_TITLE: usize = 200;
const LONGEST_POST: usize = 10_000;
const LONGEST_COMMENT: usize = 5_000;
const LONGEST_LINK: usize = 500;
const POSTS_PER_HOUR: i64 = 10;
const COMMENTS_PER_MINUTE: i64 = 10;
/// The web app has their names.
const TOPICS: [&str; 5] = ["general", "competitions", "players", "discs", "site"];
/// Older posts are not told of as new.
const NEW_DAYS: i32 = 14;

#[derive(Serialize, JsonSchema, Debug, FromQueryResult)]
pub struct Post {
    id: i32,
    /// None when the user has been deleted
    user_id: Option<i32>,
    user_name: Option<String>,
    topic: String,
    title: String,
    /// Only the beginning in the list
    text: String,
    link: Option<String>,
    created_at: DateTime<Utc>,
    edited_at: Option<DateTime<Utc>>,
    pinned: bool,
    /// No more comments
    locked: bool,
    score: i64,
    /// The user's own vote: -1, 0 or 1
    vote: i32,
    comments: i64,
    /// When the user opened it last, before now
    seen_at: Option<DateTime<Utc>>,
    /// Comments by others since then
    new_comments: i64,
    /// Those of them that answer the user
    replies: i64,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Posts {
    posts: Vec<Post>,
    /// Whether there is another page
    more: bool,
}

#[derive(Serialize, JsonSchema, Debug, FromQueryResult)]
pub struct Comment {
    id: i32,
    parent_id: Option<i32>,
    user_id: Option<i32>,
    user_name: Option<String>,
    /// Empty when it has been removed
    text: String,
    created_at: DateTime<Utc>,
    edited_at: Option<DateTime<Utc>>,
    removed: bool,
    score: i64,
    vote: i32,
}

#[derive(Serialize, JsonSchema, Debug)]
pub struct Thread {
    post: Post,
    /// The oldest first
    comments: Vec<Comment>,
}

pub(crate) fn sql(text: &str, values: Vec<Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, text, values)
}

/// How many rows it changed.
pub(crate) async fn run(db: &impl ConnectionTrait, text: &str, values: Vec<Value>) -> Result<u64> {
    let done = db.execute(sql(text, values)).await.map_err(db_error)?;
    Ok(done.rows_affected())
}

async fn number(db: &impl ConnectionTrait, text: &str, values: Vec<Value>) -> Result<i64> {
    let row = db.query_one(sql(text, values)).await.map_err(db_error)?;
    row.map_or(Ok(0), |r| r.try_get_by_index(0).map_err(db_error))
}

/// Comment `c` on post `p` that user $1 has not seen, by someone else.
const UNSEEN: &str = "NOT c.removed AND c.user_id IS DISTINCT FROM $1
    AND c.created_at > coalesce(s.at, 'epoch')";
/// That it answers them.
const ANSWERS: &str = "CASE WHEN c.parent_id IS NULL THEN p.user_id = $1
    ELSE (SELECT a.user_id = $1 FROM forum_comment a WHERE a.id = c.parent_id) END";

/// With the user as $1.
fn select(text: &str, rest: &str) -> String {
    format!(
        r#"SELECT p.id, p.user_id, u.name AS user_name, p.topic, p.title, {text} AS text, p.link,
            p.created_at, p.edited_at, p.pinned, p.locked, v.score, v.vote, s.at AS seen_at,
            n.comments, n.new_comments, n.replies
        FROM forum_post p
        LEFT JOIN "user" u ON u.id = p.user_id
        LEFT JOIN forum_seen s ON s.post_id = p.id AND s.user_id = $1
        CROSS JOIN LATERAL (
            SELECT coalesce(sum(value), 0)::bigint AS score,
                coalesce(sum(value) FILTER (WHERE user_id = $1), 0)::integer AS vote
            FROM forum_post_vote WHERE post_id = p.id
        ) v
        CROSS JOIN LATERAL (
            SELECT count(*) FILTER (WHERE NOT c.removed) AS comments,
                count(*) FILTER (WHERE {UNSEEN}) AS new_comments,
                count(*) FILTER (WHERE {UNSEEN} AND {ANSWERS}) AS replies
            FROM forum_comment c WHERE c.post_id = p.id
        ) n
        {rest}"#
    )
}

/// `sort` is hot, new or top.
pub async fn list(
    db: &impl ConnectionTrait,
    user: i32,
    sort: &str,
    topic: Option<&str>,
    page: u32,
) -> Result<Posts> {
    // As Reddit has it: ten times the votes are worth 12.5 hours
    let hot = "sign(v.score) * log(greatest(abs(v.score), 1)::numeric)
        + extract(epoch FROM p.created_at) / 45000";
    let order = match sort {
        "hot" => hot,
        "new" => "p.created_at",
        "top" => "v.score",
        _ => return Err(GenericError::BadRequest("There is no such order")),
    };
    let rest = format!(
        "WHERE $2::text IS NULL OR p.topic = $2
        ORDER BY p.pinned DESC, {order} DESC, p.id DESC LIMIT $3 OFFSET $4"
    );
    let values: Vec<Value> = vec![
        user.into(),
        topic.map(str::to_owned).into(),
        (PAGE + 1).into(),
        (i64::from(page) * PAGE).into(),
    ];
    let mut posts = Post::find_by_statement(sql(&select("left(p.text, 300)", &rest), values))
        .all(db)
        .await
        .map_err(db_error)?;
    let more = posts.len() > PAGE as usize;
    posts.truncate(PAGE as usize);
    Ok(Posts { posts, more })
}

/// New posts and answers that the user has not seen.
pub async fn unseen(db: &impl ConnectionTrait, user: i32) -> Result<i64> {
    let text = format!(
        "SELECT count(*) FILTER (WHERE s.at IS NULL AND p.user_id IS DISTINCT FROM $1
                AND p.created_at > now() - make_interval(days => $2))
            + coalesce(sum((SELECT count(*) FROM forum_comment c
                WHERE c.post_id = p.id AND {UNSEEN} AND {ANSWERS})), 0)::bigint
        FROM forum_post p LEFT JOIN forum_seen s ON s.post_id = p.id AND s.user_id = $1"
    );
    number(db, &text, vec![user.into(), NEW_DAYS.into()]).await
}

async fn see(db: &impl ConnectionTrait, user: i32, post: i32) -> Result<()> {
    let text = "INSERT INTO forum_seen (post_id, user_id) VALUES ($1, $2)
        ON CONFLICT (post_id, user_id) DO UPDATE SET at = now()";
    run(db, text, vec![post.into(), user.into()]).await?;
    Ok(())
}

const GONE: GenericError = GenericError::Conflict("The post is gone");

/// The post with its comments, which the user has then seen.
pub async fn show(db: &impl ConnectionTrait, user: i32, id: i32) -> Result<Thread> {
    let one = select("p.text", "WHERE p.id = $2");
    let post = Post::find_by_statement(sql(&one, vec![user.into(), id.into()]))
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GONE)?;
    let text = r#"SELECT c.id, c.parent_id, u.id AS user_id, u.name AS user_name, c.text, c.created_at,
            c.edited_at, c.removed, coalesce(sum(v.value), 0)::bigint AS score,
            coalesce(sum(v.value) FILTER (WHERE v.user_id = $1), 0)::integer AS vote
        FROM forum_comment c
        LEFT JOIN "user" u ON u.id = c.user_id AND NOT c.removed
        LEFT JOIN forum_comment_vote v ON v.comment_id = c.id
        WHERE c.post_id = $2 GROUP BY c.id, u.id ORDER BY c.id"#;
    let comments = Comment::find_by_statement(sql(text, vec![user.into(), id.into()]))
        .all(db)
        .await
        .map_err(db_error)?;
    see(db, user, id).await?;
    Ok(Thread { post, comments })
}

pub(crate) fn checked(text: &str, longest: usize, too_long: &'static str) -> Result<String> {
    let text = text.trim();
    if text.chars().count() > longest {
        return Err(GenericError::BadRequest(too_long));
    }
    Ok(text.to_owned())
}

fn checked_post(text: &str) -> Result<String> {
    checked(text, LONGEST_POST, "The text can be at most 10000 characters")
}

fn checked_comment(text: &str) -> Result<String> {
    let text = checked(text, LONGEST_COMMENT, "A comment can be at most 5000 characters")?;
    if text.is_empty() {
        return Err(GenericError::BadRequest("Write something first"));
    }
    Ok(text)
}

/// Only to the web: a link may not run anything.
fn checked_link(link: &str) -> Result<Option<String>> {
    let link = checked(link, LONGEST_LINK, "The link is too long")?;
    if link.is_empty() {
        return Ok(None);
    }
    let host = link
        .strip_prefix("https://")
        .or_else(|| link.strip_prefix("http://"))
        .and_then(|rest| rest.split(['/', '?', '#']).next());
    if host.map_or(true, str::is_empty) || link.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return Err(GenericError::BadRequest("The link must begin with https://"));
    }
    Ok(Some(link))
}

pub async fn write(
    db: &impl ConnectionTrait,
    user: i32,
    topic: &str,
    title: &str,
    text: &str,
    link: &str,
) -> Result<()> {
    if !TOPICS.contains(&topic) {
        return Err(GenericError::BadRequest("There is no such topic"));
    }
    let title = checked(title, LONGEST_TITLE, "The title can be at most 200 characters")?;
    if title.is_empty() {
        return Err(GenericError::BadRequest("Give the post a title"));
    }
    let (text, link) = (checked_post(text)?, checked_link(link)?);
    let lately =
        "SELECT count(*) FROM forum_post WHERE user_id = $1 AND created_at > now() - interval '1 hour'";
    if number(db, lately, vec![user.into()]).await? >= POSTS_PER_HOUR {
        return Err(GenericError::Conflict("That was many posts. Wait a while"));
    }
    // One's own vote is there from the start, as at Reddit
    let insert = "WITH new AS (
            INSERT INTO forum_post (user_id, topic, title, text, link) VALUES ($1, $2, $3, $4, $5) RETURNING id
        ), vote AS (
            INSERT INTO forum_post_vote (post_id, user_id, value) SELECT id, $1, 1 FROM new
        )
        INSERT INTO forum_seen (post_id, user_id) SELECT id, $1 FROM new";
    let values = vec![user.into(), topic.into(), title.into(), text.into(), link.into()];
    run(db, insert, values).await?;
    Ok(())
}

pub async fn comment(
    db: &impl ConnectionTrait,
    user: i32,
    post: i32,
    parent: Option<i32>,
    text: &str,
) -> Result<()> {
    let text = checked_comment(text)?;
    #[derive(FromQueryResult)]
    struct Found {
        locked: bool,
        /// Whether what is answered is there
        parent: bool,
    }
    let find = "SELECT p.locked, ($2::integer IS NULL OR EXISTS (SELECT 1 FROM forum_comment c
            WHERE c.id = $2 AND c.post_id = p.id AND NOT c.removed)) AS parent
        FROM forum_post p WHERE p.id = $1";
    let found = Found::find_by_statement(sql(find, vec![post.into(), parent.into()]))
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GONE)?;
    if found.locked {
        return Err(GenericError::Conflict("The post is locked"));
    }
    if !found.parent {
        return Err(GenericError::Conflict("The comment is gone"));
    }
    let lately =
        "SELECT count(*) FROM forum_comment WHERE user_id = $1 AND created_at > now() - interval '1 minute'";
    if number(db, lately, vec![user.into()]).await? >= COMMENTS_PER_MINUTE {
        return Err(GenericError::Conflict("That was many comments. Wait a minute"));
    }
    let insert = "WITH new AS (
            INSERT INTO forum_comment (post_id, parent_id, user_id, text) VALUES ($1, $2, $3, $4) RETURNING id
        )
        INSERT INTO forum_comment_vote (comment_id, user_id, value) SELECT id, $3, 1 FROM new";
    let values = vec![post.into(), parent.into(), user.into(), text.into()];
    run(db, insert, values).await?;
    Ok(())
}

#[derive(Clone, Copy)]
pub enum What {
    Post,
    Comment,
}

/// 1 for up, -1 for down and 0 for no vote.
pub async fn vote(db: &impl ConnectionTrait, user: i32, what: What, id: i32, value: i32) -> Result<()> {
    if !(-1..=1).contains(&value) {
        return Err(GenericError::BadRequest("A vote is up, down or none"));
    }
    let (votes, column, there) = match what {
        What::Post => ("forum_post_vote", "post_id", "forum_post WHERE id = $1"),
        What::Comment => (
            "forum_comment_vote",
            "comment_id",
            "forum_comment WHERE id = $1 AND NOT removed",
        ),
    };
    if value == 0 {
        let text = format!("DELETE FROM {votes} WHERE {column} = $1 AND user_id = $2");
        run(db, &text, vec![id.into(), user.into()]).await?;
        return Ok(());
    }
    let text = format!(
        "INSERT INTO {votes} ({column}, user_id, value) SELECT id, $2, $3 FROM {there}
        ON CONFLICT ({column}, user_id) DO UPDATE SET value = $3"
    );
    match run(db, &text, vec![id.into(), user.into(), value.into()]).await? {
        0 => Err(GenericError::Conflict("It is gone")),
        _ => Ok(()),
    }
}

/// Fails unless the user wrote it, or is an admin where those may too.
async fn may_change(db: &impl ConnectionTrait, user: i32, admin: bool, what: What, id: i32) -> Result<()> {
    let table = match what {
        What::Post => "forum_post WHERE",
        What::Comment => "forum_comment WHERE NOT removed AND",
    };
    #[derive(FromQueryResult)]
    struct Writer {
        user_id: Option<i32>,
    }
    let text = format!("SELECT user_id FROM {table} id = $1");
    let writer = Writer::find_by_statement(sql(&text, vec![id.into()]))
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::Conflict("It is already gone"))?;
    if admin || writer.user_id == Some(user) {
        return Ok(());
    }
    Err(GenericError::NotPermitted("Someone else wrote this"))
}

/// Not even an admin changes what others have written. The title stays.
pub async fn edit(db: &impl ConnectionTrait, user: i32, what: What, id: i32, text: &str) -> Result<()> {
    may_change(db, user, false, what, id).await?;
    let (table, text) = match what {
        What::Post => ("forum_post", checked_post(text)?),
        What::Comment => ("forum_comment", checked_comment(text)?),
    };
    let update = format!("UPDATE {table} SET text = $2, edited_at = now() WHERE id = $1 AND text <> $2");
    run(db, &update, vec![id.into(), text.into()]).await?;
    Ok(())
}

/// A post goes with its comments. A comment with answers leaves an empty place.
pub async fn remove(db: &impl ConnectionTrait, user: i32, admin: bool, what: What, id: i32) -> Result<()> {
    may_change(db, user, admin, what, id).await?;
    match what {
        What::Post => {
            run(db, "DELETE FROM forum_post WHERE id = $1", vec![id.into()]).await?;
        }
        What::Comment => {
            let delete = "DELETE FROM forum_comment c WHERE id = $1
                AND NOT EXISTS (SELECT 1 FROM forum_comment a WHERE a.parent_id = c.id)";
            if run(db, delete, vec![id.into()]).await? == 0 {
                let empty = "UPDATE forum_comment SET removed = true, text = '' WHERE id = $1";
                run(db, empty, vec![id.into()]).await?;
            }
        }
    }
    Ok(())
}

/// For admins.
pub async fn moderate(db: &impl ConnectionTrait, id: i32, pinned: bool, locked: bool) -> Result<()> {
    let text = "UPDATE forum_post SET pinned = $2, locked = $3 WHERE id = $1";
    match run(db, text, vec![id.into(), pinned.into(), locked.into()]).await? {
        0 => Err(GONE),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        let ok = |l: &str| checked_link(l).ok().flatten();
        assert_eq!(
            ok(" https://www.pdga.com/a?b=1 ").as_deref(),
            Some("https://www.pdga.com/a?b=1")
        );
        assert_eq!(checked_link("  ").unwrap(), None);
        for bad in [
            "javascript:alert(1)",
            "www.pdga.com",
            "https://",
            "https:///x",
            "https://a b",
            "data:text/html,x",
        ] {
            assert!(checked_link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn texts() {
        assert!(checked_comment(" \n ").is_err());
        assert_eq!(checked_comment(" hi ").unwrap(), "hi");
        assert!(checked_comment(&"å".repeat(LONGEST_COMMENT)).is_ok());
        assert!(checked_comment(&"å".repeat(LONGEST_COMMENT + 1)).is_err());
        assert_eq!(checked_post("").unwrap(), "");
    }
}
