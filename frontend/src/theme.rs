//! The looks to choose from. The login form in index.html gets the same colours
//! through CSS variables.

use egui::Color32;
use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Rust,
    Forest,
    Midnight,
    Daylight,
    Contrast,
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub page: Color32,
    pub card: Color32,
    line: Color32,
    field: Color32,
    pub text: Color32,
    muted: Color32,
    pub accent: Color32,
    /// Text on the accent colour
    on_accent: Color32,
    hover: Color32,
    /// What has been chosen, and the text on it
    chosen: Color32,
    on_chosen: Color32,
    error: Color32,
    /// Text that tells of more points
    up: Color32,
    // These are behind white text
    good: Color32,
    warn: Color32,
    info: Color32,
    bad: Color32,
}

const fn c(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Dark, warm and orange like the old app.
const RUST: Palette = Palette {
    page: c(26, 22, 17),
    card: c(38, 32, 26),
    line: c(64, 54, 42),
    field: c(20, 17, 13),
    text: c(236, 228, 216),
    muted: c(169, 156, 137),
    accent: c(255, 148, 0),
    on_accent: Color32::BLACK,
    hover: c(84, 70, 52),
    chosen: c(150, 88, 4),
    on_chosen: Color32::WHITE,
    error: c(255, 138, 128),
    up: c(126, 211, 138),
    good: c(60, 130, 76),
    warn: c(166, 92, 0),
    info: c(48, 98, 150),
    bad: c(160, 52, 46),
};

const FOREST: Palette = Palette {
    page: c(14, 26, 20),
    card: c(23, 40, 31),
    line: c(46, 71, 56),
    field: c(9, 18, 14),
    text: c(232, 238, 226),
    muted: c(155, 178, 161),
    accent: c(240, 190, 70),
    hover: c(60, 90, 72),
    chosen: c(122, 92, 14),
    up: c(140, 228, 160),
    info: c(36, 98, 128),
    ..RUST
};

const MIDNIGHT: Palette = Palette {
    page: c(14, 18, 30),
    card: c(24, 30, 48),
    line: c(48, 58, 88),
    field: c(9, 12, 22),
    text: c(228, 233, 245),
    muted: c(153, 165, 194),
    accent: c(96, 192, 255),
    hover: c(64, 78, 115),
    chosen: c(28, 92, 150),
    info: c(48, 84, 160),
    ..RUST
};

const DAYLIGHT: Palette = Palette {
    page: c(245, 241, 234),
    card: c(255, 255, 255),
    line: c(221, 212, 198),
    field: c(236, 230, 220),
    text: c(38, 32, 26),
    muted: c(106, 95, 79),
    accent: c(172, 78, 0),
    on_accent: Color32::WHITE,
    hover: c(205, 192, 173),
    chosen: c(172, 78, 0),
    error: c(178, 34, 28),
    up: c(22, 116, 48),
    ..RUST
};

const CONTRAST: Palette = Palette {
    page: c(0, 0, 0),
    card: c(20, 20, 20),
    line: c(82, 82, 82),
    field: c(0, 0, 0),
    text: c(255, 255, 255),
    muted: c(208, 208, 208),
    accent: c(255, 221, 0),
    hover: c(112, 112, 112),
    chosen: c(255, 221, 0),
    on_chosen: Color32::BLACK,
    error: c(255, 160, 152),
    up: c(128, 255, 150),
    good: c(0, 104, 40),
    warn: c(140, 72, 0),
    info: c(0, 80, 168),
    bad: c(168, 20, 20),
    ..RUST
};

impl Theme {
    pub const ALL: [Self; 5] = [
        Self::Rust,
        Self::Forest,
        Self::Midnight,
        Self::Daylight,
        Self::Contrast,
    ];

    /// What the server and the browser call it.
    pub fn id(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Forest => "forest",
            Self::Midnight => "midnight",
            Self::Daylight => "daylight",
            Self::Contrast => "contrast",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Rust => "Rusty chains",
            Self::Forest => "Forest",
            Self::Midnight => "Midnight",
            Self::Daylight => "Daylight",
            Self::Contrast => "High contrast",
        }
    }

    pub fn palette(self) -> &'static Palette {
        match self {
            Self::Rust => &RUST,
            Self::Forest => &FOREST,
            Self::Midnight => &MIDNIGHT,
            Self::Daylight => &DAYLIGHT,
            Self::Contrast => &CONTRAST,
        }
    }
}

thread_local! {
    static CURRENT: Cell<Theme> = const { Cell::new(Theme::Rust) };
}

pub fn current() -> Theme {
    CURRENT.get()
}

macro_rules! colours {
    ($($name:ident)*) => {
        $(pub fn $name() -> Color32 {
            current().palette().$name
        })*
    };
}
colours!(text accent on_accent muted card line error up good warn info bad);

/// The one that this browser used last, until it is known who is logged in.
pub fn start(ctx: &egui::Context) {
    apply(ctx, remembered().unwrap_or_default());
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

#[cfg(target_arch = "wasm32")]
fn remembered() -> Option<Theme> {
    let id: String = storage()?.get_item("theme").ok().flatten()?;
    Theme::from_id(&id)
}

#[cfg(not(target_arch = "wasm32"))]
fn remembered() -> Option<Theme> {
    None
}

#[cfg(target_arch = "wasm32")]
fn remember(theme: Theme, css: &str) {
    if let Some(storage) = storage() {
        // It may be full or forbidden, and then the account still remembers
        let _ = storage.set_item("theme", theme.id());
        let _ = storage.set_item("theme-css", css);
    }
    if let Some(root) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.document_element())
    {
        let _ = root.set_attribute("style", css);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn remember(_: Theme, _: &str) {}

/// The colours for index.html, which also reads them from the storage.
fn css(p: &Palette) -> String {
    let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    [
        ("page", p.page),
        ("card", p.card),
        ("line", p.line),
        ("field", p.field),
        ("text", p.text),
        ("muted", p.muted),
        ("accent", p.accent),
        ("on-accent", p.on_accent),
        ("error", p.error),
    ]
    .map(|(name, colour)| format!("--{name}:{}", hex(colour)))
    .join(";")
}

/// Changes to this one, here and in this browser's memory.
pub fn change(ctx: &egui::Context, theme: Theme) {
    if theme == current() {
        return;
    }
    apply(ctx, theme);
    remember(theme, &css(theme.palette()));
}

fn apply(ctx: &egui::Context, theme: Theme) {
    CURRENT.set(theme);
    let p = theme.palette();
    let mut v = if theme == Theme::Daylight {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    v.panel_fill = p.page;
    v.window_fill = p.card;
    v.window_stroke.color = p.line;
    v.faint_bg_color = p.card;
    v.extreme_bg_color = p.field;
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.chosen;
    v.selection.stroke.color = p.on_chosen;
    v.widgets.noninteractive.bg_stroke.color = p.line;
    v.widgets.noninteractive.fg_stroke.color = p.text;
    v.widgets.inactive.fg_stroke.color = p.text;
    v.widgets.inactive.weak_bg_fill = p.line;
    v.widgets.inactive.bg_fill = p.line;
    v.widgets.hovered.fg_stroke.color = p.text;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke.color = p.accent;
    // Also what has the keyboard focus, so it must not look like a chosen one.
    v.widgets.active.fg_stroke.color = p.text;
    v.widgets.active.weak_bg_fill = p.hover;
    v.widgets.open.fg_stroke.color = p.text;
    v.widgets.open.weak_bg_fill = p.hover;
    // One theme for egui: which one is chosen here, not by the system
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.all_styles_mut(|s| {
        use egui::{FontFamily::Proportional, FontId, TextStyle};
        s.text_styles
            .insert(TextStyle::Body, FontId::new(15.0, Proportional));
        s.text_styles
            .insert(TextStyle::Button, FontId::new(15.0, Proportional));
        s.text_styles
            .insert(TextStyle::Small, FontId::new(12.5, Proportional));
        s.text_styles
            .insert(TextStyle::Heading, FontId::new(21.0, Proportional));
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 7.0);
        // Big enough for a finger.
        s.spacing.interact_size.y = 34.0;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As WCAG counts it, from 1 to 21.
    fn contrast(a: Color32, b: Color32) -> f64 {
        let light = |c: Color32| {
            let part = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * part(c.r()) + 0.7152 * part(c.g()) + 0.0722 * part(c.b())
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn everything_can_be_read() {
        for theme in Theme::ALL {
            let p = theme.palette();
            for (what, text, behind) in [
                ("text", p.text, p.page),
                ("text on a card", p.text, p.card),
                ("text in a field", p.text, p.field),
                ("text on a button", p.text, p.line),
                ("muted", p.muted, p.card),
                ("muted on the page", p.muted, p.page),
                ("accent", p.accent, p.card),
                ("accent on the page", p.accent, p.page),
                ("on accent", p.on_accent, p.accent),
                ("chosen", p.on_chosen, p.chosen),
                ("error", p.error, p.card),
                ("up", p.up, p.card),
                ("good", Color32::WHITE, p.good),
                ("warn", Color32::WHITE, p.warn),
                ("info", Color32::WHITE, p.info),
                ("bad", Color32::WHITE, p.bad),
            ] {
                let c = contrast(text, behind);
                assert!(c >= 4.5, "{theme:?}: {what} has only {c:.1}");
            }
        }
    }

    #[test]
    fn names() {
        for t in Theme::ALL {
            assert_eq!(Theme::from_id(t.id()), Some(t));
        }
        assert_eq!(Theme::from_id("pink"), None);
        assert!(css(&RUST).starts_with("--page:#1a1611;--card:#26201a;"));
    }
}
