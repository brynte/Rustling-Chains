//! A calendar that phones and computers can subscribe to: drafts, trading windows
//! and competitions. Its secret address is the only protection it has.

use crate::admin::db_error;
use crate::dto::ExchangeWindowStatus;
use crate::error::GenericError;
use crate::get_competitions_in_fantasy_tournament;
use crate::status::full_name;
use chrono::{DateTime, Days, Duration, NaiveDate, Utc};
use entity::{fantasy_tournament, user, user_in_fantasy_tournament};
use rand::distributions::{Alphanumeric, DistString};
use sea_orm::ActiveValue::Set;
use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, IntoActiveModel, QueryFilter};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, GenericError>;

/// The address, which is made the first time. With `new`, the old one stops working.
pub async fn address(db: &impl ConnectionTrait, user: &user::Model, new: bool) -> Result<String> {
    let token = match &user.calendar_token {
        Some(token) if !new => token.clone(),
        _ => {
            let token = Alphanumeric.sample_string(&mut rand::rngs::OsRng, 32);
            let mut row = user.clone().into_active_model();
            row.calendar_token = Set(Some(token.clone()));
            row.update(db).await.map_err(db_error)?;
            token
        }
    };
    let site =
        crate::mail::env("PUBLIC_URL").unwrap_or_else(|| "https://rustlingchains.levandevideo.se".into());
    Ok(format!(
        "{}/api/calendar/{token}/feed.ics",
        site.trim_end_matches('/')
    ))
}

enum When {
    /// The first and the last day
    Days(NaiveDate, NaiveDate),
    At(DateTime<Utc>),
}

struct Event {
    id: String,
    title: String,
    text: String,
    when: When,
}

fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\r', "")
        .replace('\n', "\\n")
}

/// Lines can be at most 75 bytes; the rest goes on the next, after a space.
fn folded(line: &str) -> String {
    let mut out = String::new();
    let mut length = 0;
    for c in line.chars() {
        if length + c.len_utf8() > 74 {
            out += "\r\n ";
            length = 1;
        }
        out.push(c);
        length += c.len_utf8();
    }
    out + "\r\n"
}

fn written(events: &[Event], now: DateTime<Utc>) -> String {
    let time = |t: DateTime<Utc>| t.format("%Y%m%dT%H%M%SZ").to_string();
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_owned(),
        "VERSION:2.0".into(),
        "PRODID:-//Rustling Chains//Fantasy//EN".into(),
        "X-WR-CALNAME:Rustling Chains".into(),
        "REFRESH-INTERVAL;VALUE=DURATION:PT6H".into(),
        "X-PUBLISHED-TTL:PT6H".into(),
    ];
    for e in events {
        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:{}@rustlingchains", e.id));
        lines.push(format!("DTSTAMP:{}", time(now)));
        match e.when {
            When::Days(first, last) => {
                let end = last.checked_add_days(Days::new(1)).unwrap_or(last);
                lines.push(format!("DTSTART;VALUE=DATE:{}", first.format("%Y%m%d")));
                lines.push(format!("DTEND;VALUE=DATE:{}", end.format("%Y%m%d")));
            }
            When::At(at) => {
                lines.push(format!("DTSTART:{}", time(at)));
                lines.push(format!("DTEND:{}", time(at + Duration::minutes(30))));
            }
        }
        lines.push(format!("SUMMARY:{}", escaped(&e.title)));
        if !e.text.is_empty() {
            lines.push(format!("DESCRIPTION:{}", escaped(&e.text)));
        }
        lines.push("END:VEVENT".into());
    }
    lines.push("END:VCALENDAR".into());
    lines.iter().map(|l| folded(l)).collect()
}

pub async fn feed(db: &impl ConnectionTrait, token: &str) -> Result<String> {
    let user = user::Entity::find()
        .filter(user::Column::CalendarToken.eq(token))
        .one(db)
        .await
        .map_err(db_error)?
        .ok_or(GenericError::NotFound("There is no such calendar"))?;
    let memberships = user_in_fantasy_tournament::Entity::find()
        .filter(user_in_fantasy_tournament::Column::UserId.eq(user.id))
        .filter(
            user_in_fantasy_tournament::Column::InvitationStatus
                .eq(entity::sea_orm_active_enums::FantasyTournamentInvitationStatus::Accepted),
        )
        .all(db)
        .await
        .map_err(db_error)?;
    let mut events = Vec::new();
    // The same competition can be in several tournaments
    let mut competitions: BTreeMap<i32, Event> = BTreeMap::new();
    for m in memberships {
        let Some(t) = fantasy_tournament::Entity::find_by_id(m.fantasy_tournament_id)
            .one(db)
            .await
            .map_err(db_error)?
        else {
            continue;
        };
        let name = full_name(db, &t).await?;
        for c in get_competitions_in_fantasy_tournament(db, t.id, false).await? {
            competitions
                .entry(c.id)
                .and_modify(|e| e.text += &format!(", {name}"))
                .or_insert_with(|| Event {
                    id: format!("competition-{}", c.id),
                    title: c.name.trim().to_owned(),
                    text: name.clone(),
                    when: When::Days(c.start_date, c.end_date.unwrap_or(c.start_date)),
                });
        }
        if let Some(plan) = crate::draft_plan::show(db, t.id).await? {
            events.push(Event {
                id: format!("draft-{}", t.id),
                title: format!("Draft in {name}"),
                text: String::new(),
                when: When::At(plan.starts_at()),
            });
        }
        let (what, at) = match ExchangeWindowStatus::new(db, user.id as u32, t.id as u32).await? {
            ExchangeWindowStatus::AllowedToReorder { window_opens_at } => (
                "Your trading window opens in",
                Some(window_opens_at.with_timezone(&Utc)),
            ),
            ExchangeWindowStatus::Bids { decided_next } => ("Bids are decided in", decided_next),
            _ => continue,
        };
        if let Some(at) = at {
            events.push(Event {
                id: format!("window-{}-{}", t.id, at.timestamp()),
                title: format!("{what} {name}"),
                text: String::new(),
                when: When::At(at),
            });
        }
    }
    events.extend(competitions.into_values());
    Ok(written(&events, Utc::now()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_events() {
        let now: DateTime<Utc> = "2027-01-01T00:00:00Z".parse().unwrap();
        let day = |d| NaiveDate::from_ymd_opt(2027, 4, d).unwrap();
        let text = written(
            &[Event {
                id: "competition-1".into(),
                title: "Å; long, ".repeat(12),
                text: "a\nb".into(),
                when: When::Days(day(9), day(11)),
            }],
            now,
        );
        assert!(text.contains("DTSTART;VALUE=DATE:20270409\r\nDTEND;VALUE=DATE:20270412\r\n"));
        assert!(text.contains("DESCRIPTION:a\\nb\r\n"));
        assert!(text.split("\r\n").all(|l| l.len() <= 75));
        let whole = text.replace("\r\n ", "");
        assert!(whole.contains(&"Å\\; long\\, ".repeat(12)));
    }
}
