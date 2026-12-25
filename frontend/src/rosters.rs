//! Everyone's players in a tournament, for bids and trades.

use crate::api::Load;
use crate::types::{Participant, Pick, Picks};
use crate::widgets::Cx;

pub struct Rosters {
    tournament: i32,
    participants: Load<Vec<Participant>>,
    rosters: Vec<(i32, Load<Picks>)>,
}

impl Rosters {
    pub fn new(cx: &Cx, tournament: i32) -> Self {
        let path = format!("/fantasy-tournament/{tournament}/users");
        Self {
            tournament,
            participants: Load::new(cx.api.get(&path)),
            rosters: Vec::new(),
        }
    }

    pub fn reload(&mut self, cx: &Cx) {
        for (user, load) in &mut self.rosters {
            load.update(cx.api.get(&path(self.tournament, *user)));
        }
    }

    pub fn poll(&mut self, cx: &Cx) {
        if self.participants.poll(cx.api) {
            let all = self.participants.ok().into_iter().flatten();
            self.rosters = all
                .map(|p| {
                    let path = path(self.tournament, p.user.id);
                    (p.user.id, Load::new(cx.api.get(&path)))
                })
                .collect();
        }
        for (_, load) in &mut self.rosters {
            load.poll(cx.api);
        }
    }

    pub fn error(&self) -> Option<&str> {
        let first = self.participants.get().and_then(|p| p.as_ref().err());
        let mut others = self.rosters.iter().filter_map(|(_, l)| l.get()?.as_ref().err());
        first.or_else(|| others.next()).map(String::as_str)
    }

    /// Whether everything is known.
    pub fn ready(&self) -> bool {
        self.participants.ok().is_some() && self.rosters.iter().all(|(_, l)| l.ok().is_some())
    }

    /// (id, name)
    pub fn users(&self) -> Vec<(i32, String)> {
        let all = self.participants.ok().into_iter().flatten();
        all.map(|p| (p.user.id, p.user.username.clone())).collect()
    }

    pub fn of(&self, user: i32) -> &[Pick] {
        self.rosters
            .iter()
            .find(|(u, _)| *u == user)
            .and_then(|(_, l)| l.ok())
            .map_or(&[], |p| &p.picks)
    }

    pub fn is_taken(&self, player: i32) -> bool {
        self.rosters
            .iter()
            .filter_map(|(_, l)| l.ok())
            .any(|p| p.picks.iter().any(|p| p.pdga_number == player))
    }
}

pub fn path(tournament: i32, user: i32) -> String {
    format!("/fantasy-tournament/{tournament}/user/{user}/roster")
}

pub fn name(pick: &Pick) -> String {
    pick.name
        .clone()
        .unwrap_or_else(|| format!("PDGA #{}", pick.pdga_number))
}
