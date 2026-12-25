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
            ["tournament", t, "user", u, "picks"] => id(t)
                .zip(id(u))
                .map(|(tournament, user)| Self::Picks { tournament, user }),
            ["tournament", t, "competition", c] => {
                id(t).zip(id(c)).map(|(tournament, competition)| Self::Scores {
                    tournament,
                    competition,
                })
            }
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
            Self::Picks { tournament, user } => format!("#/tournament/{tournament}/user/{user}/picks"),
            Self::Scores {
                tournament,
                competition,
            } => {
                format!("#/tournament/{tournament}/competition/{competition}")
            }
            Self::Account => "#/account".into(),
            Self::Notifications => "#/notifications".into(),
            Self::Admin => "#/admin".into(),
            Self::AdminTournament(t) => format!("#/admin/tournament/{t}"),
        }
    }

    /// Whether the page belongs to a tournament, as its participants see it.
    pub fn in_tournament(self) -> bool {
        matches!(
            self,
            Self::Tournament(_) | Self::Points(_) | Self::Draft(_) | Self::Picks { .. } | Self::Scores { .. }
        )
    }

    /// The page the back arrow leads to.
    pub fn parent(self) -> Option<Self> {
        match self {
            Self::Tournaments => None,
            Self::Tournament(_) | Self::Account | Self::Notifications | Self::Admin => {
                Some(Self::Tournaments)
            }
            Self::AdminTournament(_) => Some(Self::Admin),
            Self::Draft(tournament)
            | Self::Points(tournament)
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
            Route::Account,
            Route::Notifications,
            Route::Draft(3),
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
