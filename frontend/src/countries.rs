//! Countries and parts of the world, for competitions and players.

use egui::Ui;
use std::collections::BTreeMap;

/// Countries as PDGA spells them. A country missing here can still be chosen
/// by itself.
const GROUPS: [(&str, &[&str]); 7] = [
    (
        "Nordic countries",
        &[
            "Aland Islands",
            "Denmark",
            "Faroe Islands",
            "Finland",
            "Greenland",
            "Iceland",
            "Norway",
            "Sweden",
        ],
    ),
    (
        "Europe",
        &[
            "Aland Islands",
            "Andorra",
            "Austria",
            "Belgium",
            "Bosnia and Herzegovina",
            "Bulgaria",
            "Croatia",
            "Cyprus",
            "Czech Republic",
            "Denmark",
            "Estonia",
            "Faroe Islands",
            "Finland",
            "France",
            "Germany",
            "Greece",
            "Greenland",
            "Hungary",
            "Iceland",
            "Ireland",
            "Italy",
            "Latvia",
            "Liechtenstein",
            "Lithuania",
            "Luxembourg",
            "Malta",
            "Monaco",
            "Montenegro",
            "Netherlands",
            "North Macedonia",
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
            "Chile",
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
            "Hong Kong",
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
pub enum Area {
    #[default]
    Anywhere,
    /// An index in GROUPS.
    Group(usize),
    Country(String),
}

impl Area {
    pub fn label(&self) -> &str {
        match self {
            Self::Anywhere => "Anywhere",
            Self::Group(i) => GROUPS[*i].0,
            Self::Country(c) => c,
        }
    }

    pub fn has(&self, country: &str) -> bool {
        match self {
            Self::Anywhere => true,
            Self::Group(i) => GROUPS[*i].1.contains(&country),
            Self::Country(c) => c == country,
        }
    }

    /// `countries` are those of what is listed, None where it is not known.
    pub fn choices<'a>(&mut self, ui: &mut Ui, countries: impl Iterator<Item = Option<&'a str>>) {
        let countries: Vec<_> = countries.collect();
        let known = || countries.iter().copied().flatten();
        ui.selectable_value(self, Area::Anywhere, format!("Anywhere ({})", countries.len()));
        for (i, (name, _)) in GROUPS.iter().enumerate() {
            let group = Area::Group(i);
            let count = known().filter(|c| group.has(c)).count();
            if count > 0 {
                ui.selectable_value(self, group, format!("{name} ({count})"));
            }
        }
        ui.separator();
        for (country, count) in counted(known()) {
            let one = Area::Country(country.to_owned());
            ui.selectable_value(self, one, format!("{country} ({count})"));
        }
    }
}

/// PDGA has codes for where players are from, and names for where events are.
const CODES: [(&str, &str); 91] = [
    ("AD", "Andorra"),
    ("AE", "United Arab Emirates"),
    ("AM", "Armenia"),
    ("AR", "Argentina"),
    ("AT", "Austria"),
    ("AU", "Australia"),
    ("AX", "Aland Islands"),
    ("BA", "Bosnia and Herzegovina"),
    ("BE", "Belgium"),
    ("BG", "Bulgaria"),
    ("BR", "Brazil"),
    ("BS", "Bahamas"),
    ("BZ", "Belize"),
    ("CA", "Canada"),
    ("CH", "Switzerland"),
    ("CL", "Chile"),
    ("CN", "China"),
    ("CO", "Colombia"),
    ("CR", "Costa Rica"),
    ("CY", "Cyprus"),
    ("CZ", "Czech Republic"),
    ("DE", "Germany"),
    ("DK", "Denmark"),
    ("DO", "Dominican Republic"),
    ("EE", "Estonia"),
    ("EG", "Egypt"),
    ("ES", "Spain"),
    ("ET", "Ethiopia"),
    ("FI", "Finland"),
    ("FO", "Faroe Islands"),
    ("FR", "France"),
    ("GB", "United Kingdom"),
    ("GE", "Georgia"),
    ("GH", "Ghana"),
    ("GL", "Greenland"),
    ("GR", "Greece"),
    ("GT", "Guatemala"),
    ("HK", "Hong Kong"),
    ("HR", "Croatia"),
    ("HU", "Hungary"),
    ("IE", "Ireland"),
    ("IL", "Israel"),
    ("IN", "India"),
    ("IS", "Iceland"),
    ("IT", "Italy"),
    ("JP", "Japan"),
    ("KE", "Kenya"),
    ("KH", "Cambodia"),
    ("KR", "South Korea"),
    ("LI", "Liechtenstein"),
    ("LT", "Lithuania"),
    ("LU", "Luxembourg"),
    ("LV", "Latvia"),
    ("MC", "Monaco"),
    ("ME", "Montenegro"),
    ("MK", "North Macedonia"),
    ("MN", "Mongolia"),
    ("MT", "Malta"),
    ("MU", "Mauritius"),
    ("MX", "Mexico"),
    ("MY", "Malaysia"),
    ("NI", "Nicaragua"),
    ("NL", "Netherlands"),
    ("NO", "Norway"),
    ("NZ", "New Zealand"),
    ("PA", "Panama"),
    ("PH", "Philippines"),
    ("PL", "Poland"),
    ("PR", "Puerto Rico"),
    ("PT", "Portugal"),
    ("PY", "Paraguay"),
    ("RO", "Romania"),
    ("RS", "Serbia"),
    ("RU", "Russia"),
    ("RW", "Rwanda"),
    ("SE", "Sweden"),
    ("SG", "Singapore"),
    ("SI", "Slovenia"),
    ("SK", "Slovakia"),
    ("TH", "Thailand"),
    ("TR", "Turkey"),
    ("TW", "Chinese Taipei"),
    ("TZ", "Tanzania"),
    ("UA", "Ukraine"),
    ("UG", "Uganda"),
    ("US", "United States"),
    ("UY", "Uruguay"),
    ("VE", "Venezuela"),
    ("VN", "Vietnam"),
    ("ZA", "South Africa"),
    ("ZM", "Zambia"),
];

/// The code itself for a country that is not in the list.
pub fn named(code: &str) -> &str {
    CODES
        .iter()
        .find(|(c, _)| *c == code)
        .map_or(code, |(_, name)| name)
}

pub fn counted<T: Ord>(items: impl Iterator<Item = T>) -> BTreeMap<T, usize> {
    let mut counts = BTreeMap::new();
    for item in items {
        *counts.entry(item).or_default() += 1;
    }
    counts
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

    /// So that everyone is found in a part of the world.
    #[test]
    fn codes() {
        assert_eq!((named("SE"), named("XX")), ("Sweden", "XX"));
        for (code, name) in CODES {
            assert_eq!(code.len(), 2);
            let somewhere = GROUPS.iter().any(|g| g.1.contains(&name));
            assert!(somewhere || ["AE", "GE", "TR"].contains(&code), "{name}");
        }
        for name in GROUPS.iter().flat_map(|g| g.1) {
            assert!(CODES.iter().any(|(_, n)| n == name), "{name}");
        }
    }
}
