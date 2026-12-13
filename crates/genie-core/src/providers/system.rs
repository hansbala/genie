//! Genie's own commands.

use crate::{Action, Fuzzy, Icon, Item, Provider, Query, Tier};

#[derive(Default)]
pub struct System {
    fuzzy: Fuzzy,
}

const COMMANDS: &[(&str, &str, &str, Action)] = &[
    ("Edit Genie Config", "init.lua", "gear", Action::EditConfig),
    ("Reload Genie Config", "", "reload", Action::ReloadConfig),
    ("Quit Genie", "", "power", Action::Quit),
];

impl Provider for System {
    fn name(&self) -> &'static str {
        "system"
    }

    fn query(&mut self, query: &Query<'_>, out: &mut Vec<Item>) {
        let pattern = Fuzzy::pattern(query.text);
        for (title, subtitle, symbol, action) in COMMANDS {
            let Some(score) = self.fuzzy.score(&pattern, query.text, title) else { continue };
            out.push(Item {
                id: format!("system:{title}"),
                title: (*title).into(),
                subtitle: (*subtitle).into(),
                section: "Genie",
                icon: Icon::Symbol(symbol),
                action: action.clone(),
                tier: Tier::Match,
                score,
            });
        }
    }
}
