//! Which page is shown, kept in the address (`#/tournament/1`) so that links,
//! reloading and the browser's back button work.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Tournaments,
    Tournament(i32),
    Picks {
        tournament: i32,
        user: i32,
    },
    Scores {
        tournament: i32,
        competition: i32,
    },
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
            ["tournament", t, "user", u, "picks"] => id(t)
                .zip(id(u))
                .map(|(tournament, user)| Self::Picks { tournament, user }),
            ["tournament", t, "competition", c] => {
                id(t).zip(id(c)).map(|(tournament, competition)| Self::Scores {
                    tournament,
                    competition,
                })
            }
            _ => None,
        }
        .unwrap_or_default()
    }

    pub fn hash(self) -> String {
        match self {
            Self::Tournaments => "#/tournaments".into(),
            Self::Tournament(t) => format!("#/tournament/{t}"),
            Self::Picks { tournament, user } => format!("#/tournament/{tournament}/user/{user}/picks"),
            Self::Scores {
                tournament,
                competition,
            } => {
                format!("#/tournament/{tournament}/competition/{competition}")
            }
        }
    }

    /// The page the back arrow leads to.
    pub fn parent(self) -> Option<Self> {
        match self {
            Self::Tournaments => None,
            Self::Tournament(_) => Some(Self::Tournaments),
            Self::Picks { tournament, .. } | Self::Scores { tournament, .. } => {
                Some(Self::Tournament(tournament))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Route;

    #[test]
    fn round_trips() {
        for r in [
            Route::Tournaments,
            Route::Tournament(3),
            Route::Picks {
                tournament: 3,
                user: 9,
            },
            Route::Scores {
                tournament: 3,
                competition: 78195,
            },
        ] {
            assert_eq!(Route::parse(&r.hash()), r);
        }
        for bad in ["", "#/", "#/tournament/x", "#/nope/1", "#/tournament/1/user/2"] {
            assert_eq!(Route::parse(bad), Route::Tournaments, "{bad}");
        }
    }
}
