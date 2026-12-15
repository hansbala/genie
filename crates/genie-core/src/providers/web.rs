//! Web search: `g rust nucleo` searches one engine by keyword; every query also gets a fallback
//! row searching the default engine. Bare domains (`github.com`) open directly.

use std::collections::BTreeMap;
use std::fmt::Write;

use crate::config::{SearchEngine, WebConfig};
use crate::{Action, Icon, Item, Provider, Query, Tier};

pub struct Web {
    engines: BTreeMap<String, SearchEngine>,
    default: String,
}

impl Web {
    pub fn new(config: &WebConfig) -> Self {
        let mut engines = BTreeMap::new();
        if config.builtin_engines {
            for (keyword, name, url) in BUILTIN {
                engines.insert((*keyword).to_owned(), SearchEngine { name: (*name).into(), url: (*url).into() });
            }
        }
        engines.extend(config.engines.iter().map(|(k, v)| (k.clone(), v.clone())));
        Self { engines, default: config.default.clone() }
    }

    /// The engine's display name if `keyword` is one of its prefixes.
    pub fn mode_name(&self, keyword: &str) -> Option<&str> {
        self.engines.get(keyword).map(|e| e.name.as_str())
    }

    /// The one row a search mode shows: search `keyword`'s engine for `terms`.
    pub fn mode_items(&self, keyword: &str, terms: &str) -> Vec<Item> {
        let terms = terms.trim();
        match self.engines.get(keyword) {
            Some(engine) if !terms.is_empty() => vec![self.item(keyword, engine, terms, Tier::Intent)],
            _ => Vec::new(),
        }
    }

    fn item(&self, keyword: &str, engine: &SearchEngine, terms: &str, tier: Tier) -> Item {
        Item {
            id: format!("web:{keyword}"),
            title: format!("Search {} for “{terms}”", engine.name),
            subtitle: String::new(),
            section: "Web".into(),
            icon: Icon::Symbol("globe"),
            action: Action::OpenUrl(search_url(&engine.url, terms)),
            tier,
            score: 0,
        }
    }
}

const BUILTIN: &[(&str, &str, &str)] = &[
    ("g", "Google", "https://www.google.com/search?q=%s"),
    ("ddg", "DuckDuckGo", "https://duckduckgo.com/?q=%s"),
    ("gh", "GitHub", "https://github.com/search?q=%s"),
    ("yt", "YouTube", "https://www.youtube.com/results?search_query=%s"),
    ("w", "Wikipedia", "https://en.wikipedia.org/w/index.php?search=%s"),
    ("maps", "Apple Maps", "https://maps.apple.com/?q=%s"),
];

/// `template` with `%s` replaced by the percent-encoded `terms`.
pub fn search_url(template: &str, terms: &str) -> String {
    let mut encoded = String::with_capacity(terms.len() * 3);
    for b in terms.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => encoded.push(b as char),
            _ => write!(encoded, "%{b:02X}").unwrap_or(()),
        }
    }
    template.replace("%s", &encoded)
}

/// `github.com`, `docs.rs/serde`: one word with a dot and a plausible TLD.
fn looks_like_domain(text: &str) -> bool {
    if text.contains(char::is_whitespace) || text.starts_with('.') {
        return false;
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or("");
    let Some((_, tld)) = host.rsplit_once('.') else { return false };
    tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic())
}

impl Provider for Web {
    fn name(&self) -> &'static str {
        "web"
    }

    fn query(&mut self, query: &Query<'_>, out: &mut Vec<Item>) {
        let text = query.text;
        if let Some((keyword, terms)) = text.split_once(' ')
            && let Some(engine) = self.engines.get(keyword)
            && !terms.trim().is_empty()
        {
            out.push(self.item(keyword, engine, terms.trim(), Tier::Intent));
            return;
        }
        if text.starts_with("http://") || text.starts_with("https://") || looks_like_domain(text) {
            let url = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
            out.push(Item {
                id: "web:url".into(),
                title: format!("Open {text}"),
                subtitle: String::new(),
                section: "Web".into(),
                icon: Icon::Symbol("link"),
                action: Action::OpenUrl(url),
                tier: Tier::Intent,
                score: 0,
            });
        }
        if let Some(engine) = self.engines.get(&self.default) {
            out.push(self.item(&self.default, engine, text, Tier::Fallback));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_terms() {
        assert_eq!(search_url("https://x/?q=%s", "rust & c++"), "https://x/?q=rust%20%26%20c%2B%2B");
        assert_eq!(search_url("https://x/?q=%s", "café"), "https://x/?q=caf%C3%A9");
    }

    #[test]
    fn spots_domains() {
        assert!(looks_like_domain("github.com"));
        assert!(looks_like_domain("docs.rs/serde"));
        assert!(!looks_like_domain("3.14"));
        assert!(!looks_like_domain("hello world.com"));
        assert!(!looks_like_domain("safari"));
    }

    #[test]
    fn keyword_beats_fallback() {
        let mut web = Web::new(&WebConfig::default());
        let mut out = Vec::new();
        web.query(&Query::new("gh rune"), &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].action, Action::OpenUrl("https://github.com/search?q=rune".into()));
    }
}
