use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// Fuzzy matching shared by providers, with its scratch buffers reused across calls.
pub struct Fuzzy {
    matcher: Matcher,
    buf: Vec<char>,
}

impl Default for Fuzzy {
    fn default() -> Self {
        Self { matcher: Matcher::new(Config::DEFAULT), buf: Vec::new() }
    }
}

impl Fuzzy {
    /// A pattern for `query`, smart-case and Unicode-normalised. Space-separated words must all match.
    pub fn pattern(query: &str) -> Pattern {
        Pattern::parse(query, CaseMatching::Smart, Normalization::Smart)
    }

    /// Score `haystack` against `pattern`, or `None` when it doesn't match. A haystack that starts
    /// with the query (case-insensitively) gets a bonus, so "saf" ranks Safari above "Visual Effects".
    pub fn score(&mut self, pattern: &Pattern, query: &str, haystack: &str) -> Option<u32> {
        let base = pattern.score(Utf32Str::new(haystack, &mut self.buf), &mut self.matcher)?;
        let prefix = haystack.len() >= query.len()
            && haystack.is_char_boundary(query.len())
            && haystack[..query.len()].eq_ignore_ascii_case(query);
        Some(if prefix { base + 1_000 } else { base })
    }
}
