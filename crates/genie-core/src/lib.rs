//! Genie's engine: everything that isn't UI.
//!
//! A query goes to every [`Provider`]; each appends scored [`Item`]s, and the [`Engine`] ranks
//! them. An item never performs its own side effect: it carries an [`Action`] the UI runs. Built-in
//! providers live in [`providers`]; later they move behind the Lua extension API unchanged.

pub mod clipboard;
pub mod config;
pub mod emoji;
pub mod golinks;
mod engine;
mod fuzzy;
mod item;
pub mod providers;
pub mod windows;

pub use config::Config;
pub use engine::{Engine, Notify};
pub use fuzzy::Fuzzy;
pub use item::{Action, Icon, Item, SystemCommand, Tier};

/// What the user typed, as providers see it.
#[derive(Clone, Copy, Debug)]
pub struct Query<'a> {
    /// Exactly what is in the search field.
    pub raw: &'a str,
    /// `raw` with surrounding whitespace removed.
    pub text: &'a str,
}

impl<'a> Query<'a> {
    pub fn new(raw: &'a str) -> Self {
        Self { raw, text: raw.trim() }
    }
}

/// A source of results: apps, calculator, web search, and later Lua extensions.
pub trait Provider {
    /// Stable name, for logs and (later) config.
    fn name(&self) -> &'static str;
    /// Append results for `query` to `out`. Must be fast: it runs on every keystroke.
    fn query(&mut self, query: &Query<'_>, out: &mut Vec<Item>);
    /// The launcher is about to show: refresh cheap background state (such as the app list).
    fn refresh(&mut self) {}
    /// Block until background state for `query` is loaded (headless renders and tests).
    fn wait_ready(&mut self, _query: &str) {}
}
