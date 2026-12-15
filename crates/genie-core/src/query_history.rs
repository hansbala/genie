//! Query history: what you typed into the launcher, newest first, as Alfred keeps it.
//!
//! Stored in `history.db` (SQLite), or only in memory with `history = { save = false }`. Each
//! query is kept once with how often and when it was last used, so ranking by usage can build on
//! it later. Clipboard searches are never recorded (the UI doesn't pass them in).

use std::path::Path;

use rusqlite::{Connection, params};

use crate::Fuzzy;

pub struct QueryHistory {
    db: Connection,
    /// Newest first.
    recent: Vec<String>,
    max_items: usize,
    fuzzy: Fuzzy,
}

impl QueryHistory {
    /// Open (or create) `dir/history.db`, readable only by you; `None` keeps it in memory.
    pub fn open(dir: Option<&Path>, max_items: usize) -> Result<Self, String> {
        let db = match dir {
            Some(dir) => {
                std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                let path = dir.join("history.db");
                let db = Connection::open(&path).map_err(|e| e.to_string())?;
                crate::owner_only(&path);
                db
            }
            None => Connection::open_in_memory().map_err(|e| e.to_string())?,
        };
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS queries (
               text TEXT PRIMARY KEY,
               count INTEGER NOT NULL,
               used_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS queries_used_at ON queries (used_at);",
        )
        .map_err(|e| e.to_string())?;
        let mut history = Self { db, recent: Vec::new(), max_items: max_items.max(1), fuzzy: Fuzzy::default() };
        history.load()?;
        Ok(history)
    }

    fn load(&mut self) -> Result<(), String> {
        let mut statement = self
            .db
            .prepare("SELECT text FROM queries ORDER BY used_at DESC, rowid DESC LIMIT ?1")
            .map_err(|e| e.to_string())?;
        self.recent = statement
            .query_map([self.max_items as i64], |r| r.get(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Remember `text` as the newest query (blank ones aren't kept).
    pub fn record(&mut self, text: &str) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        let now = crate::clipboard::now();
        // Later rows win ties in the same second, so a query used twice in a row stays newest.
        self.db
            .execute(
                "INSERT INTO queries (text, count, used_at) VALUES (?1, 1, ?2)
                 ON CONFLICT (text) DO UPDATE SET count = count + 1, used_at = MAX(used_at, ?2)",
                params![text, now],
            )
            .map_err(|e| e.to_string())?;
        self.recent.retain(|q| q != text);
        self.recent.insert(0, text.to_owned());
        if self.recent.len() > self.max_items {
            self.recent.truncate(self.max_items);
            self.db
                .execute(
                    "DELETE FROM queries WHERE text NOT IN
                       (SELECT text FROM queries ORDER BY used_at DESC, rowid DESC LIMIT ?1)",
                    [self.max_items as i64],
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Newest first.
    pub fn recent(&self) -> &[String] {
        &self.recent
    }

    /// Past queries matching `query`, best first (all of them, newest first, when it's empty).
    pub fn search(&mut self, query: &str, limit: usize) -> Vec<String> {
        let query = query.trim();
        if query.is_empty() {
            return self.recent.iter().take(limit).cloned().collect();
        }
        let pattern = Fuzzy::pattern(query);
        let mut scored: Vec<(u32, usize, &String)> = self
            .recent
            .iter()
            .enumerate()
            .filter_map(|(i, q)| self.fuzzy.score(&pattern, query, q).map(|score| (score, i, q)))
            .collect();
        // Best match first; among equals, the newer one.
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        scored.into_iter().take(limit).map(|(_, _, q)| q.clone()).collect()
    }

    pub fn clear(&mut self) -> Result<(), String> {
        self.recent.clear();
        self.db.execute("DELETE FROM queries", []).map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_queries_newest_first_once_each() {
        let mut h = QueryHistory::open(None, 200).unwrap();
        for q in ["safari", "g rust", "  ", "safari", "2+2"] {
            h.record(q).unwrap();
        }
        assert_eq!(h.recent(), ["2+2", "safari", "g rust"]);
    }

    #[test]
    fn keeps_at_most_max_items() {
        let mut h = QueryHistory::open(None, 3).unwrap();
        for q in ["a", "b", "c", "d"] {
            h.record(q).unwrap();
        }
        assert_eq!(h.recent(), ["d", "c", "b"]);
        let stored: i64 = h.db.query_row("SELECT COUNT(*) FROM queries", [], |r| r.get(0)).unwrap();
        assert_eq!(stored, 3);
    }

    #[test]
    fn saves_across_restarts_and_clears() {
        let dir = std::env::temp_dir().join(format!("genie-history-test-{}", std::process::id()));
        {
            let mut h = QueryHistory::open(Some(&dir), 200).unwrap();
            h.record("first").unwrap();
            h.record("second").unwrap();
        }
        let mut h = QueryHistory::open(Some(&dir), 200).unwrap();
        assert_eq!(h.recent(), ["second", "first"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("history.db")).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        h.clear().unwrap();
        assert!(QueryHistory::open(Some(&dir), 200).unwrap().recent().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn searches_fuzzily_newest_first_among_equals() {
        let mut h = QueryHistory::open(None, 200).unwrap();
        for q in ["g rust lifetimes", "safari", "go/prs", "g rust traits"] {
            h.record(q).unwrap();
        }
        assert_eq!(h.search("rust", 10), ["g rust traits", "g rust lifetimes"]);
        assert_eq!(h.search("", 2), ["g rust traits", "go/prs"]);
    }
}
