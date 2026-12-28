//! Which page is shown, kept in the address (`#/tournament/1`) so that links,
//! reloading and the browser's back button work.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Tournaments,
    Tournament(i32),
    /// What the places are worth in a tournament.
    Points(i32),
    Draft(i32),
    Picks {
        tournament: i32,
        user: i32,
    },
    Scores {
        tournament: i32,
        competition: i32,
    },
    /// The results hole by hole.
    Board {
        tournament: i32,
        competition: i32,
    },
    /// Captains, jokers, bids and trades.
    Rules(i32),
    Season(i32),
    Bids(i32),
    Trades(i32),
    Chat(i32),
    /// With its sub-tournaments.
    Total(i32),
    /// How the points have grown.
    Charts(i32),
    Sides(i32),
    Matches(i32),
    Guillotine(i32),
    Computers(i32),
    /// A draft against the computer.
    Practice(i32),
    Report {
        tournament: i32,
        competition: i32,
    },
    /// A disc golfer.
    Player {
        tournament: i32,
        player: i32,
    },
    /// The bulletin board.
    Forum,
    ForumPost(i32),
    Account,
    Notifications,
    Admin,
    AdminTournament(i32),
}

/// The secret in the link of a "forgot your password" mail.
pub fn reset_token(hash: &str) -> Option<&str> {
    hash.strip_prefix("#/reset/").filter(|t| !t.is_empty())
}

/// The secret in the link of an invitation that was mailed.
pub fn invite_token(hash: &str) -> Option<&str> {
    hash.strip_prefix("#/invite/").filter(|t| !t.is_empty())
}

impl Route {
    pub fn parse(hash: &str) -> Self {
        let parts: Vec<&str> = hash
            .trim_start_matches('#')
            .split('/')
            .filter(|p| !p.is_empty())
            .collect();
        let id = |s: &str| s.parse::<i32>().ok();
        match parts[..] {
            ["tournament", t] => id(t).map(Self::Tournament),
            ["tournament", t, "draft"] => id(t).map(Self::Draft),
            ["tournament", t, "points"] => id(t).map(Self::Points),
            ["tournament", t, "rules"] => id(t).map(Self::Rules),
            ["tournament", t, "season"] => id(t).map(Self::Season),
            ["tournament", t, "bids"] => id(t).map(Self::Bids),
            ["tournament", t, "trades"] => id(t).map(Self::Trades),
            ["tournament", t, "chat"] => id(t).map(Self::Chat),
            ["tournament", t, "total"] => id(t).map(Self::Total),
            ["tournament", t, "charts"] => id(t).map(Self::Charts),
            ["tournament", t, "sides"] => id(t).map(Self::Sides),
            ["tournament", t, "matches"] => id(t).map(Self::Matches),
            ["tournament", t, "guillotine"] => id(t).map(Self::Guillotine),
            ["tournament", t, "computers"] => id(t).map(Self::Computers),
            ["tournament", t, "practice"] => id(t).map(Self::Practice),
            ["tournament", t, "report", c] => {
                id(t).zip(id(c)).map(|(tournament, competition)| Self::Report {
                    tournament,
                    competition,
                })
            }
            ["tournament", t, "player", p] => id(t)
                .zip(id(p))
                .map(|(tournament, player)| Self::Player { tournament, player }),
            ["tournament", t, "user", u, "picks"] => id(t)
                .zip(id(u))
                .map(|(tournament, user)| Self::Picks { tournament, user }),
            ["tournament", t, "competition", c] => {
                id(t).zip(id(c)).map(|(tournament, competition)| Self::Scores {
                    tournament,
                    competition,
                })
            }
            ["tournament", t, "competition", c, "holes"] => {
                id(t).zip(id(c)).map(|(tournament, competition)| Self::Board {
                    tournament,
                    competition,
                })
            }
            ["board"] => Some(Self::Forum),
            ["board", p] => id(p).map(Self::ForumPost),
            ["account"] => Some(Self::Account),
            ["notifications"] => Some(Self::Notifications),
            ["admin"] => Some(Self::Admin),
            ["admin", "tournament", t] => id(t).map(Self::AdminTournament),
            _ => None,
        }
        .unwrap_or_default()
    }

    pub fn hash(self) -> String {
        match self {
            Self::Tournaments => "#/tournaments".into(),
            Self::Tournament(t) => format!("#/tournament/{t}"),
            Self::Draft(t) => format!("#/tournament/{t}/draft"),
            Self::Points(t) => format!("#/tournament/{t}/points"),
            Self::Rules(t) => format!("#/tournament/{t}/rules"),
            Self::Season(t) => format!("#/tournament/{t}/season"),
            Self::Bids(t) => format!("#/tournament/{t}/bids"),
            Self::Trades(t) => format!("#/tournament/{t}/trades"),
            Self::Chat(t) => format!("#/tournament/{t}/chat"),
            Self::Total(t) => format!("#/tournament/{t}/total"),
            Self::Charts(t) => format!("#/tournament/{t}/charts"),
            Self::Sides(t) => format!("#/tournament/{t}/sides"),
            Self::Matches(t) => format!("#/tournament/{t}/matches"),
            Self::Guillotine(t) => format!("#/tournament/{t}/guillotine"),
            Self::Computers(t) => format!("#/tournament/{t}/computers"),
            Self::Practice(t) => format!("#/tournament/{t}/practice"),
            Self::Report {
                tournament,
                competition,
            } => format!("#/tournament/{tournament}/report/{competition}"),
            Self::Player { tournament, player } => format!("#/tournament/{tournament}/player/{player}"),
            Self::Picks { tournament, user } => format!("#/tournament/{tournament}/user/{user}/picks"),
            Self::Scores {
                tournament,
                competition,
            } => {
                format!("#/tournament/{tournament}/competition/{competition}")
            }
            Self::Board {
                tournament,
                competition,
            } => {
                format!("#/tournament/{tournament}/competition/{competition}/holes")
            }
            Self::Forum => "#/board".into(),
            Self::ForumPost(p) => format!("#/board/{p}"),
            Self::Account => "#/account".into(),
            Self::Notifications => "#/notifications".into(),
            Self::Admin => "#/admin".into(),
            Self::AdminTournament(t) => format!("#/admin/tournament/{t}"),
        }
    }

    /// Whether the page belongs to a tournament, as its participants see it.
    pub fn in_tournament(self) -> bool {
        !matches!(
            self,
            Self::Tournaments
                | Self::Forum
                | Self::ForumPost(_)
                | Self::Account
                | Self::Notifications
                | Self::Admin
                | Self::AdminTournament(_)
        )
    }

    /// The page the back arrow leads to.
    pub fn parent(self) -> Option<Self> {
        match self {
            Self::Tournaments => None,
            Self::Tournament(_) | Self::Forum | Self::Account | Self::Notifications | Self::Admin => {
                Some(Self::Tournaments)
            }
            Self::ForumPost(_) => Some(Self::Forum),
            Self::AdminTournament(_) => Some(Self::Admin),
            Self::Practice(tournament) => Some(Self::Draft(tournament)),
            Self::Board {
                tournament,
                competition,
            } => Some(Self::Scores {
                tournament,
                competition,
            }),
            Self::Draft(tournament)
            | Self::Points(tournament)
            | Self::Rules(tournament)
            | Self::Season(tournament)
            | Self::Bids(tournament)
            | Self::Trades(tournament)
            | Self::Chat(tournament)
            | Self::Total(tournament)
            | Self::Charts(tournament)
            | Self::Sides(tournament)
            | Self::Matches(tournament)
            | Self::Guillotine(tournament)
            | Self::Computers(tournament)
            | Self::Report { tournament, .. }
            | Self::Player { tournament, .. }
            | Self::Picks { tournament, .. }
            | Self::Scores { tournament, .. } => Some(Self::Tournament(tournament)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{reset_token, Route};

    #[test]
    fn reset_links() {
        assert_eq!(reset_token("#/reset/aB3"), Some("aB3"));
        assert_eq!(reset_token("#/reset/"), None);
        assert_eq!(reset_token("#/admin"), None);
    }

    #[test]
    fn round_trips() {
        for r in [
            Route::Tournaments,
            Route::Tournament(3),
            Route::Points(3),
            Route::Picks {
                tournament: 3,
                user: 9,
            },
            Route::Scores {
                tournament: 3,
                competition: 78195,
            },
            Route::Board {
                tournament: 3,
                competition: 78195,
            },
            Route::Account,
            Route::Notifications,
            Route::Forum,
            Route::ForumPost(3),
            Route::Draft(3),
            Route::Rules(3),
            Route::Season(3),
            Route::Bids(3),
            Route::Trades(3),
            Route::Chat(3),
            Route::Total(3),
            Route::Charts(3),
            Route::Sides(3),
            Route::Matches(3),
            Route::Guillotine(3),
            Route::Computers(3),
            Route::Practice(3),
            Route::Report {
                tournament: 3,
                competition: 78195,
            },
            Route::Player {
                tournament: 3,
                player: 75412,
            },
            Route::Admin,
            Route::AdminTournament(3),
        ] {
            assert_eq!(Route::parse(&r.hash()), r);
        }
        for bad in ["", "#/", "#/tournament/x", "#/nope/1", "#/tournament/1/user/2"] {
            assert_eq!(Route::parse(bad), Route::Tournaments, "{bad}");
        }
    }
}
