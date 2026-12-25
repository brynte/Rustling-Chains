//! Upcoming events, read from PDGA's public event search. The list is
//! fetched in the background, one page at a time with the pause that PDGA's
//! robots.txt asks for, and saved, so that nobody has to wait for it.

use crate::dto::CompetitionLevel;
use chrono::{DateTime, Days, Utc};
use entity::saved_calendar;
use lazy_static::lazy_static;
use regex::Regex;
use rocket::{error, info};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::OnConflict;
use sea_orm::{ActiveValue::Set, DatabaseConnection, EntityTrait};
use serde::{Deserialize, Serialize};
use std::sync::RwLock;
use std::time::Duration;

const SEARCH: &str = "https://www.pdga.com/tour/search";
const PAUSE: Duration = Duration::from_secs(10);
const REFRESH: Duration = Duration::from_secs(12 * 60 * 60);
const RETRY: Duration = Duration::from_secs(10 * 60);
const MAX_PAGES: usize = 200;

/// PDGA's tiers, with the short lists first, so that the biggest events are
/// there at once. X is for unusual formats, and A/B is A for the pros and B for
/// the amateurs. PDGA also has D, H and W, but no events in them.
const SEARCHES: [&[&str]; 5] = [
    &["M", "XM", "ES", "NT"],
    &["A", "A/B", "A/C", "XA"],
    &["B", "B/A", "B/C", "XB"],
    &["C", "C/A", "C/B", "XC"],
    &["L"],
];

#[derive(Serialize, Deserialize, JsonSchema, Clone, Debug, PartialEq)]
pub struct UpcomingEvent {
    pub id: u32,
    pub name: String,
    pub level: CompetitionLevel,
    /// As PDGA writes them, such as "May 27 - 30, 2027"
    pub dates: String,
    pub city: String,
    /// State or province, when PDGA gives one
    pub region: Option<String>,
    pub country: String,
    /// Has no pro divisions
    #[serde(default)]
    pub amateur: bool,
}

#[derive(Serialize, JsonSchema, Clone, Debug, Default)]
pub struct Calendar {
    /// In the order they start
    pub events: Vec<UpcomingEvent>,
    /// The first fetch is not done, so events may be missing
    pub fetching: bool,
    /// PDGA could not be read the last time
    pub failed: bool,
}

lazy_static! {
    static ref CALENDAR: RwLock<Calendar> = RwLock::new(Calendar {
        fetching: true,
        ..Default::default()
    });
    static ref ROW: Regex = Regex::new(r#"(?s)<tr class="[^"]*\btid-(\d+)\b[^"]*">(.*?)</tr>"#).unwrap();
    static ref CELL: Regex = Regex::new(r#"(?s)views-field-(\w+)" >(.*?)</td>"#).unwrap();
    static ref TAG: Regex = Regex::new(r"(?s)<[^>]*>").unwrap();
    static ref PAGE: Regex = Regex::new(r"[?;&]page=(\d+)").unwrap();
}

pub fn upcoming() -> Calendar {
    CALENDAR.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn change(f: impl FnOnce(&mut Calendar)) {
    f(&mut CALENDAR.write().unwrap_or_else(|e| e.into_inner()));
}

/// Keeps the list up to date. Never returns.
pub async fn keep_updated(db: DatabaseConnection) {
    // What was fetched before a restart is shown at once, and is not fetched
    // again before its time.
    match saved(&db).await {
        Ok(Some((events, fetched_at))) => {
            info!("{} upcoming events saved {fetched_at}", events.len());
            change(|c| {
                *c = Calendar {
                    events,
                    ..Default::default()
                }
            });
            tokio::time::sleep(time_left(fetched_at, Utc::now())).await;
        }
        Ok(None) => {}
        Err(e) => error!("Unable to read the saved events: {e}"),
    }
    loop {
        let wait = match fetch_all().await {
            Ok(events) => {
                info!("{} upcoming events from PDGA", events.len());
                if let Err(e) = save(&db, &events).await {
                    error!("Unable to save the upcoming events: {e}");
                }
                change(|c| {
                    *c = Calendar {
                        events,
                        ..Default::default()
                    }
                });
                REFRESH
            }
            Err(e) => {
                error!("Unable to fetch upcoming events from PDGA: {e}");
                change(|c| c.failed = true);
                RETRY
            }
        };
        tokio::time::sleep(wait).await;
    }
}

/// Until the list is to be fetched again.
fn time_left(fetched_at: DateTime<Utc>, now: DateTime<Utc>) -> Duration {
    let age = (now - fetched_at).to_std().unwrap_or_default();
    REFRESH.saturating_sub(age)
}

async fn saved(db: &DatabaseConnection) -> Result<Option<(Vec<UpcomingEvent>, DateTime<Utc>)>, String> {
    let row = saved_calendar::Entity::find_by_id(1)
        .one(db)
        .await
        .map_err(|e| e.to_string())?;
    row.map(|r| {
        serde_json::from_str(&r.events)
            .map(|events| (events, r.fetched_at.with_timezone(&Utc)))
            .map_err(|e| e.to_string())
    })
    .transpose()
}

async fn save(db: &DatabaseConnection, events: &[UpcomingEvent]) -> Result<(), String> {
    let row = saved_calendar::ActiveModel {
        id: Set(1),
        events: Set(serde_json::to_string(events).map_err(|e| e.to_string())?),
        fetched_at: Set(Utc::now().fixed_offset()),
    };
    saved_calendar::Entity::insert(row)
        .on_conflict(
            OnConflict::column(saved_calendar::Column::Id)
                .update_columns([saved_calendar::Column::Events, saved_calendar::Column::FetchedAt])
                .to_owned(),
        )
        .exec_without_returning(db)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub(crate) fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (compatible; fantasy-disc-golf)")
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())
}

/// Waits until PDGA may be asked again. Shared by everything that reads many
/// pages in the background.
pub(crate) async fn polite() {
    static LAST: tokio::sync::Mutex<Option<tokio::time::Instant>> = tokio::sync::Mutex::const_new(None);
    let mut last = LAST.lock().await;
    if let Some(last) = *last {
        tokio::time::sleep_until(last + PAUSE).await;
    }
    *last = Some(tokio::time::Instant::now());
}

/// The numbers of the majors and elite events that started in the last year, and
/// whether they were for amateurs only.
pub(crate) async fn past_big_events() -> Result<Vec<(u32, bool)>, String> {
    let today = Utc::now().date_naive();
    let client = client()?;
    let mut events = Vec::new();
    let mut page = 0;
    loop {
        let mut query = vec![
            ("date_filter[min][date]", (today - Days::new(365)).to_string()),
            ("date_filter[max][date]", (today - Days::new(1)).to_string()),
            ("page", page.to_string()),
        ];
        query.extend(["M", "ES", "NT"].map(|t| ("Tier[]", t.to_string())));
        polite().await;
        let html = client
            .get(SEARCH)
            .query(&query)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.to_string())?
            .text()
            .await
            .map_err(|e| e.to_string())?;
        events.extend(
            parse(&html)
                .into_iter()
                // Pairs are listed as one player
                .filter(|e| !e.name.to_lowercase().contains("doubles"))
                .map(|e| (e.id, e.amateur)),
        );
        page += 1;
        if page > last_page(&html) || page >= MAX_PAGES {
            return Ok(events);
        }
    }
}

async fn fetch_all() -> Result<Vec<UpcomingEvent>, String> {
    let client = client()?;
    let today = Utc::now().date_naive();
    let last = today + Days::new(730);
    let mut all: Vec<UpcomingEvent> = Vec::new();
    for tiers in SEARCHES {
        let mut page = 0;
        loop {
            let mut query = vec![
                ("date_filter[min][date]", today.to_string()),
                ("date_filter[max][date]", last.to_string()),
                ("page", page.to_string()),
            ];
            query.extend(tiers.iter().map(|t| ("Tier[]", t.to_string())));
            polite().await;
            let html = client
                .get(SEARCH)
                .query(&query)
                .send()
                .await
                .and_then(|r| r.error_for_status())
                .map_err(|e| e.to_string())?
                .text()
                .await
                .map_err(|e| e.to_string())?;
            // Also a search without any hits has the search form
            if !html.contains("date_filter") {
                return Err("the page does not look like the event search".into());
            }
            for event in parse(&html) {
                if all.iter().all(|e| e.id != event.id) {
                    all.push(event);
                }
            }
            // Show what there is while the first list is on its way
            change(|c| {
                if c.fetching {
                    c.events.clone_from(&all);
                }
            });
            page += 1;
            if page > last_page(&html) || page >= MAX_PAGES {
                break;
            }
        }
    }
    Ok(all)
}

/// The number of the last page that this one links to; the first is 0.
fn last_page(html: &str) -> usize {
    PAGE.captures_iter(html)
        .filter_map(|c| c[1].parse().ok())
        .max()
        .unwrap_or(0)
}

fn parse(html: &str) -> Vec<UpcomingEvent> {
    ROW.captures_iter(html)
        .filter_map(|row| {
            let cell = |name: &str| {
                CELL.captures_iter(row.get(2)?.as_str())
                    .find(|c| &c[1] == name)
                    .map(|c| text(&c[2]))
            };
            let amateur = cell("Classification")? == "Am";
            let name = cell("OfficialName")?;
            let location = cell("Location")?;
            let mut place: Vec<&str> = location
                .split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect();
            let country = place.pop().unwrap_or_default().to_owned();
            let region = if place.len() > 1 { place.pop() } else { None };
            Some(UpcomingEvent {
                id: row[1].parse().ok()?,
                level: CompetitionLevel::for_event(&name, level(&cell("Tier")?, &name)?),
                dates: cell("StartDate")?,
                region: region.map(str::to_owned),
                city: place.join(", "),
                country,
                name,
                amateur,
            })
        })
        .collect()
}

/// PDGA has one tier for the whole Elite Series; the rest is in the names.
fn level(tier: &str, name: &str) -> Option<CompetitionLevel> {
    let name = name.to_lowercase();
    Some(match tier {
        "M" | "XM" => CompetitionLevel::Major,
        "ES" | "NT" if name.contains("playoff") => CompetitionLevel::Playoff,
        "ES" | "NT" if name.contains("dgpt+") => CompetitionLevel::ElitePlus,
        "ES" | "NT" => CompetitionLevel::Elite,
        "L" => CompetitionLevel::League,
        _ => match tier.trim_start_matches('X').chars().next()? {
            'A' => CompetitionLevel::ATier,
            'B' => CompetitionLevel::BTier,
            'C' => CompetitionLevel::CTier,
            _ => return None,
        },
    })
}

/// The words of a piece of HTML.
pub(crate) fn text(html: &str) -> String {
    let plain = TAG
        .replace_all(html, "")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&");
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u32, name: &str, class: &str, tier: &str, location: &str) -> String {
        format!(
            r#"<tr class="odd tid-{id} tier-{tier} type-N status-Sanctioned nt-no views-row-first">
            <td class="views-field views-field-OfficialName" >
              <a href="/tour/event/{id}">{name}</a>            </td>
            <td class="views-field views-field-Classification" >
              {class}            </td>
            <td class="views-field views-field-Tier" >
              {tier}            </td>
            <td class="views-field views-field-Location" >
              {location}            </td>
            <td class="views-field views-field-StartDate" >
              June 4 - 6, 2027            </td>
            </tr>"#
        )
    }

    #[test]
    fn reads_events() {
        let html = [
            row(
                1,
                "Bob&#039;s A &amp; B",
                "Pro-Am",
                "A",
                "Estero , Florida, United States",
            ),
            row(2, "Juniors", "Am", "M", "Konopiště, Czech Republic"),
            row(3, "DGPT - Ale Open", "Pro", "ES", "Nol, Sweden"),
            row(
                4,
                "DGPT/JomezPro - Blue Ridge",
                "Pro",
                "A",
                "Marion, North Carolina, United States",
            ),
        ]
        .concat();
        let events = parse(&html);
        assert_eq!(events.iter().map(|e| e.id).collect::<Vec<_>>(), [1, 2, 3, 4]);
        assert_eq!(
            events.iter().map(|e| e.amateur).collect::<Vec<_>>(),
            [false, true, false, false]
        );
        assert_eq!(events[0].name, "Bob's A & B");
        assert_eq!(events[0].city, "Estero");
        assert_eq!(events[0].region.as_deref(), Some("Florida"));
        assert_eq!(events[0].country, "United States");
        assert_eq!(events[0].dates, "June 4 - 6, 2027");
        assert_eq!(events[2].region, None);
        assert_eq!(events[2].country, "Sweden");
        assert_eq!(events[0].level, CompetitionLevel::ATier);
        assert_eq!(events[3].level, CompetitionLevel::Jomez);
    }

    #[test]
    fn levels() {
        use CompetitionLevel::*;
        for (tier, name, expected) in [
            ("M", "2026 PDGA European Open", Some(Major)),
            ("XM", "2026 United States Disc Golf Championship", Some(Major)),
            ("ES", "DGPT Playoffs - MVP Open x OTB", Some(Playoff)),
            ("ES", "DGPT+ Ledgestone Open", Some(ElitePlus)),
            ("ES", "DGPT - Swedish Open", Some(Elite)),
            ("A", "Ale Open", Some(ATier)),
            ("XA", "Ale Dubbel", Some(ATier)),
            ("B/A", "Ale Open", Some(BTier)),
            ("C", "Vintertour", Some(CTier)),
            ("XC", "Ale Dubbel", Some(CTier)),
            ("L", "Onsdagsligan", Some(League)),
            ("D", "Ale", None),
            ("", "Ale", None),
        ] {
            assert_eq!(level(tier, name), expected, "{name}");
        }
    }

    #[test]
    fn waits_for_the_rest_of_the_time() {
        let now = Utc::now();
        let left = |hours| time_left(now - chrono::Duration::hours(hours), now);
        assert_eq!(left(2), REFRESH - Duration::from_secs(2 * 3600));
        assert_eq!(left(30), Duration::ZERO);
        // The clock has been changed
        assert_eq!(left(-1), REFRESH);
    }

    #[test]
    fn pages() {
        assert_eq!(last_page("nothing"), 0);
        assert_eq!(
            last_page(r#"<a href="/tour/search?Tier=A&amp;page=1">2</a><a href="?page=8">last</a>"#),
            8
        );
    }
}
