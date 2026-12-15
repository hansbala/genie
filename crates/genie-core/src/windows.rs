//! Window management: snap the front window to halves, quarters, thirds and so on, with
//! Rectangle's default shortcuts. This module is the geometry; the app moves the window.
//!
//! Rects are in screen points with the origin at the top left of the main display (the
//! coordinate space macOS's Accessibility API uses), `y` growing downwards.

use crate::{Action, Fuzzy, Icon, Item, Query, Tier};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    fn round(self) -> Self {
        Self::new(self.x.round(), self.y.round(), self.w.round(), self.h.round())
    }
}

macro_rules! commands {
    ($($variant:ident: $key:literal, $title:literal, $hotkey:literal, [$($alias:literal),*];)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum WindowCommand { $($variant),* }

        impl WindowCommand {
            pub const ALL: &[WindowCommand] = &[$(WindowCommand::$variant),*];

            /// Name in `windows.hotkeys` in init.lua.
            pub fn key(self) -> &'static str { match self { $(Self::$variant => $key),* } }

            pub fn title(self) -> &'static str { match self { $(Self::$variant => $title),* } }

            /// Rectangle's default shortcut ("" for none).
            pub fn default_hotkey(self) -> &'static str { match self { $(Self::$variant => $hotkey),* } }

            fn aliases(self) -> &'static [&'static str] { match self { $(Self::$variant => &[$($alias),*]),* } }

            pub fn from_key(key: &str) -> Option<Self> {
                match key { $($key => Some(Self::$variant),)* _ => None }
            }
        }
    };
}

commands! {
    LeftHalf: "left_half", "Left Half", "ctrl+alt+left", ["snap left"];
    RightHalf: "right_half", "Right Half", "ctrl+alt+right", ["snap right"];
    TopHalf: "top_half", "Top Half", "ctrl+alt+up", [];
    BottomHalf: "bottom_half", "Bottom Half", "ctrl+alt+down", [];
    TopLeft: "top_left", "Top Left Quarter", "ctrl+alt+u", [];
    TopRight: "top_right", "Top Right Quarter", "ctrl+alt+i", [];
    BottomLeft: "bottom_left", "Bottom Left Quarter", "ctrl+alt+j", [];
    BottomRight: "bottom_right", "Bottom Right Quarter", "ctrl+alt+k", [];
    FirstThird: "first_third", "First Third", "ctrl+alt+d", ["left third"];
    CenterThird: "center_third", "Center Third", "ctrl+alt+f", ["middle third"];
    LastThird: "last_third", "Last Third", "ctrl+alt+g", ["right third"];
    FirstTwoThirds: "first_two_thirds", "First Two Thirds", "ctrl+alt+e", ["left two thirds"];
    LastTwoThirds: "last_two_thirds", "Last Two Thirds", "ctrl+alt+t", ["right two thirds"];
    Maximize: "maximize", "Maximize", "ctrl+alt+enter", ["full screen", "fill"];
    AlmostMaximize: "almost_maximize", "Almost Maximize", "", [];
    MaximizeHeight: "maximize_height", "Maximize Height", "ctrl+alt+shift+up", [];
    Smaller: "smaller", "Make Smaller", "ctrl+alt+minus", ["shrink"];
    Larger: "larger", "Make Larger", "ctrl+alt+equal", ["grow"];
    Center: "center", "Center", "ctrl+alt+c", ["center window"];
    Restore: "restore", "Restore", "ctrl+alt+backspace", ["undo window"];
    NextDisplay: "next_display", "Next Display", "ctrl+alt+cmd+right", ["move to next screen"];
    PreviousDisplay: "previous_display", "Previous Display", "ctrl+alt+cmd+left", ["move to previous screen"];
}

/// How much Make Smaller / Make Larger change each side, in points.
const STEP: f64 = 30.0;

/// Sizes a half command steps through when repeated, as Rectangle's default "cycle sizes".
pub const CYCLE: [f64; 3] = [1.0 / 2.0, 2.0 / 3.0, 1.0 / 3.0];

impl WindowCommand {
    /// Where `window` goes on `screen` (its visible frame: no menu bar or Dock), with `gap`
    /// points between windows and screen edges. `None` for commands that don't place by
    /// geometry alone (Restore, and the display moves, which need the other screen).
    pub fn target(self, window: Rect, screen: Rect, gap: f64) -> Option<Rect> {
        let s = screen;
        let (w2, h2) = (s.w / 2.0, s.h / 2.0);
        let (w3, h_full) = (s.w / 3.0, s.h);
        let part = |x: f64, y: f64, w: f64, h: f64| Some(with_gap(Rect::new(s.x + x, s.y + y, w, h), s, gap));
        match self {
            Self::LeftHalf => part(0.0, 0.0, w2, h_full),
            Self::RightHalf => part(w2, 0.0, w2, h_full),
            Self::TopHalf => part(0.0, 0.0, s.w, h2),
            Self::BottomHalf => part(0.0, h2, s.w, h2),
            Self::TopLeft => part(0.0, 0.0, w2, h2),
            Self::TopRight => part(w2, 0.0, w2, h2),
            Self::BottomLeft => part(0.0, h2, w2, h2),
            Self::BottomRight => part(w2, h2, w2, h2),
            Self::FirstThird => part(0.0, 0.0, w3, h_full),
            Self::CenterThird => part(w3, 0.0, w3, h_full),
            Self::LastThird => part(2.0 * w3, 0.0, w3, h_full),
            Self::FirstTwoThirds => part(0.0, 0.0, 2.0 * w3, h_full),
            Self::LastTwoThirds => part(w3, 0.0, 2.0 * w3, h_full),
            Self::Maximize => part(0.0, 0.0, s.w, h_full),
            Self::AlmostMaximize => {
                let (w, h) = (s.w * 0.9, s.h * 0.9);
                Some(Rect::new(s.x + (s.w - w) / 2.0, s.y + (s.h - h) / 2.0, w, h).round())
            }
            Self::MaximizeHeight => Some(Rect::new(window.x, s.y + gap, window.w, s.h - 2.0 * gap).round()),
            Self::Smaller => Some(clamp(resize(window, -STEP), s)),
            Self::Larger => Some(clamp(resize(window, STEP), s)),
            Self::Center => Some(clamp(Rect::new(s.x + (s.w - window.w) / 2.0, s.y + (s.h - window.h) / 2.0, window.w, window.h), s)),
            Self::Restore | Self::NextDisplay | Self::PreviousDisplay => None,
        }
    }

    /// Whether repeating this command cycles its size (½ → ⅔ → ⅓).
    pub fn cycles(self) -> bool {
        matches!(self, Self::LeftHalf | Self::RightHalf | Self::TopHalf | Self::BottomHalf)
    }

    /// The half commands at their `step`th size in [`CYCLE`] (step 0 is the plain half).
    pub fn target_cycled(self, window: Rect, screen: Rect, gap: f64, step: usize) -> Option<Rect> {
        let f = CYCLE[step % CYCLE.len()];
        let s = screen;
        let part = |x: f64, y: f64, w: f64, h: f64| Some(with_gap(Rect::new(s.x + x, s.y + y, w, h), s, gap));
        match self {
            Self::LeftHalf => part(0.0, 0.0, s.w * f, s.h),
            Self::RightHalf => part(s.w * (1.0 - f), 0.0, s.w * f, s.h),
            Self::TopHalf => part(0.0, 0.0, s.w, s.h * f),
            Self::BottomHalf => part(0.0, s.h * (1.0 - f), s.w, s.h * f),
            other => other.target(window, screen, gap),
        }
    }

    /// `window` moved from screen `from` to screen `to`, keeping its place and size relative to
    /// the screen (shrunk to fit if `to` is smaller).
    pub fn move_between(window: Rect, from: Rect, to: Rect) -> Rect {
        let fx = if from.w > 0.0 { (window.x - from.x) / from.w } else { 0.0 };
        let fy = if from.h > 0.0 { (window.y - from.y) / from.h } else { 0.0 };
        let w = window.w.min(to.w);
        let h = window.h.min(to.h);
        clamp(Rect::new(to.x + fx * to.w, to.y + fy * to.h, w, h), to)
    }

    pub fn item(self) -> Item {
        Item {
            id: format!("window:{}", self.key()),
            title: self.title().into(),
            subtitle: String::new(),
            section: "Window".into(),
            icon: Icon::Symbol("window"),
            action: Action::Window(self),
            tier: Tier::Match,
            score: 0,
        }
    }
}

/// Inset `r` by `gap` on edges that touch the screen and half of it between windows, so two
/// halves side by side have one `gap` between them.
fn with_gap(r: Rect, screen: Rect, gap: f64) -> Rect {
    if gap <= 0.0 {
        return r.round();
    }
    let near = |a: f64, b: f64| (a - b).abs() < 1.0;
    let left = if near(r.x, screen.x) { gap } else { gap / 2.0 };
    let top = if near(r.y, screen.y) { gap } else { gap / 2.0 };
    let right = if near(r.x + r.w, screen.x + screen.w) { gap } else { gap / 2.0 };
    let bottom = if near(r.y + r.h, screen.y + screen.h) { gap } else { gap / 2.0 };
    Rect::new(r.x + left, r.y + top, r.w - left - right, r.h - top - bottom).round()
}

fn resize(r: Rect, by: f64) -> Rect {
    let w = (r.w + 2.0 * by).max(200.0);
    let h = (r.h + 2.0 * by).max(120.0);
    let (cx, cy) = r.center();
    Rect::new(cx - w / 2.0, cy - h / 2.0, w, h)
}

/// Keep `r` on `screen`: no bigger than it and inside its edges.
fn clamp(r: Rect, screen: Rect) -> Rect {
    let w = r.w.min(screen.w);
    let h = r.h.min(screen.h);
    let x = r.x.clamp(screen.x, screen.x + screen.w - w);
    let y = r.y.clamp(screen.y, screen.y + screen.h - h);
    Rect::new(x, y, w, h).round()
}

/// The window commands, searchable in the launcher when window management is on.
#[derive(Default)]
pub struct WindowCommands {
    fuzzy: Fuzzy,
}

impl WindowCommands {
    pub fn query(&mut self, query: &Query<'_>, out: &mut Vec<Item>) {
        let pattern = Fuzzy::pattern(query.text);
        let typed: Vec<String> = query.text.split_whitespace().map(str::to_lowercase).collect();
        for &command in WindowCommand::ALL {
            // Every typed word must start a word of the name or an alias ("left", "max", "next
            // disp"), so everyday searches ("saf") don't turn up "Left Half" by scattered letters.
            let starts_words = |name: &str| {
                let words: Vec<String> = name.split_whitespace().map(str::to_lowercase).collect();
                typed.iter().all(|t| words.iter().any(|w| w.starts_with(t.as_str())))
            };
            let best = std::iter::once(command.title())
                .chain(command.aliases().iter().copied())
                .filter(|name| starts_words(name))
                .filter_map(|name| self.fuzzy.score(&pattern, query.text, name))
                .max();
            if let Some(score) = best {
                out.push(Item { score, ..command.item() });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect::new(0.0, 25.0, 1440.0, 875.0);
    const WINDOW: Rect = Rect::new(100.0, 100.0, 800.0, 600.0);

    fn at(c: WindowCommand, gap: f64) -> Rect {
        c.target(WINDOW, SCREEN, gap).unwrap()
    }

    #[test]
    fn halves_quarters_thirds() {
        assert_eq!(at(WindowCommand::LeftHalf, 0.0), Rect::new(0.0, 25.0, 720.0, 875.0));
        assert_eq!(at(WindowCommand::RightHalf, 0.0), Rect::new(720.0, 25.0, 720.0, 875.0));
        assert_eq!(at(WindowCommand::BottomRight, 0.0), Rect::new(720.0, 463.0, 720.0, 438.0));
        assert_eq!(at(WindowCommand::CenterThird, 0.0), Rect::new(480.0, 25.0, 480.0, 875.0));
        assert_eq!(at(WindowCommand::LastTwoThirds, 0.0), Rect::new(480.0, 25.0, 960.0, 875.0));
        assert_eq!(at(WindowCommand::Maximize, 0.0), SCREEN);
    }

    #[test]
    fn gaps_are_even_between_windows_and_edges() {
        let left = at(WindowCommand::LeftHalf, 10.0);
        let right = at(WindowCommand::RightHalf, 10.0);
        assert_eq!(left, Rect::new(10.0, 35.0, 705.0, 855.0));
        assert_eq!(right.x - (left.x + left.w), 10.0, "one gap between the halves");
        assert_eq!(SCREEN.x + SCREEN.w - (right.x + right.w), 10.0, "one gap at the edge");
    }

    #[test]
    fn center_resize_and_almost_maximize_stay_on_screen() {
        let centered = at(WindowCommand::Center, 0.0);
        assert_eq!((centered.w, centered.h), (800.0, 600.0));
        let (cx, cy) = centered.center();
        assert!((cx - 720.0).abs() <= 0.5 && (cy - (25.0 + 875.0 / 2.0)).abs() <= 0.5, "{centered:?}");
        let bigger = at(WindowCommand::Larger, 0.0);
        assert_eq!((bigger.w, bigger.h), (860.0, 660.0));
        let huge = WindowCommand::Larger.target(Rect::new(0.0, 25.0, 1440.0, 875.0), SCREEN, 0.0).unwrap();
        assert_eq!(huge, SCREEN, "never bigger than the screen");
        let almost = at(WindowCommand::AlmostMaximize, 0.0);
        assert_eq!((almost.w, almost.h), (1296.0, 788.0));
    }

    #[test]
    fn repeated_halves_cycle_sizes() {
        let step = |c: WindowCommand, n| c.target_cycled(WINDOW, SCREEN, 0.0, n).unwrap();
        assert_eq!(step(WindowCommand::LeftHalf, 0), at(WindowCommand::LeftHalf, 0.0), "step 0 is the half");
        assert_eq!(step(WindowCommand::LeftHalf, 1), Rect::new(0.0, 25.0, 960.0, 875.0), "then two thirds");
        assert_eq!(step(WindowCommand::LeftHalf, 2), Rect::new(0.0, 25.0, 480.0, 875.0), "then one third");
        assert_eq!(step(WindowCommand::LeftHalf, 3), step(WindowCommand::LeftHalf, 0), "and round again");
        assert_eq!(step(WindowCommand::RightHalf, 1), Rect::new(480.0, 25.0, 960.0, 875.0), "right side stays right");
        assert!(!WindowCommand::Maximize.cycles());
    }

    #[test]
    fn moves_between_displays_proportionally() {
        let laptop = Rect::new(0.0, 25.0, 1440.0, 875.0);
        let monitor = Rect::new(1440.0, -300.0, 2560.0, 1415.0);
        let half = Rect::new(720.0, 25.0, 720.0, 875.0);
        let moved = WindowCommand::move_between(half, laptop, monitor);
        assert_eq!(moved.x, 1440.0 + 1280.0);
        assert_eq!((moved.w, moved.h), (720.0, 875.0));
    }

    #[test]
    fn commands_match_by_word_starts() {
        let titles = |q: &str| {
            let mut out = Vec::new();
            WindowCommands::default().query(&Query::new(q), &mut out);
            out.into_iter().map(|i| i.title).collect::<Vec<_>>()
        };
        assert!(titles("saf").is_empty(), "{:?}", titles("saf"));
        assert!(titles("left").contains(&"Left Half".to_owned()));
        assert!(titles("max").contains(&"Maximize".to_owned()));
        assert!(titles("next disp").contains(&"Next Display".to_owned()));
    }

    #[test]
    fn names_round_trip_and_defaults_parse_as_rectangle() {
        for &c in WindowCommand::ALL {
            assert_eq!(WindowCommand::from_key(c.key()), Some(c));
        }
        assert_eq!(WindowCommand::LeftHalf.default_hotkey(), "ctrl+alt+left");
        assert_eq!(WindowCommand::Restore.default_hotkey(), "ctrl+alt+backspace");
    }
}
