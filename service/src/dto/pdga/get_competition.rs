use cached::proc_macro::cached;
use chrono::{DateTime, Days, NaiveDate, NaiveTime, TimeZone, Timelike};
use itertools::Itertools;
use rocket::form::validate::Contains;
use rocket::{error, warn};
use serde::{Deserialize, Deserializer};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::dto::{Division, RoundInformation};
use crate::error::GenericError;

#[derive(Deserialize, Debug)]
pub(super) struct CompetitionInfoResponse {
    pub(self) data: ApiCompetitionInfo,
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct ApiRoundLabelInfo {
    #[serde(rename = "Number")]
    round_number: usize,
    label: String,
}

impl From<&ApiRoundLabelInfo> for RoundLabel {
    fn from(info: &ApiRoundLabelInfo) -> Self {
        let label = info.label.to_lowercase();
        if label.contains("round") {
            RoundLabel::Round(info.round_number)
        } else {
            match label.as_str() {
                "finals" | "final" => RoundLabel::Final,
                "playoff" | "playoffs" => RoundLabel::Playoff,
                _ => {
                    warn!("Unknown round label: {}", label);
                    RoundLabel::Other
                }
            }
        }
    }
}

#[derive(Debug, PartialEq, Clone)]
pub enum RoundLabel {
    Final,
    Playoff,
    Round(usize),
    Other,
}
/// This struct is used to store the round number and the label of the round
/// round_number is a 1-indexed number of the round, the number that label contains is arbitrary based on PDGA's API
#[derive(Debug, PartialEq, Clone)]
pub struct RoundLabelInfo {
    pub round_number: usize,
    pub label: RoundLabel,
}

impl PartialEq<RoundLabel> for RoundLabelInfo {
    fn eq(&self, other: &RoundLabel) -> bool {
        self.label == *other
    }
}

impl From<&ApiRoundLabelInfo> for RoundLabelInfo {
    fn from(info: &ApiRoundLabelInfo) -> Self {
        Self {
            round_number: info.round_number,
            label: info.into(),
        }
    }
}

impl RoundLabelInfo {
    pub(crate) fn name(&self) -> String {
        match self.label {
            RoundLabel::Round(n) => format!("Round {n}"),
            RoundLabel::Final => "Final".to_owned(),
            RoundLabel::Playoff => "Playoff".to_owned(),
            RoundLabel::Other => format!("Round {}", self.round_number),
        }
    }

    pub fn get_round_number_from_label(&self, all_round_labels: &[RoundLabelInfo]) -> usize {
        let total_rounds = all_round_labels.len();
        match self.label {
            RoundLabel::Round(round) => round,
            RoundLabel::Final => total_rounds,
            RoundLabel::Playoff => {
                if all_round_labels.iter().any(|r| r.label == RoundLabel::Final) {
                    total_rounds - 1
                } else {
                    total_rounds
                }
            }
            RoundLabel::Other => {
                warn!("Unknown round label: {:?}", self);
                self.round_number
            }
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "PascalCase")]
struct ApiCompetitionInfo {
    #[serde(rename = "SimpleName")]
    name: String,
    divisions: Vec<DivisionWrapper>,
    #[serde(rename = "RoundsList", deserialize_with = "flatten_round_labels")]
    round_labels: Vec<ApiRoundLabelInfo>,
    highest_completed_round: Option<u8>,
    start_date: String,
    end_date: String,
    location: String,
    country: String,
}

fn flatten_round_labels<'de, D>(deserializer: D) -> Result<Vec<ApiRoundLabelInfo>, D::Error>
where
    D: Deserializer<'de>,
{
    let map: HashMap<String, ApiRoundLabelInfo> = Deserialize::deserialize(deserializer)?;
    Ok(map.into_values().collect())
}

#[derive(Deserialize, Debug)]
struct DivisionWrapper {
    #[serde(rename = "Division")]
    division: Division,
}

/// Those that can be used, each once.
fn known(divisions: &[DivisionWrapper]) -> Vec<Division> {
    divisions
        .iter()
        .map(|d| d.division)
        .filter(|d| *d != Division::Unknown)
        .unique()
        .collect()
}

#[derive(Debug, PartialEq, Clone)]
pub struct DateRange {
    start: DateTime<chrono_tz::Tz>,
    end: DateTime<chrono_tz::Tz>,
}

impl DateRange {
    pub async fn new(start: &str, end: &str, location: String, country: String) -> Option<Self> {
        let tz = parse_tz_from_location(location, country)
            .await
            .unwrap_or(chrono_tz::Tz::US__Hawaii);

        let start = dateparser::parse_with(start, &tz, NaiveTime::from_hms_opt(7, 0, 0).unwrap()).ok()?;
        let end = dateparser::parse_with(end, &tz, NaiveTime::from_hms_opt(22, 0, 0).unwrap()).ok()?;

        let start = tz.from_utc_datetime(&start.naive_utc());
        let end = tz.from_utc_datetime(&end.naive_utc());
        Some(Self { start, end })
    }
    async fn from_api_comp_info(info: &ApiCompetitionInfo) -> Option<Self> {
        Self::new(
            &info.start_date,
            &info.end_date,
            info.location.clone(),
            info.country.clone(),
        )
        .await
    }

    pub fn timezone(&self) -> chrono_tz::Tz {
        self.start.timezone()
    }

    pub fn len(&self) -> i64 {
        self.end.signed_duration_since(self.start).num_days()
    }

    pub fn date_times(&self) -> Vec<DateTime<chrono_tz::Tz>> {
        (0..=self.len())
            .filter_map(|x| self.date_time(x as u64))
            .collect()
    }

    fn date_time(&self, day: u64) -> Option<DateTime<chrono_tz::Tz>> {
        if self.len() >= day as i64 {
            Some(self.get_day(day)?)
        } else {
            None
        }
    }

    pub fn get_day(&self, day: u64) -> Option<DateTime<chrono_tz::Tz>> {
        self.start.checked_add_days(chrono::Days::new(day))
    }

    pub(crate) fn start_date(&self) -> NaiveDate {
        self.start.naive_local().date()
    }

    pub(crate) fn end_date(&self) -> NaiveDate {
        self.end.naive_local().date()
    }

    /// This is a temporary function until we find a reliable way to
    /// Know when a competition has ended
    pub fn competition_allowed_to_end(&self) -> bool {
        let current_time = chrono::Local::now().naive_local();
        // 6 in the morning, day after competition should end, local time!
        let earliest_end_time = self
            .end
            .checked_add_days(Days::new(1))
            .unwrap()
            .with_hour(6)
            .unwrap()
            .naive_local();

        current_time >= earliest_end_time
    }
}

#[derive(Debug, PartialEq)]
pub struct CompetitionInfo {
    pub(crate) name: String,
    pub competition_id: u32,
    pub(crate) divisions: Vec<Division>,
    pub(crate) rounds: Vec<RoundInformation>,
    pub(crate) highest_completed_round: Option<u8>,
    pub(crate) date_range: DateRange,
    pub(crate) amount_of_rounds: usize,
}

/// How long a round that is over is used before it is fetched again, for the
/// corrections that PDGA makes afterwards.
const KEEP_ROUND: Duration = Duration::from_secs(60 * 60);

/// Rounds that are over, by competition and round number, and when they were fetched.
#[derive(Default)]
struct FinishedRounds(HashMap<(u32, usize), (Instant, RoundInformation)>);

impl FinishedRounds {
    fn get(&self, key: (u32, usize), now: Instant) -> Option<RoundInformation> {
        self.0
            .get(&key)
            .filter(|(fetched, _)| now.duration_since(*fetched) < KEEP_ROUND)
            .map(|(_, round)| round.clone())
    }

    fn put(&mut self, key: (u32, usize), now: Instant, round: &RoundInformation, divs: &[Division]) {
        self.0
            .retain(|_, (fetched, _)| now.duration_since(*fetched) < KEEP_ROUND);
        if round.is_over(divs) {
            self.0.insert(key, (now, round.clone()));
        } else {
            self.0.remove(&key);
        }
    }
}

static FINISHED_ROUNDS: LazyLock<Mutex<FinishedRounds>> = LazyLock::new(Default::default);

fn finished_rounds() -> MutexGuard<'static, FinishedRounds> {
    FINISHED_ROUNDS.lock().unwrap_or_else(PoisonError::into_inner)
}

impl CompetitionInfo {
    /// Everything as it is at PDGA now, in those of the divisions that it has.
    pub async fn from_web(competition_id: u32, divisions: &[Division]) -> Result<Self, GenericError> {
        Self::fetch(competition_id, divisions, false).await
    }

    /// Like `from_web`, but rounds that are over are only fetched once an hour.
    pub async fn from_web_keeping_rounds(
        competition_id: u32,
        divisions: &[Division],
    ) -> Result<Self, GenericError> {
        Self::fetch(competition_id, divisions, true).await
    }

    async fn fetch(
        competition_id: u32,
        wanted: &[Division],
        keep_rounds: bool,
    ) -> Result<Self, GenericError> {
        let mut info = Self::get_pdga_competition_info(competition_id).await?;
        info.round_labels
            .sort_by(|a, b| a.round_number.cmp(&b.round_number));
        let date_range = DateRange::from_api_comp_info(&info).await.unwrap();

        let mut divs = known(&info.divisions);
        if divs.iter().any(|d| wanted.contains(d)) {
            divs.retain(|d| wanted.contains(d));
        } else {
            // One is enough to tell when the competition starts and is over
            divs.truncate(1);
        }
        let mut rounds = Vec::new();
        let round_labels = info.round_labels.iter().map(RoundLabelInfo::from).collect_vec();
        for round_label in &round_labels {
            let key = (competition_id, round_label.round_number);
            let kept = finished_rounds()
                .get(key, Instant::now())
                // A tournament may have got more divisions
                .filter(|round| divs.iter().all(|d| round.divs.contains(d)));
            if let Some(round) = kept.filter(|_| keep_rounds) {
                rounds.push(round);
            } else if let Ok(round) =
                RoundInformation::new(competition_id as usize, divs.clone(), round_label, &round_labels).await
            {
                finished_rounds().put(key, Instant::now(), &round, &divs);
                rounds.push(round);
            } else {
                rounds.push(RoundInformation::phantom(
                    round_label,
                    competition_id as usize,
                    &round_labels,
                ));
            }
        }
        rounds.sort_by(|a, b| {
            a.label
                .get_round_number_from_label(&round_labels)
                .cmp(&b.label.get_round_number_from_label(&round_labels))
        });

        let out = Self {
            name: info.name,
            competition_id,
            amount_of_rounds: rounds.len(),
            rounds,
            highest_completed_round: info.highest_completed_round,
            divisions: divs,
            date_range,
        };
        Ok(out)
    }

    /// The divisions of an event, with a single request.
    pub(crate) async fn divisions_of(competition_id: u32) -> Result<Vec<Division>, GenericError> {
        Ok(known(
            &Self::get_pdga_competition_info(competition_id).await?.divisions,
        ))
    }

    /// The name, first and last day of an event, with a single request.
    pub(crate) async fn name_and_days(
        competition_id: u32,
    ) -> Result<(String, NaiveDate, NaiveDate), GenericError> {
        let info = Self::get_pdga_competition_info(competition_id).await?;
        let day = |text: &str| {
            dateparser::parse_with(text, &chrono::Utc, NaiveTime::MIN)
                .map(|t| t.date_naive())
                .map_err(|_| GenericError::PdgaGaveUp("PDGA gave a date that could not be read"))
        };
        Ok((info.name.clone(), day(&info.start_date)?, day(&info.end_date)?))
    }

    async fn get_pdga_competition_info(competition_id: u32) -> Result<ApiCompetitionInfo, GenericError> {
        let url = format!("https://www.pdga.com/apps/tournament/live-api/live_results_fetch_event.php?TournID={competition_id}");
        let resp: CompetitionInfoResponse = reqwest::get(url)
            .await
            .map_err(|e| {
                error!("Unable to fetch competition from PDGA: {}", e);
                GenericError::PdgaGaveUp("Internal error while fetching competition from PDGA")
            })?
            .json()
            .await
            .map_err(|e| {
                error!("PDGA issue while converting to json: {:#?}", e);
                GenericError::PdgaGaveUp("PDGA has no such event, or gave an answer that could not be read")
            })?;
        Ok(resp.data)
    }
}

/// The first place OpenStreetMap finds for `place`, as (longitude, latitude).
async fn get_point(place: &str) -> Option<(f64, f64)> {
    #[derive(Deserialize)]
    struct Place {
        lon: String,
        lat: String,
    }
    let places: Vec<Place> = reqwest::Client::new()
        .get("https://nominatim.openstreetmap.org/search")
        .query(&[("q", place), ("format", "json"), ("limit", "1")])
        // Nominatim refuses requests without one
        .header(reqwest::header::USER_AGENT, "Rust-Geocoding")
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    let first = places.first()?;
    Some((first.lon.parse().ok()?, first.lat.parse().ok()?))
}

fn timezone_at(lon: f64, lat: f64) -> Option<chrono_tz::Tz> {
    lazy_static::lazy_static! {
        static ref FINDER: tzf_rs::DefaultFinder = tzf_rs::DefaultFinder::new();
    }
    FINDER.get_tz_name(lon, lat).parse().ok()
}

#[cached]
async fn parse_tz_from_location(location: String, country: String) -> Option<chrono_tz::Tz> {
    let point = match get_point(&format!("{location}, {country}")).await {
        Some(point) => point,
        None => get_point(&location).await?,
    };
    tokio::task::spawn_blocking(move || timezone_at(point.0, point.1))
        .await
        .ok()?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dto::pdga::player_scoring::PlayerStatus;

    #[test]
    fn coordinates_give_their_timezone() {
        for (lon, lat, tz) in [
            (18.07, 59.33, chrono_tz::Europe::Stockholm),
            (-97.74, 30.27, chrono_tz::America::Chicago),
            (24.94, 60.17, chrono_tz::Europe::Helsinki),
        ] {
            assert_eq!(timezone_at(lon, lat), Some(tz));
        }
    }

    #[tokio::test]
    async fn places_are_found_on_the_map() {
        let tz = parse_tz_from_location("Austin".into(), "United States".into()).await;
        assert_eq!(tz, Some(chrono_tz::America::Chicago));
    }

    #[tokio::test]
    async fn finished_rounds_are_kept_for_an_hour() {
        let divs = [Division::MPO, Division::FPO];
        let info = CompetitionInfo::from_web(78195, &divs).await.unwrap();
        let round = &info.rounds[0];
        let (key, now) = ((1, 1), Instant::now());
        let mut kept = FinishedRounds::default();
        kept.put(key, now, round, &divs);
        assert_eq!(kept.get(key, now + KEEP_ROUND / 2).as_ref(), Some(round));
        assert_eq!(kept.get(key, now + KEEP_ROUND), None);
        assert_eq!(kept.get((1, 2), now), None);

        // One player still on the course, or not out yet
        for status in [PlayerStatus::Started, PlayerStatus::Pending] {
            let mut playing = round.clone();
            playing.players[0].started = status;
            kept.put(key, now, &playing, &divs);
            assert_eq!(kept.get(key, now), None);
        }
        // A division that is missing
        let mut half = round.clone();
        half.players.retain(|p| p.division == Division::MPO);
        kept.put(key, now, &half, &divs);
        assert_eq!(kept.get(key, now), None);
        // Somebody who gave up does not matter
        let mut gave_up = round.clone();
        gave_up.players[0].started = PlayerStatus::DidNotFinish;
        kept.put(key, now, &gave_up, &divs);
        assert!(kept.get(key, now).is_some());
    }

    #[tokio::test]
    async fn test_parse_date() {
        let url = "https://www.pdga.com/apps/tournament/live-api/live_results_fetch_event.php?TournID=73836";

        let resp: CompetitionInfoResponse = reqwest::get(url).await.unwrap().json().await.unwrap();
        if let Some(range) = DateRange::new(
            &resp.data.start_date,
            &resp.data.end_date,
            resp.data.location,
            resp.data.country,
        )
        .await
        {
            dbg!(range);
        }
    }

    #[tokio::test]
    async fn test_competition_info() {
        let info = CompetitionInfo::from_web(77583, &[Division::MPO]).await;
        assert!(info.is_ok())
    }
}
