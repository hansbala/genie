//! Go links: `go/prs` → a long URL, from Lua files you keep (often in a private repo).
//!
//! A links file returns a table of name → target:
//!
//! ```lua
//! return {
//!   prs = "https://github.com/pulls?q=is:pr+review-requested:{path:@me}",
//!   ["team/oncall"] = { url = "https://pagerduty.example.com/schedules/{1}", notes = "Who's on call" },
//!   jira = function(path) return "https://acme.atlassian.net/browse/" .. path end,
//! }
//! ```
//!
//! Names ignore case and dashes (`go/Eng-Handbook` is `go/enghandbook`) and may have `/`; the
//! longest name that starts the input wins, and what's left becomes the link's arguments:
//! `{path}` (path-escaped), `{query}` (query-escaped), `{1}`, `{2}`… (single segments), each with
//! an optional `:default`. A target without placeholders gets the rest appended as a path.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use mlua::{Function, Lua, RegistryKey, Table, Value};

use crate::config::expand_tilde;

#[derive(Debug)]
pub struct GoLink {
    /// As written in the file.
    pub name: String,
    /// What the link resolves through (a template, or a Lua function).
    pub target: Target,
    pub notes: String,
    /// The file it came from.
    pub file: PathBuf,
}

#[derive(Debug)]
pub enum Target {
    Template(String),
    /// A Lua function of the rest of the input; kept in the store's Lua state.
    Function(RegistryKey),
}

impl GoLink {
    /// What the link points at, for display: the template, or "(Lua function)".
    pub fn shown_target(&self) -> &str {
        match &self.target {
            Target::Template(t) => t,
            Target::Function(_) => "(Lua function)",
        }
    }
}

/// What `go/<input>` resolves to.
#[derive(Debug, PartialEq, Eq)]
pub enum Resolved {
    Found { name: String, url: String },
    /// No such link; the closest names, best first.
    Missing { name: String, suggestions: Vec<String> },
}

pub struct GoLinks {
    lua: Lua,
    files: Vec<PathBuf>,
    links: Vec<GoLink>,
    /// Modification times the links were read at, to reload when a file changes.
    read_at: Vec<Option<SystemTime>>,
    errors: Vec<String>,
}

/// `Eng-Handbook` → `enghandbook`; `Team/On-Call` → `team/oncall`.
pub fn normalize(name: &str) -> String {
    name.trim_matches('/').chars().filter(|c| !matches!(c, '-' | '_')).flat_map(char::to_lowercase).collect()
}

impl GoLinks {
    /// Links from `files` (later files override earlier ones with the same name). Missing files
    /// are fine; broken ones are reported in [`Self::errors`] and skipped.
    pub fn load(files: &[String]) -> Self {
        let mut store = Self {
            lua: new_lua(),
            files: files.iter().map(|f| expand_tilde(f)).collect(),
            links: Vec::new(),
            read_at: Vec::new(),
            errors: Vec::new(),
        };
        store.reload();
        store
    }

    /// The file new links are saved to (the first one listed).
    pub fn save_file(&self) -> Option<&Path> {
        self.files.first().map(PathBuf::as_path)
    }

    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    pub fn links(&self) -> &[GoLink] {
        &self.links
    }

    /// Read the files again if any changed since they were read (cheap: one `stat` each).
    pub fn reload_if_changed(&mut self) -> bool {
        let now: Vec<Option<SystemTime>> = self.files.iter().map(|f| mtime(f)).collect();
        if now == self.read_at {
            return false;
        }
        self.reload();
        true
    }

    fn reload(&mut self) {
        self.lua = new_lua();
        self.links.clear();
        self.errors.clear();
        self.read_at = self.files.iter().map(|f| mtime(f)).collect();
        for file in self.files.clone() {
            let source = match std::fs::read_to_string(&file) {
                Ok(source) => source,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => {
                    self.errors.push(format!("{}: {err}", file.display()));
                    continue;
                }
            };
            if let Err(err) = self.load_file(&file, &source) {
                self.errors.push(format!("{}: {err}", file.display()));
            }
        }
        self.links.sort_by_cached_key(|l| normalize(&l.name));
    }

    fn load_file(&mut self, file: &Path, source: &str) -> mlua::Result<()> {
        let table: Table = self.lua.load(source).set_name(format!("@{}", file.display())).eval()?;
        for pair in table.pairs::<String, Value>() {
            let (name, value) = pair?;
            let (target, notes) = match value {
                Value::String(s) => (Target::Template(s.to_str()?.to_string()), String::new()),
                Value::Function(f) => (Target::Function(self.lua.create_registry_value(f)?), String::new()),
                Value::Table(t) => {
                    let notes = t.get::<Option<String>>("notes")?.unwrap_or_default();
                    match t.get::<Value>("url")? {
                        Value::String(s) => (Target::Template(s.to_str()?.to_string()), notes),
                        Value::Function(f) => (Target::Function(self.lua.create_registry_value(f)?), notes),
                        _ => return Err(mlua::Error::runtime(format!("go/{name}: needs url = \"...\""))),
                    }
                }
                _ => return Err(mlua::Error::runtime(format!("go/{name}: expected a URL, a table or a function"))),
            };
            // A later file overrides an earlier one.
            let key = normalize(&name);
            self.links.retain(|l| normalize(&l.name) != key);
            self.links.push(GoLink { name, target, notes, file: file.to_owned() });
        }
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&GoLink> {
        let key = normalize(name);
        self.links.iter().find(|l| normalize(&l.name) == key)
    }

    /// Resolve `input`, the part after `go/` (`prs/bradfitz`, `team/oncall/today`).
    pub fn resolve(&self, input: &str) -> Resolved {
        let input = input.trim().trim_start_matches('/');
        let segments: Vec<&str> = input.split('/').collect();
        // The longest name that starts the input: `team/oncall/today` tries `team/oncall/today`,
        // then `team/oncall`, then `team`.
        for take in (1..=segments.len()).rev() {
            let name = segments[..take].join("/");
            let Some(link) = self.get(&name) else { continue };
            let rest: Vec<&str> = segments[take..].iter().copied().filter(|s| !s.is_empty()).collect();
            if let Some(url) = self.expand(link, &rest) {
                return Resolved::Found { name: link.name.clone(), url };
            }
        }
        let name = segments.first().copied().unwrap_or("").to_owned();
        Resolved::Missing { suggestions: self.suggest(&name), name }
    }

    fn expand(&self, link: &GoLink, rest: &[&str]) -> Option<String> {
        match &link.target {
            Target::Template(t) => Some(expand(t, rest)),
            Target::Function(key) => {
                let f: Function = self.lua.registry_value(key).ok()?;
                f.call::<String>(rest.join("/")).ok()
            }
        }
    }

    /// Up to three names close to `name` (sharing its start, or containing it).
    fn suggest(&self, name: &str) -> Vec<String> {
        let key = normalize(name);
        if key.is_empty() {
            return Vec::new();
        }
        let mut close: Vec<(usize, &str)> = self
            .links
            .iter()
            .filter_map(|l| {
                let n = normalize(&l.name);
                let shared = n.chars().zip(key.chars()).take_while(|(a, b)| a == b).count();
                (shared >= 2 || n.contains(&key) || key.contains(&n)).then_some((shared, l.name.as_str()))
            })
            .collect();
        close.sort_by_key(|c| std::cmp::Reverse(c.0));
        close.into_iter().take(3).map(|(_, n)| n.to_owned()).collect()
    }

    /// Add or replace `name` in the first links file (created if missing), keeping its other
    /// entries, comments and functions as they are.
    pub fn save(&mut self, name: &str, url: &str, notes: &str) -> Result<(), String> {
        let file = self.save_file().ok_or("no go links file is set (golinks in init.lua)")?.to_owned();
        let source = match std::fs::read_to_string(&file) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => NEW_FILE.to_owned(),
            Err(e) => return Err(format!("{}: {e}", file.display())),
        };
        if let Some(existing) = self.get(name).filter(|l| l.file == file)
            && matches!(existing.target, Target::Function(_))
        {
            return Err(format!("go/{name} is a Lua function in {}; edit it there", file.display()));
        }
        let updated = upsert(&source, name, &entry(name, url, notes))?;
        self.write(&file, &updated)
    }

    /// Remove `name` from the file it's defined in.
    pub fn delete(&mut self, name: &str) -> Result<(), String> {
        let link = self.get(name).ok_or_else(|| format!("no go/{name}"))?;
        let file = link.file.clone();
        let source = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        let key = normalize(name);
        let lines: Vec<&str> = source.lines().collect();
        let Some(i) = lines.iter().position(|l| entry_key(l).is_some_and(|k| normalize(&k) == key)) else {
            return Err(format!("go/{name} spans several lines in {}; remove it there", file.display()));
        };
        let mut kept: Vec<&str> = lines.clone();
        kept.remove(i);
        self.write(&file, &(kept.join("\n") + "\n"))
    }

    fn write(&mut self, file: &Path, contents: &str) -> Result<(), String> {
        // Check it still loads before replacing the file.
        new_lua().load(contents).eval::<Table>().map_err(|e| format!("the links file wouldn't load: {e}"))?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let temp = file.with_extension("lua.tmp");
        std::fs::write(&temp, contents).map_err(|e| format!("{}: {e}", temp.display()))?;
        std::fs::rename(&temp, file).map_err(|e| format!("{}: {e}", file.display()))?;
        self.reload();
        Ok(())
    }
}

const NEW_FILE: &str = "-- Go links: go/<name> in Genie (and your browser). See Genie's docs/CONFIGURATION.md.\nreturn {\n}\n";

/// A Lua state with LuaJIT's compiler off: go link functions run often, and compiled code
/// needs executable memory the hardened runtime (required for notarization) refuses.
fn new_lua() -> Lua {
    let lua = Lua::new();
    lua.load("if jit then jit.off() end").exec().ok();
    lua
}

fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// One line for a links file: `prs = "https://…",` or `["team/oncall"] = { url = …, notes = … },`.
fn entry(name: &str, url: &str, notes: &str) -> String {
    let key = if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.starts_with(|c: char| c.is_ascii_digit()) {
        name.to_owned()
    } else {
        format!("[{}]", lua_string(name))
    };
    if notes.trim().is_empty() {
        format!("  {key} = {},", lua_string(url))
    } else {
        format!("  {key} = {{ url = {}, notes = {} }},", lua_string(url), lua_string(notes.trim()))
    }
}

fn lua_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The key of a one-line entry: `prs = …` → `prs`, `["team/oncall"] = …` → `team/oncall`.
fn entry_key(line: &str) -> Option<String> {
    let t = line.trim_start();
    if let Some(rest) = t.strip_prefix("[\"") {
        let end = rest.find("\"]")?;
        let after = rest[end + 2..].trim_start();
        return after.starts_with('=').then(|| rest[..end].to_owned());
    }
    let key: String = t.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    (!key.is_empty() && t[key.len()..].trim_start().starts_with('=')).then_some(key)
}

/// Replace the one-line entry for `name`, or add `line` before the table's closing brace,
/// keeping entries sorted when the file already is.
fn upsert(source: &str, name: &str, line: &str) -> Result<String, String> {
    let key = normalize(name);
    let mut lines: Vec<String> = source.lines().map(str::to_owned).collect();
    if let Some(i) = lines.iter().position(|l| entry_key(l).is_some_and(|k| normalize(&k) == key)) {
        lines[i] = line.to_owned();
        return Ok(lines.join("\n") + "\n");
    }
    let close = lines.iter().rposition(|l| l.trim_start().starts_with('}')).ok_or("the links file has no closing }")?;
    let open = lines.iter().position(|l| l.contains("return") && l.contains('{')).unwrap_or(0);
    // Alphabetical among the one-line entries between `return {` and `}`.
    let at = (open + 1..close)
        .find(|&i| entry_key(&lines[i]).is_some_and(|k| normalize(&k) > key))
        .unwrap_or(close);
    lines.insert(at, line.to_owned());
    Ok(lines.join("\n") + "\n")
}

/// Fill a template's placeholders from `rest`, the segments after the link's name.
pub fn expand(template: &str, rest: &[&str]) -> String {
    let path = rest.join("/");
    let mut out = String::with_capacity(template.len() + path.len());
    let mut used = false;
    let mut chars = template.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c != '{' {
            out.push(c);
            continue;
        }
        let Some(end) = template[i..].find('}') else {
            out.push(c);
            continue;
        };
        let inner = &template[i + 1..i + end];
        let (name, default) = inner.split_once(':').unwrap_or((inner, ""));
        let value = match name {
            "path" => Some(if path.is_empty() { default.to_owned() } else { escape_path(&path) }),
            "query" => Some(if path.is_empty() { default.to_owned() } else { escape_query(&path) }),
            n if n.parse::<usize>().is_ok_and(|n| n > 0) => {
                let n: usize = n.parse().unwrap_or(0);
                Some(rest.get(n - 1).map_or_else(|| default.to_owned(), |s| escape_query(s)))
            }
            _ => None,
        };
        match value {
            Some(v) => {
                out.push_str(&v);
                used = true;
                // Skip to the closing brace.
                while chars.peek().is_some_and(|&(j, _)| j <= i + end) {
                    chars.next();
                }
            }
            None => out.push(c), // not a placeholder: a literal brace
        }
    }
    if !used && !path.is_empty() {
        if !out.ends_with('/') {
            out.push('/');
        }
        out.push_str(&escape_path(&path));
    }
    out
}

fn escape_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => write!(out, "%{b:02X}").unwrap_or(()),
        }
    }
    out
}

/// Escape each segment but keep the slashes between them.
fn escape_path(s: &str) -> String {
    s.split('/')
        .map(|seg| {
            let mut out = String::with_capacity(seg.len());
            for b in seg.bytes() {
                match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'@' | b':' | b'+' => {
                        out.push(b as char)
                    }
                    _ => write!(out, "%{b:02X}").unwrap_or(()),
                }
            }
            out
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(source: &str) -> (GoLinks, PathBuf) {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = std::env::temp_dir().join(format!("genie-golinks-{}-{n}.lua", std::process::id()));
        std::fs::write(&file, source).unwrap();
        (GoLinks::load(&[file.display().to_string()]), file)
    }

    const LINKS: &str = r#"
return {
  prs = "https://github.com/pulls?q=is:pr+review-requested:{path:@me}",
  code = "https://github.com/hansbala/genie",
  ["team/oncall"] = { url = "https://pd.example.com/schedules/{1:today}", notes = "Who's on call" },
  ["Eng-Handbook"] = "https://handbook.example.com",
  jira = function(path) return "https://acme.atlassian.net/browse/" .. string.upper(path) end,
  search = "https://example.com/?q={query}",
}
"#;

    fn found(s: &GoLinks, input: &str) -> String {
        match s.resolve(input) {
            Resolved::Found { url, .. } => url,
            other => panic!("{input}: {other:?}"),
        }
    }

    #[test]
    fn templates_defaults_and_appending() {
        let (s, file) = store(LINKS);
        assert!(s.errors().is_empty(), "{:?}", s.errors());
        assert_eq!(found(&s, "prs"), "https://github.com/pulls?q=is:pr+review-requested:@me");
        assert_eq!(found(&s, "prs/bradfitz"), "https://github.com/pulls?q=is:pr+review-requested:bradfitz");
        assert_eq!(found(&s, "code/crates/genie"), "https://github.com/hansbala/genie/crates/genie", "appended");
        assert_eq!(found(&s, "search/rust async"), "https://example.com/?q=rust%20async");
        std::fs::remove_file(file).ok();
    }

    #[test]
    fn names_are_forgiving_and_longest_wins() {
        let (s, file) = store(LINKS);
        assert_eq!(found(&s, "enghandbook"), "https://handbook.example.com");
        assert_eq!(found(&s, "ENG_HANDBOOK"), "https://handbook.example.com");
        assert_eq!(found(&s, "team/oncall"), "https://pd.example.com/schedules/today");
        assert_eq!(found(&s, "team/on-call/infra"), "https://pd.example.com/schedules/infra");
        assert_eq!(found(&s, "jira/abc-123"), "https://acme.atlassian.net/browse/ABC-123", "Lua function");
        assert_eq!(s.get("team/oncall").unwrap().notes, "Who's on call");
        std::fs::remove_file(file).ok();
    }

    #[test]
    fn missing_links_suggest_close_ones() {
        let (s, file) = store(LINKS);
        assert_eq!(s.resolve("prz"), Resolved::Missing { name: "prz".into(), suggestions: vec!["prs".into()] });
        std::fs::remove_file(file).ok();
    }

    #[test]
    fn save_replace_and_delete_keep_the_rest() {
        let (mut s, file) = store(LINKS);
        s.save("logs", "https://grafana.example.com/explore?q={query}", "").unwrap();
        s.save("on-call/infra", "https://pd.example.com/infra", "Infra rota").unwrap();
        assert_eq!(found(&s, "logs/errors"), "https://grafana.example.com/explore?q=errors");
        s.save("logs", "https://logs.example.com", "Replaced").unwrap();
        assert_eq!(found(&s, "logs"), "https://logs.example.com");
        assert_eq!(s.get("logs").unwrap().notes, "Replaced");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("jira = function"), "functions stay");
        assert!(text.contains(r#"["on-call/infra"] = { url"#), "{text}");
        assert!(s.save("jira", "https://x", "").is_err(), "functions are edited by hand");
        s.delete("logs").unwrap();
        assert!(matches!(s.resolve("logs"), Resolved::Missing { .. }));
        assert!(s.get("prs").is_some());
        std::fs::remove_file(file).ok();
    }

    #[test]
    fn later_files_override_and_missing_files_are_fine() {
        let (a, fa) = store("return { prs = \"https://a\" }");
        let (_, fb) = store("return { PRS = \"https://b\" }");
        drop(a);
        let s = GoLinks::load(&[fa.display().to_string(), fb.display().to_string(), "/nope/golinks.lua".into()]);
        assert_eq!(found(&s, "prs"), "https://b");
        assert!(s.errors().is_empty());
        std::fs::remove_file(fa).ok();
        std::fs::remove_file(fb).ok();
    }

    #[test]
    fn creates_the_file_on_first_save() {
        let file = std::env::temp_dir().join(format!("genie-golinks-new-{}.lua", std::process::id()));
        std::fs::remove_file(&file).ok();
        let mut s = GoLinks::load(&[file.display().to_string()]);
        s.save("prs", "https://github.com/pulls", "").unwrap();
        assert_eq!(found(&s, "prs"), "https://github.com/pulls");
        std::fs::remove_file(file).ok();
    }
}
