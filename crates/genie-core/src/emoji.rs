//! Emoji picker: GitHub's gemoji list (names, Slack-style aliases, tags), fuzzy search, skin
//! tones and recently used emoji first.

use std::path::{Path, PathBuf};

use crate::Fuzzy;

static DATA: &str = include_str!("../../../assets/emoji.tsv");
/// Recent emoji kept, newest first.
const RECENT: usize = 27;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Emoji {
    /// The emoji as it pastes, with the skin tone applied.
    pub glyph: String,
    pub name: &'static str,
    /// Slack-style shortcodes, without colons: `fire`, `+1`, `tada`.
    pub aliases: Vec<&'static str>,
    pub tags: Vec<&'static str>,
    pub category: &'static str,
}

struct Entry {
    glyph: &'static str,
    name: &'static str,
    aliases: Vec<&'static str>,
    tags: Vec<&'static str>,
    category: &'static str,
    toned: bool,
    /// Name, aliases and tags in one string for the fuzzy matcher.
    searchable: String,
}

/// A skin tone modifier for emoji that take one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkinTone {
    #[default]
    Default,
    Light,
    MediumLight,
    Medium,
    MediumDark,
    Dark,
}

impl SkinTone {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "" | "default" | "none" | "yellow" => Self::Default,
            "light" => Self::Light,
            "medium-light" => Self::MediumLight,
            "medium" => Self::Medium,
            "medium-dark" => Self::MediumDark,
            "dark" => Self::Dark,
            _ => return None,
        })
    }

    fn modifier(self) -> Option<char> {
        Some(match self {
            Self::Default => return None,
            Self::Light => '\u{1F3FB}',
            Self::MediumLight => '\u{1F3FC}',
            Self::Medium => '\u{1F3FD}',
            Self::MediumDark => '\u{1F3FE}',
            Self::Dark => '\u{1F3FF}',
        })
    }
}

/// `glyph` with a skin tone: the modifier goes right after the first character (dropping a
/// variation selector there), which covers both simple emoji (👋🏽) and ZWJ sequences (🧑🏽‍💻).
fn toned(glyph: &str, tone: SkinTone) -> String {
    let Some(modifier) = tone.modifier() else { return glyph.to_owned() };
    let mut chars = glyph.chars();
    let Some(first) = chars.next() else { return String::new() };
    let rest: String = chars.as_str().strip_prefix('\u{FE0F}').unwrap_or(chars.as_str()).to_owned();
    format!("{first}{modifier}{rest}")
}

pub struct Picker {
    entries: Vec<Entry>,
    tone: SkinTone,
    recent: Vec<String>,
    recent_file: Option<PathBuf>,
    fuzzy: Fuzzy,
}

impl Picker {
    /// The bundled emoji, with recents read from (and saved to) `recent_file`.
    pub fn new(tone: SkinTone, recent_file: Option<PathBuf>) -> Self {
        let entries = DATA
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .filter_map(|line| {
                let mut f = line.split('\t');
                let (glyph, name, aliases, tags, category, toned) = (f.next()?, f.next()?, f.next()?, f.next()?, f.next()?, f.next()?);
                let aliases: Vec<&str> = aliases.split(' ').filter(|a| !a.is_empty()).collect();
                let tags: Vec<&str> = tags.split(' ').filter(|t| !t.is_empty()).collect();
                let searchable = format!("{} {} {}", aliases.join(" "), name, tags.join(" "));
                Some(Entry { glyph, name, aliases, tags, category, toned: toned == "1", searchable })
            })
            .collect();
        let recent = recent_file.as_deref().map(read_recent).unwrap_or_default();
        Self { entries, tone, recent, recent_file, fuzzy: Fuzzy::default() }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn emoji(&self, e: &Entry) -> Emoji {
        Emoji {
            glyph: if e.toned { toned(e.glyph, self.tone) } else { e.glyph.to_owned() },
            name: e.name,
            aliases: e.aliases.clone(),
            tags: e.tags.clone(),
            category: e.category,
        }
    }

    /// Emoji matching `query`: an exact alias first, then by match quality. An empty query
    /// lists recently used emoji, then all of them in category order.
    pub fn search(&mut self, query: &str) -> Vec<Emoji> {
        let query = query.trim().trim_matches(':');
        if query.is_empty() {
            let recent: Vec<&Entry> =
                self.recent.iter().filter_map(|g| self.entries.iter().find(|e| e.glyph == g)).collect();
            let rest = self.entries.iter().filter(|e| !self.recent.iter().any(|g| g == e.glyph));
            return recent.into_iter().chain(rest).map(|e| self.emoji(e)).collect();
        }
        let pattern = Fuzzy::pattern(query);
        let lower = query.to_lowercase();
        // Every typed word must begin a word of the name, aliases or tags ("party" finds 🥳 and
        // 🎉, not ⏯ by scattered letters). Plain fuzzy matching only when that finds nothing,
        // so a typo still turns something up.
        let typed: Vec<&str> = lower.split_whitespace().collect();
        let starts_words = |e: &Entry| {
            let words: Vec<&str> = e.searchable.split([' ', '_', '-']).collect();
            typed.iter().all(|t| words.iter().any(|w| w.starts_with(t)))
        };
        let strict = self.entries.iter().any(&starts_words);
        let mut hits: Vec<(u32, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !strict || starts_words(e))
            .filter_map(|(i, e)| {
                let exact_alias = e.aliases.iter().any(|a| *a == lower);
                let exact_name = e.name == lower;
                let score = self.fuzzy.score(&pattern, query, &e.searchable)?;
                let boost = if exact_alias { 10_000 } else if exact_name { 8_000 } else { 0 };
                // Recently used emoji win ties.
                let recent = if self.recent.iter().any(|g| g == e.glyph) { 50 } else { 0 };
                Some((score + boost + recent, i))
            })
            .collect();
        hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        hits.into_iter().map(|(_, i)| self.emoji(&self.entries[i])).collect()
    }

    /// `emoji` was picked: move it to the front of the recents and save them.
    pub fn used(&mut self, emoji: &Emoji) {
        // Recents keep the base emoji, so a later tone change applies to them too.
        let Some(base) = self.entries.iter().find(|e| e.name == emoji.name).map(|e| e.glyph.to_owned()) else { return };
        self.recent.retain(|g| *g != base);
        self.recent.insert(0, base);
        self.recent.truncate(RECENT);
        if let Some(path) = &self.recent_file {
            std::fs::write(path, self.recent.join("\n")).ok();
        }
    }
}

fn read_recent(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path).map(|s| s.lines().map(str::to_owned).take(RECENT).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker() -> Picker {
        Picker::new(SkinTone::Default, None)
    }

    #[test]
    fn loads_the_whole_set() {
        assert!(picker().len() > 1_800);
    }

    #[test]
    fn exact_aliases_come_first() {
        let mut p = picker();
        assert_eq!(p.search("fire")[0].glyph, "🔥");
        assert_eq!(p.search(":tada:")[0].glyph, "🎉");
        assert_eq!(p.search("+1")[0].glyph, "👍");
        assert_eq!(p.search("thinking")[0].glyph, "🤔");
        assert!(p.search("hooray").iter().take(3).any(|e| e.glyph == "🎉"), "tags match too");
        let party: Vec<String> = p.search("party").into_iter().map(|e| e.glyph).collect();
        assert!(party.contains(&"🥳".to_owned()) && party.contains(&"🎉".to_owned()), "{party:?}");
        assert!(!party.contains(&"⏯️".to_owned()), "no scattered-letter matches: {party:?}");
        assert!(!p.search("fiire").is_empty(), "a typo still finds something");
    }

    #[test]
    fn skin_tones() {
        assert_eq!(toned("👋", SkinTone::Medium), "👋🏽");
        assert_eq!(toned("☝️", SkinTone::Dark), "☝🏿", "drops the variation selector");
        assert_eq!(toned("🧑‍💻", SkinTone::Light), "🧑🏻‍💻");
        let mut p = Picker::new(SkinTone::Medium, None);
        assert_eq!(p.search("wave")[0].glyph, "👋🏽");
        assert_eq!(p.search("fire")[0].glyph, "🔥", "emoji without tones are unchanged");
        assert_eq!(SkinTone::parse("medium-dark"), Some(SkinTone::MediumDark));
        assert_eq!(SkinTone::parse("purple"), None);
    }

    #[test]
    fn recents_lead_the_empty_query_and_persist() {
        let file = std::env::temp_dir().join(format!("genie-emoji-recent-{}", std::process::id()));
        std::fs::remove_file(&file).ok();
        let mut p = Picker::new(SkinTone::Default, Some(file.clone()));
        let fire = p.search("fire")[0].clone();
        let tada = p.search("tada")[0].clone();
        p.used(&fire);
        p.used(&tada);
        let first: Vec<String> = p.search("").into_iter().take(2).map(|e| e.glyph).collect();
        assert_eq!(first, ["🎉", "🔥"]);
        let reopened = Picker::new(SkinTone::Default, Some(file.clone())).search("")[0].glyph.clone();
        assert_eq!(reopened, "🎉");
        std::fs::remove_file(file).ok();
    }
}
