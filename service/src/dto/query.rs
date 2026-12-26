use chrono::{TimeZone, Utc};
use sea_orm::ActiveValue::Set;
use sea_orm::{ColumnTrait, EntityTrait, IntoActiveModel, NotSet, QueryFilter};
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::dto::pdga::player_scoring::PlayerStatus;
use crate::dto::pdga::{PlayerScore, RoundStatus};
use crate::holes::HoleCounts;

use super::*;

impl UserLogin {
    pub(super) fn active_user(&self) -> user::ActiveModel {
        user::ActiveModel {
            id: NotSet,
            name: Set(self.username.clone()),
            admin: Set(false),
            email: Set(Some(self.email.clone())),
            ..Default::default()
        }
    }
    pub(super) fn active_authentication(
        &self,
        hashed_password: String,
        user_id: i32,
    ) -> user_authentication::ActiveModel {
        user_authentication::ActiveModel {
            user_id: Set(user_id),
            hashed_password: Set(hashed_password),
        }
    }
}

impl UserScore {
    pub fn into_active_model(
        self,
        competition_id: i32,
    ) -> user_competition_score_in_fantasy_tournament::ActiveModel {
        user_competition_score_in_fantasy_tournament::ActiveModel {
            id: NotSet,
            user: Set(self.user),
            score: Set(self.score),
            fantasy_tournament_id: Set(self.fantasy_tournament_id as i32),
            competition_id: Set(competition_id),
            pdga_number: Set(self.pdga_num as i32),
            manual: Set(false),
            placement: Set(Some(self.placement as i32)),
            tied_with: Set(Some(self.tied_with as i32)),
            multiplier: Set(self.multiplier),
            bonus: Set(self.bonus),
        }
    }
}

impl CreateTournament {
    pub fn into_active_model(self, owner_id: i32) -> fantasy_tournament::ActiveModel {
        fantasy_tournament::ActiveModel {
            id: NotSet,
            name: Set(self.name),
            owner: Set(owner_id),
            max_picks_per_user: match self.max_picks_per_user {
                Some(v) => Set(v),
                None => NotSet,
            },
            bench_size: match self.amount_in_bench {
                Some(v) => Set(v),
                None => NotSet,
            },
            shared_slots: Set(self.shared_slots),
            ..Default::default()
        }
    }
}

impl CompetitionInfo {
    pub(crate) fn end_date(&self) -> chrono::NaiveDate {
        self.date_range.end_date()
    }

    pub(crate) async fn active_model(
        &self,
        db: &impl ConnectionTrait,
        level: Option<sea_orm_active_enums::CompetitionLevel>,
    ) -> Result<Option<competition::ActiveModel>, GenericError> {
        if let Ok(Some(model)) = competition::Entity::find_by_id(self.competition_id as i32)
            .one(db)
            .await
        {
            let status = model.status.clone();
            let mut model = model.into_active_model();

            Ok(
                if status != entity::sea_orm_active_enums::CompetitionStatus::from(self.status()) {
                    model.status = Set(self.status().into());
                    Some(model)
                } else {
                    None
                },
            )
        } else if let Some(level) = level {
            Ok(Some(competition::ActiveModel {
                id: Set(self.competition_id as i32),
                status: Set(self.status().into()),
                name: Set(self.name.clone()),
                rounds: Set(self.amount_of_rounds as i32),
                level: Set(level),
                ended_at: Set(self.status_to_finished()),
                start_date: Set(self.date_range.start_date()),
                end_date: Set(Some(self.end_date())),
            }))
        } else {
            Err(GenericError::UnknownError(
                "Somehow, called active model without level when model not in DB",
            ))
        }
    }

    fn status_to_finished(&self) -> Option<DateTimeWithTimeZone> {
        match self.status() {
            CompetitionStatus::Finished => {
                let tz = self.date_range.timezone();
                let now = Utc::now();
                let local_time = tz.from_utc_datetime(&now.naive_utc());
                /*let minute = local_time.minute();
                let rounded_time = if minute < 30 {
                    local_time.with_minute(30)?.with_second(0)?
                } else {
                    local_time.with_hour(local_time.hour() + 1)?.with_minute(0)?.with_second(0)?
                };*/

                Some(DateTimeWithTimeZone::from(local_time.fixed_offset()))
            }
            _ => None,
        }
    }

    pub(crate) fn fantasy_model(
        &self,
        fantasy_tournament_id: u32,
    ) -> competition_in_fantasy_tournament::ActiveModel {
        competition_in_fantasy_tournament::ActiveModel {
            id: NotSet,
            competition_id: Set(self.competition_id as i32),
            fantasy_tournament_id: Set(fantasy_tournament_id as i32),
            season_id: NotSet,
        }
    }

    pub async fn is_in_db(&self, db: &impl ConnectionTrait) -> Result<bool, GenericError> {
        competition::Entity::find_by_id(self.competition_id as i32)
            .one(db)
            .await
            .map(|x| x.is_some())
            .map_err(|_| GenericError::UnknownError("Internal db error"))
    }

    pub(super) fn get_all_player_active_models(&self) -> Vec<player::ActiveModel> {
        self.rounds
            .iter()
            .flat_map(|round| round.players.iter().map(|player| player.to_active_model()))
            .collect_vec()
    }

    pub(crate) fn get_all_player_divisions(
        &self,
        fantasy_tournament_id: i32,
    ) -> Vec<player_division_in_fantasy_tournament::ActiveModel> {
        self.rounds
            .iter()
            .flat_map(|round| {
                round
                    .players
                    .iter()
                    .map(|player| player.to_division_active_model(fantasy_tournament_id))
            })
            .collect_vec()
    }

    /*fn get_all_round_score_models(&self) -> Vec<entity::player_round_score::ActiveModel> {
        self.rounds
            .iter()
            .flat_map(|r| r.all_player_active_models(r.round_number as i32, self.competition_id as i32))
            .collect()
    }*/

    fn current_round(&self) -> usize {
        let highest = self
            .rounds
            .iter()
            .filter(|round| round.status() == RoundStatus::Finished)
            .count();
        match self.status() {
            CompetitionStatus::Finished => highest - 1,
            CompetitionStatus::Active(round) => round,
            CompetitionStatus::Pending => 0,
        }
    }

    pub(super) fn get_current_player_scores(&self) -> Result<Vec<&PlayerScore>, GenericError> {
        let current_round = self.current_round();

        let round = self
            .rounds
            .get(current_round)
            .ok_or(GenericError::NotFound("Unable to find current round"))?;
        if round.label == RoundLabel::Playoff {
            let mut round_to_return = self.rounds[current_round - 1]
                .players
                .iter()
                .dedup()
                .collect_vec();
            for player in &mut round_to_return {
                for replacing_player in round.players.iter() {
                    if replacing_player.pdga_number == player.pdga_number {
                        *player = replacing_player;
                    }
                }
            }
            Ok(round_to_return)
        } else {
            Ok(round.players.iter().dedup().collect_vec())
        }
    }

    /// Those who have played in any of the rounds, and those who may still start.
    fn taking_part(&self) -> HashSet<(i32, Division)> {
        let over = matches!(self.status(), CompetitionStatus::Finished);
        self.rounds
            .iter()
            .flat_map(|r| &r.players)
            .filter(|p| takes_part(&p.started, !p.holes.is_empty(), over))
            .map(|p| (p.pdga_number as i32, p.division))
            .collect()
    }

    /// What the holes of all rounds add up to, for each player.
    pub(crate) fn hole_counts(&self) -> HashMap<i32, HoleCounts> {
        let mut all: HashMap<i32, HoleCounts> = HashMap::new();
        for round in &self.rounds {
            for p in &round.players {
                if !p.holes.is_empty() {
                    all.entry(p.pdga_number as i32)
                        .or_default()
                        .add_round(&p.holes, p.started == PlayerStatus::Finished);
                }
            }
        }
        all
    }

    /// How many throws over par a player with a rating of 1000 needs for a round, by
    /// what the players did and their ratings, where 10 is one throw. The divisions
    /// can play different layouts.
    pub(crate) fn hardness(&self) -> HashMap<Division, f64> {
        let mut all: HashMap<Division, Vec<f64>> = HashMap::new();
        for p in self.rounds.iter().flat_map(|r| &r.players) {
            if let (PlayerStatus::Finished, Some(rating)) = (&p.started, p.rating) {
                let over = f64::from(p.round_to_par) + f64::from(rating - 1000) / 10.0;
                all.entry(p.division).or_default().push(over);
            }
        }
        all.retain(|_, rounds| rounds.len() >= MIN_ROUNDS);
        all.into_iter().map(|(d, rounds)| (d, median(rounds))).collect()
    }

    /// The placement, and how many share it. Only the division that somebody was
    /// picked in counts. With points for the holes, those who missed the cut keep
    /// what theirs gave.
    fn placements(&self, holes: bool) -> Result<HashMap<(i32, Division), (u32, u32)>, GenericError> {
        let mut played = HashMap::new();
        for p in self.get_current_player_scores()? {
            played
                .entry((p.pdga_number as i32, p.division))
                .or_insert((u32::from(p.placement), p.tied_with()));
        }
        if holes {
            for p in self.rounds.iter().flat_map(|r| &r.players) {
                if !p.holes.is_empty() {
                    played.entry((p.pdga_number as i32, p.division)).or_insert((0, 0));
                }
            }
        }
        Ok(played)
    }

    /// What each player gives in a tournament, without captains.
    pub(crate) async fn player_points(
        &self,
        db: &impl ConnectionTrait,
        fantasy_tournament_id: i32,
    ) -> Result<HashMap<(i32, Division), i32>, GenericError> {
        let rules = crate::rules::show(db, fantasy_tournament_id).await?;
        let scoring = crate::scoring::of_tournament(db, fantasy_tournament_id).await?;
        let level: CompetitionLevel = self.saved_level(db).await?;
        let (holes, hard) = (self.hole_counts(), self.hardness());
        Ok(self
            .placements(scoring.holes.is_some())?
            .into_iter()
            .map(|((player, division), (place, tied))| {
                let points = scoring.points(place, tied, &level, holes.get(&player), 100);
                let bonus = rules
                    .hard_course
                    .as_ref()
                    .map_or(0, |h| h.percent(hard.get(&division).copied().unwrap_or_default()));
                ((player, division), crate::scoring::with_bonus(points, bonus))
            })
            .collect())
    }

    /// Those in the first place of a division, and their score over or under par.
    pub(crate) fn winners(&self, division: Division) -> Option<(Vec<i32>, i32)> {
        let first: Vec<i32> = self
            .get_current_player_scores()
            .ok()?
            .into_iter()
            .filter(|p| p.division == division && p.placement == 1)
            .map(|p| p.pdga_number as i32)
            .collect();
        let one = *first.first()?;
        let score = self
            .rounds
            .iter()
            .filter(|r| r.label != RoundLabel::Playoff)
            .flat_map(|r| &r.players)
            .filter(|p| p.pdga_number as i32 == one && p.division == division)
            .map(|p| i32::from(p.round_to_par))
            .sum();
        Some((first, score))
    }

    async fn saved_level(&self, db: &impl ConnectionTrait) -> Result<CompetitionLevel, GenericError> {
        Ok(competition::Entity::find_by_id(self.competition_id as i32)
            .one(db)
            .await
            .map_err(|_| GenericError::UnknownError("Unable to find competition"))?
            .ok_or(GenericError::NotFound("Competition not found"))?
            .level
            .into())
    }

    /// What everyone's players have scored, also those on the bench.
    pub(super) async fn get_user_scores(
        &self,
        db: &impl ConnectionTrait,
        fantasy_tournament_id: u32,
    ) -> Result<Vec<UserScore>, GenericError> {
        let id = fantasy_tournament_id as i32;
        let tournament = crate::rules::find(db, id).await?;
        let rules = crate::rules::of(&tournament);
        let scoring = crate::scoring::of_tournament(db, id).await?;
        let level = self.saved_level(db).await?;
        let lineups = crate::lineup::lock(db, id, self.competition_id as i32, &rules).await?;
        let holes = self.hole_counts();
        let holder = crate::whole::holder(db, id).await?;
        let limits = crate::whole::limits(db, id).await?;

        let mut played = self.placements(scoring.holes.is_some())?;
        if limits.is_some() {
            // Whoever has played keeps the place after a missed cut, and those who
            // never start leave it to the next
            let taking_part = self.taking_part();
            played.retain(|who, _| taking_part.contains(who));
            for who in taking_part {
                played.entry(who).or_insert((0, 0));
            }
        }

        let mut groups: BTreeMap<(i32, Option<Division>), Vec<fantasy_pick::Model>> = BTreeMap::new();
        for pick in fantasy_pick::Entity::find()
            .filter(fantasy_pick::Column::FantasyTournamentId.eq(holder.id))
            .all(db)
            .await
            .map_err(|_| GenericError::UnknownError("Unable to read the picks"))?
        {
            let division = Division::from(pick.division.clone());
            if played.contains_key(&(pick.player, division)) {
                // Those who share slots are looked at together
                let group = (!holder.shared_slots).then_some(division);
                groups.entry((pick.user, group)).or_default().push(pick);
            }
        }

        let hard = self.hardness();
        let bonus = |division: Division| {
            rules
                .hard_course
                .as_ref()
                .map_or(0, |h| h.percent(hard.get(&division).copied().unwrap_or_default()))
        };
        let mut scores = Vec::new();
        for ((user, _), picks) in groups {
            let lineup = lineups.get(&user).copied().unwrap_or_default();
            let amount = picks.len() as i32;
            let mut points = HashMap::new();
            for pick in &picks {
                let division = pick.division.clone().into();
                let (placement, tied_with) = played[&(pick.player, division)];
                let multiplier = lineup.multiplier(pick.player, &rules);
                let score = scoring.points(placement, tied_with, &level, holes.get(&pick.player), multiplier);
                points.insert(pick.id, crate::scoring::with_bonus(score, bonus(division)));
            }
            let chosen = if rules.best_ball {
                let scored: Vec<_> = picks.iter().map(|p| (p, points[&p.id])).collect();
                let most = tournament.max_picks_per_user - tournament.bench_size;
                Some(crate::whole::best(&scored, limits.as_ref(), most))
            } else {
                limits.as_ref().map(|l| crate::whole::counting(&picks, l))
            };
            for pick in picks {
                let (placement, tied_with) = played[&(pick.player, pick.division.clone().into())];
                scores.push(UserScore {
                    user,
                    score: points[&pick.id],
                    competition_id: self.competition_id,
                    pdga_num: pick.player as u32,
                    fantasy_tournament_id,
                    placement,
                    tied_with,
                    multiplier: lineup.multiplier(pick.player, &rules),
                    bonus: bonus(pick.division.clone().into()),
                    counts: lineup.bench_counts()
                        || match &chosen {
                            Some(chosen) => chosen.contains(&pick.id),
                            None => crate::roster::counts(
                                pick.pick_number,
                                tournament.max_picks_per_user,
                                tournament.bench_size,
                                amount,
                            ),
                        },
                });
            }
        }
        Ok(scores)
    }

    pub fn status(&self) -> CompetitionStatus {
        // Add so that it has to be 6 in the morning, day after competition should end, to count as finished.
        if self.rounds.iter().all(|r| r.status() == RoundStatus::Finished)
            && self.date_range.competition_allowed_to_end()
        {
            CompetitionStatus::Finished
        } else if let Some(round) = self.rounds.iter().find(|r| r.status() == RoundStatus::Started) {
            CompetitionStatus::Active(round.round_number - 1)
        } else if let Some((round, _)) = self
            .rounds
            .iter()
            .enumerate()
            .filter(|(_, round)| round.status() == RoundStatus::Finished)
            .max_by(|(idx, _), (other, _)| idx.cmp(other))
        {
            CompetitionStatus::Active(round)
        } else {
            CompetitionStatus::Pending
        }
    }
}

/// Fewer say too little about the course.
const MIN_ROUNDS: usize = 5;

/// Going by one round. Giving up before the first hole is not to play.
fn takes_part(status: &PlayerStatus, has_holes: bool, over: bool) -> bool {
    match status {
        PlayerStatus::Started | PlayerStatus::Finished => true,
        PlayerStatus::Pending => has_holes || !over,
        PlayerStatus::DidNotFinish | PlayerStatus::DidNotStart => has_holes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_takes_part() {
        use PlayerStatus::*;
        for (status, holes, over, expected) in [
            (Pending, false, false, true),
            (Pending, false, true, false),
            (Started, false, false, true),
            (Finished, true, true, true),
            (DidNotFinish, true, true, true),
            (DidNotFinish, false, false, false),
            (DidNotStart, false, false, false),
        ] {
            assert_eq!(takes_part(&status, holes, over), expected, "{status:?}");
        }
    }

    #[tokio::test]
    async fn a_missed_cut_does_not_give_the_place_away() {
        let divs = [Division::MPO];
        let mut info = CompetitionInfo::from_web(78195, &divs).await.unwrap();
        let who = |i: &CompetitionInfo, n: usize| {
            let p = &i.rounds[0].players[n];
            (p.pdga_number as i32, p.division)
        };
        let (cut, absent) = (who(&info, 0), who(&info, 1));
        let last = info.rounds.len() - 1;
        info.rounds[last]
            .players
            .retain(|p| p.pdga_number as i32 != cut.0);
        for p in info.rounds.iter_mut().flat_map(|r| &mut r.players) {
            if p.pdga_number as i32 == absent.0 {
                p.holes.clear();
                p.started = PlayerStatus::DidNotStart;
            }
        }
        let current = info.get_current_player_scores().unwrap();
        assert!(!current.iter().any(|p| p.pdga_number as i32 == cut.0));
        let taking_part = info.taking_part();
        assert!(taking_part.contains(&cut) && !taking_part.contains(&absent));
    }
}

pub enum CompetitionStatus {
    Pending,
    Active(usize),
    Finished,
}

impl From<RoundStatus> for sea_orm_active_enums::CompetitionStatus {
    fn from(status: RoundStatus) -> Self {
        match status {
            RoundStatus::Pending => sea_orm_active_enums::CompetitionStatus::NotStarted,
            RoundStatus::Started => sea_orm_active_enums::CompetitionStatus::Running,
            RoundStatus::Finished => sea_orm_active_enums::CompetitionStatus::Finished,
        }
    }
}

impl From<CompetitionStatus> for sea_orm_active_enums::CompetitionStatus {
    fn from(status: CompetitionStatus) -> Self {
        match status {
            CompetitionStatus::Pending => sea_orm_active_enums::CompetitionStatus::NotStarted,
            CompetitionStatus::Active(_) => sea_orm_active_enums::CompetitionStatus::Running,
            CompetitionStatus::Finished => sea_orm_active_enums::CompetitionStatus::Finished,
        }
    }
}

impl PhantomCompetition {
    pub(crate) fn active_model(
        &self,
        level: sea_orm_active_enums::CompetitionLevel,
    ) -> phantom_competition::ActiveModel {
        phantom_competition::ActiveModel {
            id: NotSet,
            name: Set(self.name.clone()),
            date: Set(self.start_date),
            level: Set(level),
        }
    }
}

impl From<CompetitionLevel> for sea_orm_active_enums::CompetitionLevel {
    fn from(level: CompetitionLevel) -> Self {
        match level {
            CompetitionLevel::Major => sea_orm_active_enums::CompetitionLevel::Major,
            CompetitionLevel::Playoff => sea_orm_active_enums::CompetitionLevel::Playoff,
            CompetitionLevel::ElitePlus => sea_orm_active_enums::CompetitionLevel::ElitePlus,
            CompetitionLevel::Elite => sea_orm_active_enums::CompetitionLevel::Elite,
            CompetitionLevel::Jomez => sea_orm_active_enums::CompetitionLevel::Jomez,
            CompetitionLevel::ATier => sea_orm_active_enums::CompetitionLevel::ATier,
            CompetitionLevel::BTier => sea_orm_active_enums::CompetitionLevel::BTier,
            CompetitionLevel::CTier => sea_orm_active_enums::CompetitionLevel::CTier,
            CompetitionLevel::League => sea_orm_active_enums::CompetitionLevel::League,
        }
    }
}

/// Unlike the mean it is not moved by those who gave up, who PDGA gives 888 or 999
/// throws.
fn median(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    let half = all.len() / 2;
    match all.len() {
        0 => 0.0,
        n if n % 2 == 1 => all[half],
        _ => (all[half - 1] + all[half]) / 2.0,
    }
}

#[cfg(test)]
mod hardness_tests {
    use super::median;

    #[test]
    fn those_who_gave_up_do_not_count() {
        assert_eq!(median(vec![2.0, 830.0, 1.0]), 2.0);
        assert_eq!(median(vec![4.0, 1.0, 3.0, 930.0]), 3.5);
        assert_eq!(median(vec![]), 0.0);
    }
}
