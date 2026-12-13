use std::sync::Arc;

use crate::providers::{apps::Apps, calc::Calc, system::System, web::Web};
use crate::{Config, Item, Provider, Query};

/// Called from any thread when a provider's data changed in the background and the current query
/// should run again (for example once the app list is scanned).
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// Runs a query through every provider and ranks the results.
pub struct Engine {
    providers: Vec<Box<dyn Provider>>,
    max_results: usize,
    scratch: Vec<Item>,
}

impl Engine {
    pub fn new(config: &Config, notify: Notify) -> Self {
        let providers: Vec<Box<dyn Provider>> = vec![
            Box::new(Calc::default()),
            Box::new(Apps::new(&config.apps, notify)),
            Box::new(System::default()),
            Box::new(Web::new(&config.web)),
        ];
        Self { providers, max_results: config.max_results.max(1), scratch: Vec::new() }
    }

    /// Results for `raw`, best first. An empty query has no results.
    pub fn search(&mut self, raw: &str) -> Vec<Item> {
        let query = Query::new(raw);
        if query.text.is_empty() {
            return Vec::new();
        }
        self.scratch.clear();
        for provider in &mut self.providers {
            provider.query(&query, &mut self.scratch);
        }
        // Stable: providers listed first win ties.
        self.scratch.sort_by(|a, b| b.tier.cmp(&a.tier).then(b.score.cmp(&a.score)));
        self.scratch.truncate(self.max_results);
        group_by_section(&self.scratch)
    }

    /// Block until every provider's background data is loaded.
    pub fn wait_ready(&mut self) {
        for provider in &mut self.providers {
            provider.wait_ready();
        }
    }

    /// The launcher is about to show.
    pub fn refresh(&mut self) {
        for provider in &mut self.providers {
            provider.refresh();
        }
    }
}

/// Rows of one section together, sections in the order their best row ranked, rows in rank order:
/// what the list shows and what arrow keys walk.
fn group_by_section(ranked: &[Item]) -> Vec<Item> {
    let mut sections: Vec<&'static str> = Vec::new();
    for item in ranked {
        if !sections.contains(&item.section) {
            sections.push(item.section);
        }
    }
    sections.iter().flat_map(|&section| ranked.iter().filter(move |i| i.section == section).cloned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Icon, Tier};

    fn item(id: &str, section: &'static str) -> Item {
        Item {
            id: id.into(),
            title: id.into(),
            subtitle: String::new(),
            section,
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
        let mut engine = Engine::new(&Config::default(), Arc::new(|| {}));
        engine.wait_ready();
        let sections: Vec<_> = engine.search("2+2").into_iter().map(|i| i.section).collect();
        assert_eq!(sections.first(), Some(&"Calculator"));
        assert_eq!(sections.last(), Some(&"Web"));
    }
}
