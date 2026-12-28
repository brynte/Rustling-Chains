//! Tells participants when their trading window opens and closes, and when their
//! roster is not full before a competition: on the site, and by e-mail to those
//! who want that.

use crate::admin::db_error;
use crate::broadcast::Broadcast;
use crate::error::GenericError;
use crate::exchange_windows::see_which_users_can_exchange;
use crate::get_competitions_in_fantasy_tournament;
use crate::mail::{env, Mailer};
use crate::pause;
use crate::status::{full_name, members, missing, next_of, not_playing, Missing, NextCompetition};
use chrono::{DateTime, Duration, FixedOffset, Utc};
use entity::sea_orm_active_enums::CompetitionStatus;
use entity::{fantasy_tournament, notification, user};
use log::error;
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, IntoActiveModel,
    PaginatorTrait, QueryFilter, QueryOrder, QuerySelect,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

type Result<T> = std::result::Result<T, GenericError>;

/// A mail that could not be sent for this long is out of date.
const MAIL_HOURS: i64 = 6;
/// The mail account is shared, so a failing one is not tried every minute.
const MAIL_PAUSE_MINUTES: i64 = 15;
/// How many are shown.
const SHOWN: u64 = 50;

#[derive(Clone, Copy, PartialEq)]
enum Reminder {
    Soon,
    Last,
}

impl Reminder {
    /// Counted to when the first day of the competition begins (UTC): the first
    /// comes in the evening two days before in Europe, the last the night before.
    fn due(left: Duration) -> Option<Self> {
        if left <= Duration::hours(3) {
            Some(Self::Last)
        } else if left <= Duration::hours(30) {
            Some(Self::Soon)
        } else {
            None
        }
    }

    /// The news that the window is open says the same thing, so not right after it.
    fn wait(self) -> Duration {
        match self {
            Self::Soon => Duration::hours(6),
            Self::Last => Duration::minutes(50),
        }
    }
}

pub(crate) struct News {
    pub key: String,
    pub title: String,
    pub body: String,
}

/// Runs for as long as the server does.
pub async fn keep_running(db: DatabaseConnection) {
    let mut every_minute = tokio::time::interval(std::time::Duration::from_secs(60));
    let mut mail_from = Utc::now();
    loop {
        every_minute.tick().await;
        // In a task of its own, so that a panic does not end the loop
        let copy = db.clone();
        match tokio::spawn(async move { look(&copy).await }).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => error!("Unable to look for notifications: {e:?}"),
            Err(e) => error!("Looking for notifications failed: {e}"),
        }
        if Utc::now() >= mail_from {
            if let Err(e) = send_mails(&db).await {
                error!("Unable to mail notifications: {e}");
                mail_from = Utc::now() + Duration::minutes(MAIL_PAUSE_MINUTES);
            }
        }
    }
}

async fn look(db: &DatabaseConnection) -> Result<()> {
    let tournaments = fantasy_tournament::Entity::find()
        .all(db)
        .await
        .map_err(db_error)?;
    for t in &tournaments {
        // A problem with one tournament must not stop the others
        if let Err(e) = look_at(db, t).await {
            error!("Unable to look for notifications in tournament {}: {e:?}", t.id);
        }
        if let Err(e) = crate::guillotine::look_at(db, t).await {
            error!("Unable to eliminate anyone in tournament {}: {e:?}", t.id);
        }
        if let Err(e) = crate::computer::look_at(db, t).await {
            error!("The computer could not play in tournament {}: {e:?}", t.id);
        }
        if let Err(e) = crate::bids::look_at(db, t).await {
            error!("Unable to decide the bids in tournament {}: {e:?}", t.id);
        }
    }
    Ok(())
}

async fn look_at(db: &DatabaseConnection, t: &fantasy_tournament::Model) -> Result<()> {
    let competitions = get_competitions_in_fantasy_tournament(db, t.id, false).await?;
    crate::report::look_at(db, t, &competitions).await?;
    if crate::whole::is_elsewhere(db, t.id).await? {
        // Everything about the roster is told in the main tournament
        return Ok(());
    }
    let competitions = crate::whole::competitions(db, t.id).await?;
    // The draft fills the rosters, and nobody can trade beside it
    if crate::draft::require_none(db, t.id).await.is_err() {
        return Ok(());
    }
    if competitions.is_empty() {
        return Ok(());
    }
    let name = full_name(db, t).await?;
    let members = members(db, t.id).await?;
    let now = Utc::now();

    if let Some(running) = competitions
        .iter()
        .find(|c| c.status == CompetitionStatus::Running)
    {
        for user in members {
            let news = News {
                key: format!("closed:{}:{}", t.id, running.id),
                title: format!("Trading is closed in {name}"),
                body: format!(
                    "{} has started. The rosters are locked until it is over.",
                    running.name.trim()
                ),
            };
            // Nothing can be done about it, so it is not worth a mail
            tell(db, user, t.id, news, false).await?;
        }
        return Ok(());
    }

    let next = next_of(&competitions, now);
    // Each finished competition leads to a new window
    let after = competitions.iter().filter_map(|c| c.ended_at).max();
    let open_key = format!(
        "open:{}:{}",
        t.id,
        after.map_or_else(|| "first".to_owned(), |e| e.timestamp().to_string())
    );
    let bids = crate::rules::of(t).bids.is_some();
    let who = if bids {
        members
    } else {
        let open = see_which_users_can_exchange(db, t).await?;
        open.into_iter().map(|u| u.user.id).collect()
    };
    for id in who {
        let Some(user) = user::Entity::find_by_id(id).one(db).await.map_err(db_error)? else {
            continue;
        };
        let missing = missing(db, t, id).await?;
        let mut told_at = None;
        if !bids {
            let opened = notification::Entity::find()
                .filter(notification::Column::UserId.eq(id))
                .filter(notification::Column::Key.eq(&open_key))
                .one(db)
                .await
                .map_err(db_error)?;
            let Some(opened) = opened else {
                let news = News {
                    key: open_key.clone(),
                    title: format!("Your trading window is open in {name}"),
                    body: open_body(next.as_ref(), &missing),
                };
                tell(db, id, t.id, news, user.email_window).await?;
                continue;
            };
            told_at = Some(opened.created_at.with_timezone(&Utc));
        }
        let Some(next) = next.as_ref() else {
            continue;
        };
        let Some(reminder) = Reminder::due(next.starts_at - now) else {
            continue;
        };
        let last = match reminder {
            Reminder::Soon => false,
            Reminder::Last => true,
        };
        let kind = if last { "last" } else { "soon" };
        let absent = not_playing(db, t.id, id).await?;
        if !absent.is_empty() {
            let names: Vec<String> = absent.into_iter().map(|p| p.name).collect();
            let news = News {
                key: format!("absent:{}:{}:{}:{kind}", t.id, next.start_date, next.name),
                title: format!("Some of your players in {name} are not registered"),
                body: format!(
                    "Not on PDGA's list for {}, which starts on {}: {}.",
                    next.name,
                    date(next),
                    names.join(", ")
                ),
            };
            tell(db, id, t.id, news, user.email_roster).await?;
        }
        if missing.is_empty() || told_at.is_some_and(|at| now - at < reminder.wait()) {
            continue;
        }
        let title = if last {
            format!("Last chance: your roster in {name} is not full")
        } else {
            format!("Your roster in {name} is not full")
        };
        let news = News {
            key: format!("roster:{}:{}:{}:{kind}", t.id, next.start_date, next.name),
            title,
            body: format!(
                "You have {}. Fill them before {} starts on {}. Empty slots give no points.",
                slots(&missing),
                next.name,
                date(next)
            ),
        };
        tell(db, id, t.id, news, user.email_roster).await?;
    }
    Ok(())
}

/// The page that a notification is about, within the tournament.
pub(crate) fn page_of(key: &str, user: i32) -> String {
    let mut parts = key.split(':');
    match parts.next().unwrap_or_default() {
        "draft" | "turn" | "outbid" => "draft".to_owned(),
        "bids" => "bids".to_owned(),
        "trade" => "trades".to_owned(),
        "notice" | "out" => String::new(),
        "report" => format!("report/{}", parts.nth(1).unwrap_or_default()),
        _ => format!("user/{user}/picks"),
    }
}

fn date(next: &NextCompetition) -> String {
    next.start_date.format("%A %-d %B %Y").to_string()
}

/// For example "2 empty MPO slots and 1 empty FPO slot".
fn slots(missing: &[Missing]) -> String {
    let all: Vec<String> = missing
        .iter()
        .map(|m| {
            let division = m.division.map_or(String::new(), |d| format!("{d} "));
            let s = if m.empty == 1 { "" } else { "s" };
            format!("{} empty {division}slot{s}", m.empty)
        })
        .collect();
    match all.split_last() {
        Some((last, others)) if !others.is_empty() => format!("{} and {last}", others.join(", ")),
        _ => all.concat(),
    }
}

fn open_body(next: Option<&NextCompetition>, missing: &[Missing]) -> String {
    let mut body = match next {
        Some(n) => format!(
            "You can change your picks until {} starts on {}.",
            n.name,
            date(n)
        ),
        None => "You can change your picks until the next competition starts.".to_owned(),
    };
    if !missing.is_empty() {
        body += &format!(" Your roster is not full: you have {}.", slots(missing));
    }
    body
}

/// Does nothing if the user has been told already, or is the computer.
pub(crate) async fn tell(
    db: &impl ConnectionTrait,
    user: i32,
    tournament: i32,
    news: News,
    mail: bool,
) -> Result<()> {
    if crate::computer::is_one(db, user).await? {
        return Ok(());
    }
    notification::Entity::insert(notification::ActiveModel {
        id: NotSet,
        user_id: Set(user),
        fantasy_tournament_id: Set(tournament),
        key: Set(news.key),
        title: Set(news.title),
        body: Set(news.body),
        created_at: Set(Utc::now().fixed_offset()),
        read: Set(false),
        mail: Set(mail),
        push: Set(true),
    })
    .on_conflict(
        OnConflict::columns([notification::Column::UserId, notification::Column::Key])
            .do_nothing()
            .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    Ok(())
}

/// As it is told to someone who may have paused the results.
pub(crate) fn without_result(
    mut n: notification::Model,
    hidden: &HashSet<(i32, i32)>,
) -> notification::Model {
    if pause::told_by(&n.key).is_some_and(|c| hidden.contains(&(n.user_id, c))) {
        (n.title, n.body) = pause::masked();
    }
    n
}

/// Everything new for a user goes in one mail.
async fn send_mails(db: &DatabaseConnection) -> std::result::Result<(), String> {
    let waiting = notification::Entity::find()
        .filter(notification::Column::Mail.eq(true))
        .filter(notification::Column::CreatedAt.gt(Utc::now() - Duration::hours(MAIL_HOURS)))
        .order_by_asc(notification::Column::Id)
        .all(db)
        .await
        .map_err(|e| e.to_string())?;
    if waiting.is_empty() {
        return Ok(());
    }
    let Some(mailer) = Mailer::from_env()? else {
        return Ok(());
    };
    let mut per_user: BTreeMap<i32, Vec<notification::Model>> = BTreeMap::new();
    let hidden = pause::hidden_from(db, waiting.iter().map(|n| n.user_id).collect())
        .await
        .map_err(|e| format!("{e:?}"))?;
    for n in waiting {
        let n = without_result(n, &hidden);
        per_user.entry(n.user_id).or_default().push(n);
    }
    let mut problem = Ok(());
    for (id, news) in per_user {
        let user = user::Entity::find_by_id(id)
            .one(db)
            .await
            .map_err(|e| e.to_string())?;
        if let Some((name, email)) = user.and_then(|u| u.email.map(|e| (u.name, e))) {
            let (subject, text) = mail_text(&name, &news);
            if let Err(e) = mailer.send(&email, &subject, text).await {
                // One bad address must not stop the others
                problem = Err(format!("to user {id}: {e}"));
                continue;
            }
        }
        notification::Entity::update_many()
            .col_expr(notification::Column::Mail, Expr::value(false))
            .filter(notification::Column::Id.is_in(news.iter().map(|n| n.id)))
            .exec(db)
            .await
            .map_err(|e| e.to_string())?;
    }
    problem
}

fn mail_text(name: &str, news: &[notification::Model]) -> (String, String) {
    let site = env("PUBLIC_URL").unwrap_or_else(|| "https://rustlingchains.levandevideo.se".into());
    let site = site.trim_end_matches('/');
    let subject = match news {
        [one] => one.title.clone(),
        many => format!("{} updates from Rustling Chains", many.len()),
    };
    let mut text = format!("Hi {name}!\n\n");
    for n in news {
        text += &format!(
            "{}\n{}\n{site}/#/tournament/{}/{}\n\n",
            n.title,
            n.body,
            n.fantasy_tournament_id,
            page_of(&n.key, n.user_id)
        );
    }
    text += &format!("You choose which mails you get under Account:\n{site}/#/account\n");
    (subject, text)
}

#[derive(Serialize, JsonSchema)]
pub struct Notification {
    id: i32,
    tournament_id: i32,
    /// What it is about, within the tournament's address
    page: String,
    title: String,
    body: String,
    created_at: DateTime<FixedOffset>,
    read: bool,
    /// Tells how a competition went
    result: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct Inbox {
    unread: u64,
    /// New posts and answers on the bulletin board
    forum: i64,
    /// From the admins, to pop up
    message: Option<Broadcast>,
    /// The latest first
    items: Vec<Notification>,
}

pub async fn inbox(db: &DatabaseConnection, user_id: i32) -> Result<Inbox> {
    let mine = notification::Entity::find().filter(notification::Column::UserId.eq(user_id));
    let unread = mine
        .clone()
        .filter(notification::Column::Read.eq(false))
        .count(db)
        .await
        .map_err(db_error)?;
    let hidden = pause::hidden_from(db, vec![user_id]).await?;
    let items = mine
        .order_by_desc(notification::Column::Id)
        .limit(SHOWN)
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .map(|n| without_result(n, &hidden))
        .map(|n| Notification {
            result: pause::told_by(&n.key).is_some(),
            id: n.id,
            page: page_of(&n.key, n.user_id),
            tournament_id: n.fantasy_tournament_id,
            title: n.title,
            body: n.body,
            created_at: n.created_at,
            read: n.read,
        })
        .collect();
    let forum = crate::forum::unseen(db, user_id).await?;
    Ok(Inbox {
        unread,
        forum,
        message: crate::broadcast::waiting(db, user_id).await?,
        items,
    })
}

/// Up to the latest one that the user has seen.
pub async fn mark_read(db: &impl ConnectionTrait, user_id: i32, latest: i32) -> Result<()> {
    notification::Entity::update_many()
        .col_expr(notification::Column::Read, Expr::value(true))
        .filter(notification::Column::UserId.eq(user_id))
        .filter(notification::Column::Id.lte(latest))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

/// Which notifications also come by e-mail.
#[derive(Serialize, Deserialize, JsonSchema)]
pub struct MailSettings {
    window: bool,
    roster: bool,
    draft: bool,
    /// Bids and trades
    #[serde(default = "yes")]
    deals: bool,
    /// After each competition
    #[serde(default = "yes")]
    report: bool,
}

fn yes() -> bool {
    true
}

impl MailSettings {
    pub fn of(user: &user::Model) -> Self {
        Self {
            window: user.email_window,
            roster: user.email_roster,
            draft: user.email_draft,
            deals: user.email_deals,
            report: user.email_report,
        }
    }
}

pub async fn set_mail_settings(
    db: &impl ConnectionTrait,
    user: &user::Model,
    new: MailSettings,
) -> Result<()> {
    let mut user = user.clone().into_active_model();
    user.email_window = Set(new.window);
    user.email_roster = Set(new.roster);
    user.email_draft = Set(new.draft);
    user.email_deals = Set(new.deals);
    user.email_report = Set(new.report);
    user.update(db).await.map_err(db_error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::Division;

    #[test]
    fn reminders() {
        assert!(Reminder::due(Duration::hours(31)).is_none());
        assert!(Reminder::due(Duration::hours(30)) == Some(Reminder::Soon));
        assert!(Reminder::due(Duration::hours(3)) == Some(Reminder::Last));
        // The day has begun but not the play
        assert!(Reminder::due(Duration::hours(-5)) == Some(Reminder::Last));
    }

    #[test]
    fn leads_to_pages() {
        assert_eq!(page_of("report:4:109368", 7), "report/109368");
        assert_eq!(page_of("draft:4", 7), "draft");
        assert_eq!(page_of("open:4:first", 7), "user/7/picks");
    }

    #[test]
    fn counts_slots() {
        let m = |division, empty| Missing { division, empty };
        assert_eq!(slots(&[m(Some(Division::MPO), 1)]), "1 empty MPO slot");
        assert_eq!(slots(&[m(None, 2)]), "2 empty slots");
        assert_eq!(
            slots(&[m(Some(Division::MPO), 2), m(Some(Division::FPO), 1)]),
            "2 empty MPO slots and 1 empty FPO slot"
        );
        assert_eq!(
            slots(&[
                m(Some(Division::MPO), 1),
                m(Some(Division::MP40), 2),
                m(Some(Division::FA1), 1)
            ]),
            "1 empty MPO slot, 2 empty MP40 slots and 1 empty FA1 slot"
        );
    }
}
