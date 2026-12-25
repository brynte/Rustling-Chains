//! Choosing a competition: its tier, then one of PDGA's upcoming events, or a
//! placeholder for one that is not there yet.

use crate::api::{Api, Load};
use crate::background::Work;
use crate::types::{Calendar, Division, Level, UpcomingEvent};
use crate::widgets;
use chrono::NaiveDate;
use egui::Ui;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const LIST: &str = "/upcoming-events";

/// How many hits of a search are shown.
const HITS: usize = 30;

/// Countries as PDGA spells them. A country missing here can still be chosen
/// by itself.
const GROUPS: [(&str, &[&str]); 7] = [
    (
        "Nordic countries",
        &[
            "Aland Islands",
            "Denmark",
            "Finland",
            "Iceland",
            "Norway",
            "Sweden",
        ],
    ),
    (
        "Europe",
        &[
            "Aland Islands",
            "Austria",
            "Belgium",
            "Bulgaria",
            "Croatia",
            "Czech Republic",
            "Denmark",
            "Estonia",
            "Finland",
            "France",
            "Germany",
            "Greece",
            "Hungary",
            "Iceland",
            "Ireland",
            "Italy",
            "Latvia",
            "Lithuania",
            "Luxembourg",
            "Montenegro",
            "Netherlands",
            "Norway",
            "Poland",
            "Portugal",
            "Romania",
            "Russia",
            "Serbia",
            "Slovakia",
            "Slovenia",
            "Spain",
            "Sweden",
            "Switzerland",
            "Ukraine",
            "United Kingdom",
        ],
    ),
    (
        "North America",
        &[
            "Bahamas",
            "Belize",
            "Canada",
            "Costa Rica",
            "Dominican Republic",
            "Guatemala",
            "Mexico",
            "Nicaragua",
            "Panama",
            "Puerto Rico",
            "United States",
        ],
    ),
    (
        "South America",
        &[
            "Argentina",
            "Brazil",
            "Colombia",
            "Paraguay",
            "Uruguay",
            "Venezuela",
        ],
    ),
    (
        "Asia",
        &[
            "Armenia",
            "Cambodia",
            "China",
            "Chinese Taipei",
            "India",
            "Israel",
            "Japan",
            "Malaysia",
            "Mongolia",
            "Philippines",
            "Singapore",
            "South Korea",
            "Thailand",
            "Vietnam",
        ],
    ),
    (
        "Africa",
        &[
            "Egypt",
            "Ethiopia",
            "Ghana",
            "Kenya",
            "Mauritius",
            "Rwanda",
            "South Africa",
            "Tanzania",
            "Uganda",
            "Zambia",
        ],
    ),
    ("Oceania", &["Australia", "New Zealand"]),
];

#[derive(Clone, Debug, Default, PartialEq)]
enum Area {
    #[default]
    Anywhere,
    /// An index in GROUPS.
    Group(usize),
    Country(String),
}

impl Area {
    fn label(&self) -> &str {
        match self {
            Self::Anywhere => "Anywhere",
            Self::Group(i) => GROUPS[*i].0,
            Self::Country(c) => c,
        }
    }

    fn has(&self, country: &str) -> bool {
        match self {
            Self::Anywhere => true,
            Self::Group(i) => GROUPS[*i].1.contains(&country),
            Self::Country(c) => c == country,
        }
    }
}

/// How the competition is given.
#[derive(Default)]
enum Source {
    #[default]
    List,
    /// The number of a PDGA event, typed in.
    Number(String),
    /// Not in PDGA's calendar yet.
    Placeholder { name: String, date: String },
}

/// The placeholder that the choice will replace.
struct Connect {
    id: i32,
    about: String,
}

#[derive(Default)]
pub struct EventPicker {
    connect: Option<Connect>,
    /// Those of the tournament, which decide what is shown at first.
    divisions: Option<Load<Vec<Division>>>,
    /// Whether to show events without pro divisions.
    amateurs: bool,
    /// Finds events in all tiers.
    search: String,
    level: Option<Level>,
    area: Area,
    /// A state or province in the chosen country.
    region: Option<String>,
    /// The year and month that it starts.
    month: Option<(i32, u32)>,
    event: Option<u32>,
    source: Source,
    calendar: Option<Load<Calendar>>,
    fetched: f64,
}

impl EventPicker {
    /// Finds the real competition for a placeholder.
    pub fn connect(id: i32, name: &str, level: Level, start: NaiveDate) -> Self {
        Self {
            connect: Some(Connect {
                id,
                about: format!("{name} · {start}"),
            }),
            level: Some(level),
            ..Default::default()
        }
    }

    pub fn title(&self) -> &'static str {
        match self.connect {
            Some(_) => "Connect placeholder",
            None => "Add competition",
        }
    }

    pub fn button(&self) -> &'static str {
        match (&self.connect, &self.source) {
            (Some(_), _) => "Connect",
            (None, Source::Placeholder { .. }) => "Add placeholder",
            _ => "Add",
        }
    }

    /// Ready for another one, with the same tier and filters.
    pub fn next(&mut self) {
        self.search.clear();
        self.event = None;
        match &mut self.source {
            Source::List => {}
            Source::Number(number) => number.clear(),
            Source::Placeholder { name, date } => {
                name.clear();
                date.clear();
            }
        }
    }

    /// The placeholder being connected, if that is what this is for.
    pub fn placeholder(&self) -> Option<i32> {
        self.connect.as_ref().map(|c| c.id)
    }

    /// Fetches the list, and again now and then while the server is filling it.
    pub fn poll(&mut self, ctx: &egui::Context, api: &Api, tournament: Option<i32>) {
        if let (None, Some(id)) = (&self.divisions, tournament) {
            let path = format!("/fantasy-tournament/{id}/divisions");
            self.divisions = Some(Load::new(api.get(&path)));
        }
        if let Some(divisions) = &mut self.divisions {
            let waited = divisions.get().is_none();
            divisions.poll(api);
            if let (true, Some(d)) = (waited, divisions.ok()) {
                self.amateurs = d.iter().any(|d| d.is_amateur());
            }
        }
        let now = ctx.input(|i| i.time);
        let Some(load) = &mut self.calendar else {
            self.calendar = Some(Load::new(api.get(LIST)));
            self.fetched = now;
            return;
        };
        load.poll(api);
        if load.ok().is_some_and(|c| c.fetching) {
            if now - self.fetched > 5.0 {
                load.reload(api.get(LIST));
                self.fetched = now;
            }
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
    }

    /// The path and body of the request, or None while something is missing.
    pub fn request(&self, tournament: i32) -> Option<(String, Value)> {
        let base = format!("/fantasy-tournament/{tournament}");
        let level = self.level?;
        let competition_id: u32 = match &self.source {
            Source::Placeholder { name, date } => {
                let name = name.trim();
                let start_date: NaiveDate = date.trim().parse().ok()?;
                return (!name.is_empty()).then(|| {
                    (
                        format!("{base}/placeholder"),
                        json!({"name": name, "level": level, "start_date": start_date}),
                    )
                });
            }
            Source::Number(number) => number.trim().parse().ok()?,
            Source::List => self.event?,
        };
        let path = match &self.connect {
            Some(c) => format!("{base}/placeholder/{}/connect", c.id),
            None => format!("{base}/competition/add"),
        };
        Some((path, json!({"competition_id": competition_id, "level": level})))
    }

    /// The request, for the background, or None while something is missing.
    pub fn work(&self, tournament: i32) -> Option<Work> {
        let (path, body) = self.request(tournament)?;
        let event = body["competition_id"].as_u64().map(|id| id as u32);
        let calendar = self.calendar.as_ref().and_then(|c| c.ok());
        let known = calendar.and_then(|c| c.events.iter().find(|e| Some(e.id) == event));
        let name = match (known, event, &self.source) {
            (Some(e), ..) => e.name.clone(),
            (_, Some(id), _) => format!("Event {id}"),
            (_, _, Source::Placeholder { name, .. }) => name.trim().to_owned(),
            _ => return None,
        };
        Some(Work {
            tournament,
            name,
            event,
            replaces: self.placeholder(),
            path,
            body,
        })
    }

    /// `added` are the competitions that the tournament already has.
    pub fn show(&mut self, ui: &mut Ui, added: &[i32]) {
        if let Some(c) = &self.connect {
            ui.label(&c.about);
            widgets::muted(ui, "Choose the PDGA event that takes its place.");
        }
        if matches!(self.source, Source::List) {
            ui.label("Search");
            ui.add(
                widgets::field(&mut self.search)
                    .hint_text("Name, place or PDGA number")
                    .desired_width(f32::INFINITY),
            );
            ui.checkbox(&mut self.amateurs, "Also events for amateurs only");
            if !self.search.trim().is_empty() {
                self.hits(ui, added);
                return;
            }
        }
        ui.label("Tier");
        let before = self.level;
        ui.horizontal_wrapped(|ui| {
            for l in Level::ALL {
                ui.selectable_value(&mut self.level, Some(l), l.label());
            }
        });
        if self.level != before {
            self.event = None;
            self.region = None;
        }
        let Some(level) = self.level else {
            widgets::muted(ui, "Search, or choose a tier to see its upcoming events.");
            return;
        };
        match &mut self.source {
            Source::List => {
                if let Some(calendar) = &self.calendar {
                    let (area, region) = (&mut self.area, &mut self.region);
                    let (month, event) = (&mut self.month, &mut self.event);
                    let amateurs = self.amateurs;
                    widgets::loaded(ui, calendar, |ui, c| {
                        list(ui, c, level, amateurs, added, area, region, month, event);
                    });
                }
            }
            Source::Number(number) => {
                ui.label("PDGA event number");
                let field = ui.add(widgets::field(number).desired_width(f32::INFINITY));
                if number.is_empty() && ui.memory(|m| m.focused().is_none()) {
                    field.request_focus();
                }
                widgets::muted(
                    ui,
                    "The number last in the address of the event's page on pdga.com.",
                );
                if !number.trim().is_empty() && number.trim().parse::<u32>().is_err() {
                    widgets::error(ui, "Only digits, please");
                }
            }
            Source::Placeholder { name, date } => {
                ui.label("Name");
                ui.add(widgets::field(name).desired_width(f32::INFINITY));
                ui.label("Starts (year-month-day)");
                ui.add(
                    widgets::field(date)
                        .hint_text("e.g. 2027-06-25")
                        .desired_width(f32::INFINITY),
                );
                if date.trim().len() >= 10 && date.trim().parse::<NaiveDate>().is_err() {
                    widgets::error(ui, "Write the date like 2027-06-25");
                }
                widgets::muted(
                    ui,
                    "The date decides when the trading window opens. Connect the placeholder \
                     to the PDGA event when there is one.",
                );
            }
        }
        ui.add_space(4.0);
        if !matches!(self.source, Source::List) && ui.link("Choose from PDGA's list").clicked() {
            self.source = Source::List;
        }
        if !matches!(self.source, Source::Number(_)) && ui.link("Enter a PDGA event number").clicked() {
            self.source = Source::Number(String::new());
        }
        if self.connect.is_none()
            && !matches!(self.source, Source::Placeholder { .. })
            && ui.link("Not in PDGA yet? Add a placeholder").clicked()
        {
            self.source = Source::Placeholder {
                name: String::new(),
                date: String::new(),
            };
        }
    }
}

impl EventPicker {
    /// What the search finds, whatever the filters say. A choice fills them in.
    fn hits(&mut self, ui: &mut Ui, added: &[i32]) {
        // Nothing that is out of sight must be added by mistake.
        self.event = None;
        let Some(calendar) = &self.calendar else { return };
        let words: Vec<String> = self.search.split_whitespace().map(plain).collect();
        let (mut chosen, amateurs) = (None, self.amateurs);
        widgets::loaded(ui, calendar, |ui, c| {
            let hits: Vec<_> = c
                .events
                .iter()
                .filter(|e| (amateurs || !e.amateur) && matches(e, &words))
                .collect();
            if c.fetching {
                ui.horizontal(|ui| {
                    ui.spinner();
                    widgets::muted(ui, "Still fetching events from PDGA…");
                });
            }
            match hits.len() {
                0 => widgets::muted(ui, "None of PDGA's upcoming events match."),
                1 => widgets::muted(ui, "1 event"),
                n if n > HITS => {
                    widgets::muted(ui, &format!("{n} events. The first {HITS} are shown."));
                }
                n => widgets::muted(ui, &format!("{n} events")),
            }
            egui::ScrollArea::vertical()
                .id_salt("hits")
                .max_height(320.0)
                .show(ui, |ui| {
                    for e in hits.into_iter().take(HITS) {
                        let there = added.contains(&(e.id as i32));
                        let about = if there { "Already added" } else { e.level.label() };
                        let text = format!("{}\n{about} · {} · {}", e.name, e.dates, e.place());
                        let row = egui::Button::new(text)
                            .wrap()
                            .min_size(egui::vec2(ui.available_width() - 10.0, 0.0));
                        if ui.add_enabled(!there, row).clicked() {
                            chosen = Some((e.id, e.level));
                        }
                    }
                });
        });
        if let Some((id, level)) = chosen {
            self.search.clear();
            self.event = Some(id);
            self.level = Some(level);
            self.area = Area::default();
            self.region = None;
            self.month = None;
        }
    }
}

/// Lower case and without accents, since PDGA writes both "Järva" and "Jarva".
fn plain(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'å' | 'ä' | 'á' | 'à' | 'â' | 'ã' | 'æ' => 'a',
            'ö' | 'ø' | 'ó' | 'ò' | 'ô' | 'õ' => 'o',
            'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ü' | 'ú' | 'ù' | 'û' | 'ů' => 'u',
            'ý' => 'y',
            'č' | 'ç' | 'ć' => 'c',
            'š' | 'ś' => 's',
            'ž' | 'ź' | 'ż' => 'z',
            'ř' => 'r',
            'ñ' | 'ń' | 'ň' => 'n',
            'ł' => 'l',
            c => c,
        })
        .collect()
}

/// Whether all the words are in the name or place, or start the number.
fn matches(event: &UpcomingEvent, words: &[String]) -> bool {
    let text = plain(&format!("{} {}", event.name, event.place()));
    let id = event.id.to_string();
    words
        .iter()
        .all(|w| text.contains(w.as_str()) || id.starts_with(w.as_str()))
}

#[allow(clippy::too_many_arguments)]
fn list(
    ui: &mut Ui,
    calendar: &Calendar,
    level: Level,
    amateurs: bool,
    added: &[i32],
    area: &mut Area,
    region: &mut Option<String>,
    month: &mut Option<(i32, u32)>,
    event: &mut Option<u32>,
) {
    let events: Vec<&UpcomingEvent> = calendar
        .events
        .iter()
        .filter(|e| e.level == level && (amateurs || !e.amateur) && !added.contains(&(e.id as i32)))
        .collect();

    ui.label("Area");
    let before = area.clone();
    dropdown(ui, "area", area.label().to_owned(), |ui| {
        ui.selectable_value(area, Area::Anywhere, format!("Anywhere ({})", events.len()));
        for (i, (name, _)) in GROUPS.iter().enumerate() {
            let group = Area::Group(i);
            let count = events.iter().filter(|e| group.has(&e.country)).count();
            if count > 0 {
                ui.selectable_value(area, group, format!("{name} ({count})"));
            }
        }
        ui.separator();
        for (country, count) in counted(events.iter().map(|e| e.country.as_str())) {
            ui.selectable_value(
                area,
                Area::Country(country.to_owned()),
                format!("{country} ({count})"),
            );
        }
    });
    if *area != before {
        *region = None;
    }
    let events: Vec<_> = events.into_iter().filter(|e| area.has(&e.country)).collect();

    if matches!(area, Area::Country(_)) {
        let regions = counted(events.iter().filter_map(|e| e.region.as_deref()));
        if regions.len() > 1 {
            ui.label("State or province");
            dropdown(
                ui,
                "region",
                region.clone().unwrap_or_else(|| "All".to_owned()),
                |ui| {
                    ui.selectable_value(region, None, format!("All ({})", events.len()));
                    for (name, count) in regions {
                        ui.selectable_value(region, Some(name.to_owned()), format!("{name} ({count})"));
                    }
                },
            );
        }
    }
    let events: Vec<_> = events
        .into_iter()
        .filter(|e| region.is_none() || e.region == *region)
        .collect();

    let months = counted(events.iter().filter_map(|e| e.month()));
    ui.label("Starts in");
    dropdown(
        ui,
        "month",
        month.map_or_else(|| "Any month".to_owned(), month_name),
        |ui| {
            ui.selectable_value(month, None, format!("Any month ({})", events.len()));
            for (m, count) in months {
                ui.selectable_value(month, Some(m), format!("{} ({count})", month_name(m)));
            }
        },
    );
    let events: Vec<_> = events
        .into_iter()
        .filter(|e| month.is_none() || e.month() == *month)
        .collect();

    // A choice that the filters have hidden must not be added by mistake.
    if event.is_some_and(|id| events.iter().all(|e| e.id != id)) {
        *event = None;
    }
    if calendar.fetching {
        ui.horizontal(|ui| {
            ui.spinner();
            widgets::muted(ui, "Still fetching events from PDGA…");
        });
    }
    if calendar.failed && (calendar.fetching || calendar.events.is_empty()) {
        widgets::error(ui, "PDGA does not answer. The server tries again soon.");
    }
    if events.is_empty() {
        if !calendar.fetching {
            widgets::muted(ui, "PDGA has no upcoming events here yet.");
        }
        return;
    }
    ui.label(format!("Competition ({} to choose from)", events.len()));
    let chosen = events.iter().find(|e| Some(e.id) == *event);
    dropdown(
        ui,
        "event",
        chosen.map_or_else(|| "Choose a competition".to_owned(), |e| e.name.clone()),
        |ui| {
            for e in &events {
                let text = format!("{}\n{} · {}", e.name, e.dates, e.place());
                ui.selectable_value(event, Some(e.id), text);
            }
        },
    );
    if let Some(e) = chosen {
        widgets::muted(ui, &format!("{} · {}", e.dates, e.place()));
    }
}

/// How many there are of each, in order.
fn counted<T: Ord>(items: impl Iterator<Item = T>) -> BTreeMap<T, usize> {
    let mut counts = BTreeMap::new();
    for item in items {
        *counts.entry(item).or_default() += 1;
    }
    counts
}

fn month_name((year, month): (i32, u32)) -> String {
    NaiveDate::from_ymd_opt(year, month, 1).map_or_else(String::new, |d| d.format("%B %Y").to_string())
}

fn dropdown(ui: &mut Ui, id: &str, selected: String, items: impl FnOnce(&mut Ui)) {
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width() - 10.0)
        .height(320.0)
        .truncate()
        .selected_text(selected)
        .show_ui(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            items(ui);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas() {
        let nordic = Area::Group(0);
        assert!(nordic.has("Sweden") && !nordic.has("Estonia"));
        assert!(Area::Group(1).has("Estonia"));
        assert!(Area::Anywhere.has("Atlantis"));
        assert!(!Area::Country("Norway".into()).has("Sweden"));
        // Everything Nordic is also European.
        assert!(GROUPS[0].1.iter().all(|c| GROUPS[1].1.contains(c)));
    }

    #[test]
    fn months() {
        for (dates, expected) in [
            ("January 9 - 10, 2027", Some((2027, 1))),
            ("December 25, 2026", Some((2026, 12))),
            ("November 6, 2026 - January 1, 2027", Some((2026, 11))),
            ("October 24 - December 26, 2026", Some((2026, 10))),
            ("", None),
            ("To be decided", None),
        ] {
            let event = UpcomingEvent {
                id: 1,
                name: String::new(),
                level: Level::CTier,
                dates: dates.into(),
                city: String::new(),
                region: None,
                country: String::new(),
                amateur: false,
            };
            assert_eq!(event.month(), expected, "{dates}");
        }
        assert_eq!(month_name((2027, 1)), "January 2027");
    }

    #[test]
    fn searches() {
        let event = UpcomingEvent {
            id: 98765,
            name: "Järva Open".into(),
            level: Level::BTier,
            dates: "June 4 - 6, 2027".into(),
            city: "Stockholm".into(),
            region: None,
            country: "Sweden".into(),
            amateur: false,
        };
        let finds = |search: &str| {
            let words: Vec<String> = search.split_whitespace().map(plain).collect();
            matches(&event, &words)
        };
        for hit in ["jarva", "JÄRVA", "open järva", "sweden järva", "stockh", "987"] {
            assert!(finds(hit), "{hit}");
        }
        for miss in ["järva norway", "765", "jarvi"] {
            assert!(!finds(miss), "{miss}");
        }
    }

    #[test]
    fn requests() {
        let mut p = EventPicker {
            event: Some(5),
            ..Default::default()
        };
        assert!(p.request(1).is_none());
        p.level = Some(Level::Major);
        let (path, body) = p.request(1).unwrap();
        assert_eq!(path, "/fantasy-tournament/1/competition/add");
        assert_eq!(body, json!({"competition_id": 5, "level": "Major"}));
        // A number being typed wins over an earlier choice.
        p.source = Source::Number("7x".into());
        assert!(p.request(1).is_none());
        p.source = Source::Number(" 78 ".into());
        assert_eq!(p.request(1).unwrap().1["competition_id"], 78);
        let work = p.work(1).unwrap();
        assert_eq!((work.name.as_str(), work.event), ("Event 78", Some(78)));
    }

    #[test]
    fn placeholders() {
        let mut p = EventPicker {
            level: Some(Level::Elite),
            ..Default::default()
        };
        p.source = Source::Placeholder {
            name: " Ale Open ".into(),
            date: "2027-07".into(),
        };
        assert!(p.request(1).is_none());
        p.source = Source::Placeholder {
            name: " Ale Open ".into(),
            date: "2027-07-02".into(),
        };
        let (path, body) = p.request(1).unwrap();
        assert_eq!(path, "/fantasy-tournament/1/placeholder");
        let work = p.work(1).unwrap();
        assert_eq!((work.name.as_str(), work.event), ("Ale Open", None));
        assert_eq!(
            body,
            json!({"name": "Ale Open", "level": "Elite", "start_date": "2027-07-02"})
        );

        let mut p = EventPicker::connect(-3, "Ale Open", Level::Elite, "2027-07-02".parse().unwrap());
        p.event = Some(9);
        let (path, body) = p.request(1).unwrap();
        assert_eq!(path, "/fantasy-tournament/1/placeholder/-3/connect");
        assert_eq!(p.work(1).unwrap().replaces, Some(-3));
        assert_eq!(body, json!({"competition_id": 9, "level": "Elite"}));
    }
}
