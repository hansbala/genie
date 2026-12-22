use std::sync::Arc;

use crate::providers::paths::{self, Explorer};
use crate::providers::{apps::Apps, calc::Calc, files::Files, settings::Settings, system::System, web::Web};
use crate::{Config, Item, Provider, Query, Tier};

/// Called from any thread when a provider's data changed in the background and the current query
/// should run again (for example once the app list is scanned).
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// Runs a query through every provider and ranks the results.
pub struct Engine {
    providers: Vec<Box<dyn Provider>>,
    /// Kept apart from `providers` for search modes (`g ` → Google).
    web: Web,
    /// Queries starting with `/` or `~` browse folders instead of searching.
    explorer: Explorer,
    /// "Left Half", "Maximize", ... while window management is on.
    windows: Option<crate::windows::WindowCommands>,
    max_results: usize,
    scratch: Vec<Item>,
}

impl Engine {
    pub fn new(config: &Config, notify: Notify) -> Self {
        let mut providers: Vec<Box<dyn Provider>> = vec![
            Box::new(Calc::default()),
            Box::new(Apps::new(&config.apps, notify.clone())),
            Box::new(System::default()),
        ];
        // After apps and commands, so they win ties ("display": Displays the page vs. an app).
        if config.settings.enabled {
            providers.push(Box::new(Settings::default()));
        }
        providers.push(Box::new(Files::new(&config.files, notify)));
        Self {
            providers,
            web: Web::new(&config.web),
            explorer: Explorer::default(),
            windows: config.windows.enabled.then(Default::default),
            max_results: config.max_results.max(1),
            scratch: Vec::new(),
        }
    }

    /// Results for `raw`, best first and grouped by section. An empty query has no results.
    pub fn search(&mut self, raw: &str) -> Vec<Item> {
        let query = Query::new(raw);
        if query.text.is_empty() {
            return Vec::new();
        }
        if paths::is_path_query(query.text) {
            return self.explorer.query(query.text);
        }
        self.scratch.clear();
        for provider in &mut self.providers {
            provider.query(&query, &mut self.scratch);
        }
        if let Some(windows) = &mut self.windows {
            windows.query(&query, &mut self.scratch);
        }
        self.web.query(&query, &mut self.scratch);
        // Stable: providers listed first win ties.
        self.scratch.sort_by(|a, b| b.tier.cmp(&a.tier).then(b.score.cmp(&a.score)));
        // Fallbacks ("Search Google for …") sort last but always keep their rows.
        let fallbacks = self.scratch.iter().filter(|i| i.tier == Tier::Fallback).count().min(self.max_results);
        let matches = self.scratch.len() - fallbacks;
        self.scratch.drain(matches.min(self.max_results - fallbacks)..matches);
        group_by_section(&self.scratch)
    }

    /// Turn window management's commands on or off.
    pub fn set_windows(&mut self, on: bool) {
        self.windows = on.then(Default::default);
    }

    /// The display name of the search mode `keyword` starts (`"g"` → `"Google"`), if any.
    pub fn mode_name(&self, keyword: &str) -> Option<&str> {
        self.web.mode_name(keyword)
    }

    /// Results inside a search mode: only that engine.
    pub fn search_mode(&self, keyword: &str, raw: &str) -> Vec<Item> {
        self.web.mode_items(keyword, raw)
    }

    /// Block until every provider's background data for `raw` is loaded.
    pub fn wait_ready(&mut self, raw: &str) {
        for provider in &mut self.providers {
            provider.wait_ready(raw);
        }
    }

    /// The launcher is about to show.
    pub fn refresh(&mut self) {
        self.explorer.forget();
        for provider in &mut self.providers {
            provider.refresh();
        }
    }
}

/// Rows of one section together, sections in the order their best row ranked, rows in rank order:
/// what the list shows and what arrow keys walk.
fn group_by_section(ranked: &[Item]) -> Vec<Item> {
    let mut sections: Vec<&str> = Vec::new();
    for item in ranked {
        if !sections.contains(&item.section.as_ref()) {
            sections.push(&item.section);
        }
    }
    sections.iter().flat_map(|&section| ranked.iter().filter(move |i| i.section == section).cloned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Icon};

    fn item(id: &str, section: &'static str) -> Item {
        Item {
            id: id.into(),
            title: id.into(),
            subtitle: String::new(),
            section: section.into(),
            icon: Icon::None,
            action: Action::Quit,
            tier: Tier::Match,
            score: 0,
        }
    }

    #[test]
    fn groups_keep_rank_order() {
        let ranked = [item("a1", "A"), item("b1", "B"), item("a2", "A"), item("c1", "C"), item("b2", "B")];
        let ids: Vec<_> = group_by_section(&ranked).into_iter().map(|i| i.id).collect();
        assert_eq!(ids, ["a1", "a2", "b1", "b2", "c1"]);
    }

    #[test]
    fn a_sum_ranks_first_and_the_web_last() {
        let mut config = Config::default();
        config.files.enabled = false;
        let mut engine = Engine::new(&config, Arc::new(|| {}));
        engine.wait_ready("2+2");
        let sections: Vec<_> = engine.search("2+2").into_iter().map(|i| i.section.into_owned()).collect();
        assert_eq!(sections.first().map(String::as_str), Some("Calculator"));
        assert_eq!(sections.last().map(String::as_str), Some("Web"));
    }

    #[test]
    fn the_web_fallback_survives_a_full_list() {
        let mut config = Config::default();
        config.files.enabled = false;
        config.max_results = 2;
        let mut engine = Engine::new(&config, Arc::new(|| {}));
        engine.wait_ready("a");
        let results = engine.search("a");
        assert_eq!(results.len(), 2);
        assert_eq!(results.last().map(|i| i.section.as_ref()), Some("Web"));
    }

    #[test]
    fn engine_keywords_are_modes() {
        let engine = Engine::new(&Config::default(), Arc::new(|| {}));
        assert_eq!(engine.mode_name("g"), Some("Google"));
        assert_eq!(engine.mode_name("nope"), None);
        let items = engine.search_mode("gh", "rune");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].action, Action::OpenUrl("https://github.com/search?q=rune".into()));
        assert!(engine.search_mode("g", "  ").is_empty());
    }
}
