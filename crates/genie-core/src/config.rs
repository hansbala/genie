//! `~/.config/genie/init.lua` (or `$XDG_CONFIG_HOME/genie/init.lua`).
//!
//! The file is plain Lua: it calls `require("genie").setup { ... }` with a table that maps onto
//! [`Config`]. Unknown keys are errors, so typos don't fail silently. Without a file, defaults apply.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mlua::{Lua, LuaSerdeExt, Table};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Global shortcut that toggles the launcher, such as `"cmd+space"` or `"alt+space"`.
    pub hotkey: String,
    /// Show Genie's icon in the menu bar.
    pub menubar: bool,
    /// Start Genie when you log in (only for the installed app, not `cargo run`).
    pub launch_at_login: bool,
    /// Most rows the launcher shows.
    pub max_results: usize,
    pub apps: AppsConfig,
    pub files: FilesConfig,
    pub settings: SettingsConfig,
    pub web: WebConfig,
    pub clipboard: ClipboardConfig,
    pub windows: WindowsConfig,
    pub emoji: EmojiConfig,
    pub history: HistoryConfig,
    /// Go links files: one path, or several (the first is where new links are saved).
    pub golinks: Files,
}

/// One file or a list of them.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Files {
    One(String),
    Many(Vec<String>),
}

impl Default for Files {
    fn default() -> Self {
        Self::One("~/.config/genie/golinks.lua".into())
    }
}

impl Files {
    pub fn paths(&self) -> Vec<String> {
        match self {
            Self::One(path) => vec![path.clone()],
            Self::Many(paths) => paths.clone(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: "cmd+shift+space".into(),
            menubar: true,
            launch_at_login: true,
            max_results: 8,
            apps: AppsConfig::default(),
            settings: SettingsConfig::default(),
            files: FilesConfig::default(),
            web: WebConfig::default(),
            clipboard: ClipboardConfig::default(),
            windows: WindowsConfig::default(),
            emoji: EmojiConfig::default(),
            history: HistoryConfig::default(),
            golinks: Files::default(),
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppsConfig {
    /// Extra folders to search for `.app` bundles, beside the standard ones.
    pub dirs: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SettingsConfig {
    /// Search System Settings: its pages ("Login Items") and what's on them ("Open at Login").
    pub enabled: bool,
}

impl Default for SettingsConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct FilesConfig {
    /// Search files and folders (Spotlight's index).
    pub enabled: bool,
    /// Folders to search, recursively.
    pub dirs: Vec<String>,
    /// Folder or file names to leave out, anywhere in the path (hidden folders, `node_modules`,
    /// `target` and `~/Library` are always left out).
    pub exclude: Vec<String>,
    /// Most file rows per query.
    pub max_results: usize,
}

impl Default for FilesConfig {
    fn default() -> Self {
        Self { enabled: true, dirs: vec!["~".into()], exclude: Vec::new(), max_results: 5 }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EmojiConfig {
    /// Typing this opens the emoji picker. A symbol (`:`) opens it at once; a word needs a
    /// space after it (`em fire`).
    pub prefix: String,
    /// "default", "light", "medium-light", "medium", "medium-dark" or "dark".
    pub skin_tone: String,
    /// Opens Genie on the emoji picker ("" for none). "ctrl+cmd+space" takes over from the
    /// Emoji & Symbols viewer, whose shortcut apps only see when nothing global claims it.
    pub hotkey: String,
}

impl Default for EmojiConfig {
    fn default() -> Self {
        Self { prefix: ":".into(), skin_tone: "default".into(), hotkey: String::new() }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HistoryConfig {
    /// Remember what you type: ↑ in an empty search (or ⌘↑ / ⌘↓ any time) steps through past
    /// queries, and `prefix` (`!`) searches them. Clipboard searches are never recorded.
    pub enabled: bool,
    /// Keep the history across restarts, in `history.db` in Genie's state folder (only you can
    /// read it). Off keeps it in memory until Genie quits.
    pub save: bool,
    /// Reopening Genie within this many seconds brings back your last query, selected, so typing
    /// replaces it (as Spotlight does; 300 is Alfred's option). 0, the default, opens empty.
    pub restore_within: u64,
    /// Most queries kept.
    pub max_items: usize,
    /// Typing this searches past queries. A symbol (`!`) works at once; a word needs a space
    /// after it (`h rust`). "" turns the search off.
    pub prefix: String,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self { enabled: true, save: true, restore_within: 0, max_items: 200, prefix: "!".into() }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WindowsConfig {
    /// Snap windows with shortcuts and the "Left Half", "Maximize", ... commands. Off until you
    /// turn it on (here or in the welcome window): its shortcuts would clash with Rectangle's.
    pub enabled: bool,
    /// Points between snapped windows and the screen edges.
    pub gap: f64,
    /// Repeating a half command cycles its size ½ → ⅔ → ⅓, as Rectangle does.
    pub cycle: bool,
    /// Start from Rectangle's shortcuts (`false`: only the ones in `hotkeys`).
    pub default_hotkeys: bool,
    /// Shortcuts by command, over Rectangle's defaults: `{ left_half = "ctrl+alt+h" }`.
    /// `""` turns one off.
    pub hotkeys: BTreeMap<String, String>,
}

impl Default for WindowsConfig {
    fn default() -> Self {
        Self { enabled: false, gap: 0.0, cycle: true, default_hotkeys: true, hotkeys: BTreeMap::new() }
    }
}

impl WindowsConfig {
    /// Every command with its shortcut: Rectangle's defaults with the user's changes.
    /// Errors name hotkey keys that aren't commands.
    pub fn bindings(&self) -> Result<Vec<(crate::windows::WindowCommand, String)>, String> {
        use crate::windows::WindowCommand;
        if let Some(unknown) = self.hotkeys.keys().find(|k| WindowCommand::from_key(k).is_none()) {
            let known: Vec<&str> = WindowCommand::ALL.iter().map(|c| c.key()).collect();
            return Err(format!("windows.hotkeys: no command “{unknown}” (try one of: {})", known.join(", ")));
        }
        let fallback = |c: WindowCommand| if self.default_hotkeys { c.default_hotkey().to_owned() } else { String::new() };
        Ok(WindowCommand::ALL
            .iter()
            .map(|&c| (c, self.hotkeys.get(c.key()).cloned().unwrap_or_else(|| fallback(c))))
            .filter(|(_, accel)| !accel.is_empty())
            .collect())
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ClipboardConfig {
    /// Keep a history of what you copy.
    pub enabled: bool,
    /// Opens Genie on the clipboard history.
    pub hotkey: String,
    /// Most entries kept; the oldest go first.
    pub max_items: usize,
    /// Entries older than this are dropped.
    pub keep_days: u32,
    /// Bundle ids of apps whose copies are never recorded, such as "com.bitwarden.desktop".
    pub ignore_apps: Vec<String>,
    /// Skip what apps mark as secret (password managers tag passwords and one-time codes).
    pub skip_concealed: bool,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: "cmd+shift+c".into(),
            max_items: 10_000,
            keep_days: 60,
            ignore_apps: Vec::new(),
            skip_concealed: false,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebConfig {
    /// Keyword of the engine used for the "Search the web" fallback row.
    pub default: String,
    /// Keep the built-in engines (g, ddg, gh, yt, w, maps) alongside `engines`.
    pub builtin_engines: bool,
    /// Extra or overriding engines by keyword: `{ rs = { name = "docs.rs", url = "https://docs.rs/releases/search?query=%s" } }`.
    /// Every keyword is also a prefix: typing it and a space enters that engine's search mode.
    pub engines: BTreeMap<String, SearchEngine>,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self { default: "g".into(), builtin_engines: true, engines: BTreeMap::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchEngine {
    pub name: String,
    /// `%s` is replaced with the encoded search terms.
    pub url: String,
}

/// The outcome of loading the config: always usable, with the error (if any) to show the user.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub config: Config,
    pub path: PathBuf,
    pub error: Option<String>,
}

/// `$XDG_CONFIG_HOME/genie`, else `~/.config/genie`.
pub fn config_dir() -> PathBuf {
    match std::env::var_os("XDG_CONFIG_HOME") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir).join("genie"),
        _ => home().join(".config/genie"),
    }
}

pub fn config_path() -> PathBuf {
    config_dir().join("init.lua")
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// `~/foo` → `$HOME/foo`.
pub fn expand_tilde(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => home().join(rest),
        None if path == "~" => home(),
        None => PathBuf::from(path),
    }
}

/// Load the user's config. A missing file gives defaults; a broken one gives defaults plus the error.
pub fn load() -> Loaded {
    let path = config_path();
    match std::fs::read_to_string(&path) {
        Ok(source) => match eval(&source, &path) {
            Ok(config) => Loaded { config, path, error: None },
            Err(err) => Loaded { config: Config::default(), path, error: Some(err) },
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            Loaded { config: Config::default(), path, error: None }
        }
        Err(err) => Loaded { config: Config::default(), error: Some(format!("{}: {err}", path.display())), path },
    }
}

const SETUP_KEY: &str = "genie.setup";

/// Run `source` as `init.lua` and return what it passed to `genie.setup`.
pub fn eval(source: &str, path: &Path) -> Result<Config, String> {
    eval_lua(source, path).map_err(|e| e.to_string())
}

fn eval_lua(source: &str, path: &Path) -> mlua::Result<Config> {
    let lua = Lua::new();
    // Config runs once and needs no JIT; keeping it off means no executable memory is ever
    // mapped, which the hardened runtime (required for notarization) would refuse.
    lua.load("if jit then jit.off() end").exec()?;
    let genie = lua.create_table()?;
    genie.set("version", env!("CARGO_PKG_VERSION"))?;
    genie.set(
        "setup",
        lua.create_function(|lua, opts: Table| lua.set_named_registry_value(SETUP_KEY, opts))?,
    )?;

    // `require("genie")` and the `genie` global are the same table; `require("x")` also finds
    // `<config dir>/lua/x.lua`, as in Neovim.
    let package: Table = lua.globals().get("package")?;
    let loaded: Table = package.get("loaded")?;
    loaded.set("genie", &genie)?;
    lua.globals().set("genie", &genie)?;
    if let Some(dir) = path.parent() {
        let lua_dir = dir.join("lua");
        let existing: String = package.get("path")?;
        package.set("path", format!("{0}/?.lua;{0}/?/init.lua;{existing}", lua_dir.display()))?;
    }

    lua.load(source).set_name(format!("@{}", path.display())).exec()?;

    match lua.named_registry_value::<mlua::Value>(SETUP_KEY)? {
        mlua::Value::Nil => Ok(Config::default()),
        opts => lua.from_value(opts),
    }
}

/// A setting value the welcome window writes into `init.lua`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    Str(String),
}

impl Value {
    fn lua(&self) -> String {
        match self {
            Self::Bool(b) => b.to_string(),
            // Lua reads Rust's `{:?}` escapes (\", \\, \n) the same way.
            Self::Str(s) => format!("{s:?}"),
        }
    }
}

/// Set a top-level `genie.setup { ... }` option in the user's `init.lua`, keeping everything
/// else (comments, other settings, formatting) as it is. Creates the file from the starter if
/// it doesn't exist. The edited file is checked to still load before it replaces the old one.
pub fn set_option(key: &str, value: &Value) -> Result<(), String> {
    let path = config_path();
    let source = match std::fs::read_to_string(&path) {
        Ok(source) => source,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => STARTER.to_owned(),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    let updated = set_option_in(&source, key, value)?;
    eval(&updated, &path).map_err(|err| format!("init.lua wouldn't load after setting {key}: {err}"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    // Write beside it, then rename: a crash mid-write never leaves a half-written config.
    let temp = path.with_extension("lua.tmp");
    std::fs::write(&temp, updated).map_err(|e| format!("{}: {e}", temp.display()))?;
    std::fs::rename(&temp, &path).map_err(|e| format!("{}: {e}", path.display()))
}

/// [`set_option`] on a string: replace the first `key = …` line, or add one right after the
/// line that opens `setup {`. `key` may name one table level, `"windows.enabled"`.
pub fn set_option_in(source: &str, key: &str, value: &Value) -> Result<String, String> {
    match key.split_once('.') {
        Some((table, field)) => set_nested(source, table, field, value),
        None => set_top_level(source, key, value),
    }
}

/// `table = { ... field = value ... }`, multi-line or on one line; the table is added if missing.
fn set_nested(source: &str, table: &str, field: &str, value: &Value) -> Result<String, String> {
    let mut lines: Vec<String> = source.lines().map(str::to_owned).collect();
    let opens = |line: &str| {
        let t = line.trim_start();
        t.strip_prefix(table).is_some_and(|rest| {
            let rest = rest.trim_start();
            rest.starts_with('=') && rest[1..].trim_start().starts_with('{')
        })
    };
    let Some(start) = lines.iter().position(|l| opens(l)) else {
        // No such table yet: add it, with just this field.
        let table_line = format!("{table} = {{ {field} = {} }}", value.lua());
        return set_top_level_raw(source, table, &table_line);
    };
    let assignment = format!("{field} = {}", value.lua());
    // On one line: `windows = { enabled = false, gap = 8 }`.
    if lines[start].contains('}') {
        let line = &lines[start];
        let open = line.find('{').unwrap_or(0);
        let inner = &line[open + 1..line.rfind('}').unwrap_or(line.len())];
        let mut parts: Vec<String> = inner.split(',').map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect();
        match parts.iter_mut().find(|p| p.split('=').next().is_some_and(|k| k.trim() == field)) {
            Some(part) => *part = assignment,
            None => parts.insert(0, assignment),
        }
        let tail = &line[line.rfind('}').map_or(line.len(), |i| i + 1)..];
        lines[start] = format!("{}{{ {} }}{tail}", &line[..open], parts.join(", "));
        return Ok(lines.join("\n") + "\n");
    }
    // Across lines: find `field =` at the table's own depth before it closes.
    let indent: String = lines[start].chars().take_while(|c| c.is_whitespace()).collect();
    let mut depth = 0i32;
    for i in start..lines.len() {
        let line = lines[i].clone();
        if i > start && depth == 1 {
            let t = line.trim_start();
            if t.strip_prefix(field).is_some_and(|rest| rest.trim_start().starts_with('=')) {
                let own: String = line.chars().take_while(|c| c.is_whitespace()).collect();
                lines[i] = format!("{own}{assignment},");
                return Ok(lines.join("\n") + "\n");
            }
        }
        let code = line.split("--").next().unwrap_or("");
        depth += code.matches('{').count() as i32 - code.matches('}').count() as i32;
        if depth <= 0 && i > start {
            break;
        }
    }
    lines.insert(start + 1, format!("{indent}  {assignment},"));
    Ok(lines.join("\n") + "\n")
}

fn set_top_level(source: &str, key: &str, value: &Value) -> Result<String, String> {
    let mut lines: Vec<String> = source.lines().map(str::to_owned).collect();
    let assignment = |line: &str| {
        let trimmed = line.trim_start();
        trimmed.strip_prefix(key).is_some_and(|rest| rest.trim_start().starts_with('='))
    };
    if let Some(line) = lines.iter_mut().find(|l| assignment(l)) {
        let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
        *line = format!("{indent}{key} = {},", value.lua());
        return Ok(lines.join("\n") + "\n");
    }
    set_top_level_raw(source, key, &format!("{key} = {}", value.lua()))
}

/// Add `line` (an assignment) right after the line that opens `setup {`.
fn set_top_level_raw(source: &str, key: &str, line: &str) -> Result<String, String> {
    let mut lines: Vec<String> = source.lines().map(str::to_owned).collect();
    let opens_setup = |l: &String| {
        let squeezed: String = l.chars().filter(|c| !c.is_whitespace()).collect();
        !squeezed.starts_with("--") && (squeezed.contains("setup{") || squeezed.contains("setup({"))
    };
    let Some(at) = lines.iter().position(opens_setup) else {
        return Err(format!("couldn't find `genie.setup {{` in init.lua; add `{line}` there (for {key})"));
    };
    lines.insert(at + 1, format!("  {line},"));
    Ok(lines.join("\n") + "\n")
}

/// Written by "Edit Genie Config" when no `init.lua` exists yet.
pub const STARTER: &str = include_str!("../../../examples/init.lua");

#[cfg(test)]
mod tests {
    use super::*;

    fn eval_str(src: &str) -> Result<Config, String> {
        eval(src, Path::new("/tmp/genie-test/init.lua"))
    }

    #[test]
    fn empty_file_is_defaults() {
        let config = eval_str("").unwrap();
        assert_eq!(config.hotkey, "cmd+shift+space");
        assert!(config.menubar);
    }

    #[test]
    fn setup_overrides_and_merges() {
        let config = eval_str(
            r#"
            local genie = require("genie")
            genie.setup {
              hotkey = "alt+space",
              menubar = false,
              web = { default = "ddg", engines = { rs = { name = "docs.rs", url = "https://docs.rs/releases/search?query=%s" } } },
            }
            "#,
        )
        .unwrap();
        assert_eq!(config.hotkey, "alt+space");
        assert!(!config.menubar);
        assert!(config.launch_at_login);
        assert_eq!(config.max_results, 8);
        assert_eq!(config.web.default, "ddg");
        assert!(config.web.builtin_engines);
        assert_eq!(config.web.engines["rs"].name, "docs.rs");
    }

    #[test]
    fn history_defaults_and_overrides() {
        let config = eval_str("genie.setup {}").unwrap();
        assert!(config.history.enabled && config.history.save);
        assert_eq!((config.history.prefix.as_str(), config.history.restore_within), ("!", 0));
        let config = eval_str("genie.setup { history = { prefix = \"h\", save = false, restore_within = 300 } }").unwrap();
        assert_eq!(config.history.prefix, "h");
        assert!(!config.history.save && config.history.enabled);
        assert_eq!(config.history.restore_within, 300);
    }

    #[test]
    fn typos_and_lua_errors_are_reported() {
        let err = eval_str("genie.setup { menu_bar = false }").unwrap_err();
        assert!(err.contains("menu_bar"), "{err}");
        let err = eval_str("genie.setup {").unwrap_err();
        assert!(err.contains("init.lua"), "{err}");
    }

    #[test]
    fn set_option_replaces_or_adds_one_line() {
        let source = "local genie = require(\"genie\")\ngenie.setup {\n  -- toggle\n  hotkey = \"cmd+shift+space\",\n  menubar = true,\n}\n";
        let updated = set_option_in(source, "hotkey", &Value::Str("cmd+space".into())).unwrap();
        assert!(updated.contains("  hotkey = \"cmd+space\","), "{updated}");
        assert!(updated.contains("  -- toggle\n"), "comments stay");
        let config = eval_str(&updated).unwrap();
        assert_eq!(config.hotkey, "cmd+space");

        let updated = set_option_in(&updated, "launch_at_login", &Value::Bool(false)).unwrap();
        let config = eval_str(&updated).unwrap();
        assert!(!config.launch_at_login);
        assert!(config.menubar);

        assert!(set_option_in("print(1)\n", "menubar", &Value::Bool(false)).is_err());
    }

    #[test]
    fn set_option_edits_nested_tables() {
        let multi = "genie.setup {\n  windows = {\n    enabled = false,\n    hotkeys = { left_half = \"ctrl+h\" },\n  },\n}\n";
        let updated = set_option_in(multi, "windows.enabled", &Value::Bool(true)).unwrap();
        assert!(eval_str(&updated).unwrap().windows.enabled, "{updated}");
        assert!(updated.contains("left_half"), "other fields stay");

        let one_line = "genie.setup {\n  windows = { gap = 8 },\n}\n";
        let updated = set_option_in(one_line, "windows.enabled", &Value::Bool(true)).unwrap();
        let config = eval_str(&updated).unwrap();
        assert!(config.windows.enabled && config.windows.gap == 8.0, "{updated}");

        let missing = "genie.setup {\n  menubar = true,\n}\n";
        let updated = set_option_in(missing, "windows.enabled", &Value::Bool(true)).unwrap();
        assert!(eval_str(&updated).unwrap().windows.enabled, "{updated}");
    }

    #[test]
    fn set_option_edits_the_starter() {
        let updated = set_option_in(STARTER, "menubar", &Value::Bool(false)).unwrap();
        assert!(!eval_str(&updated).unwrap().menubar);
    }

    #[test]
    fn window_bindings_merge_over_rectangle_defaults() {
        let config = eval_str(r#"genie.setup { windows = { enabled = true, hotkeys = { left_half = "ctrl+alt+h", restore = "" } } }"#).unwrap();
        assert!(config.windows.enabled);
        let bindings = config.windows.bindings().unwrap();
        let get = |key: &str| bindings.iter().find(|(c, _)| c.key() == key).map(|(_, a)| a.as_str());
        assert_eq!(get("left_half"), Some("ctrl+alt+h"));
        assert_eq!(get("right_half"), Some("ctrl+alt+right"));
        assert_eq!(get("restore"), None, "\"\" turns a shortcut off");
        let only = eval_str(r#"genie.setup { windows = { default_hotkeys = false, hotkeys = { maximize = "alt+cmd+f" } } }"#).unwrap();
        let only = only.windows.bindings().unwrap();
        assert_eq!(only.len(), 1, "only the listed shortcut: {only:?}");
        let typo = eval_str(r#"genie.setup { windows = { hotkeys = { left_halve = "ctrl+h" } } }"#).unwrap();
        assert!(typo.windows.bindings().unwrap_err().contains("left_halve"));
    }

    #[test]
    fn starter_config_is_valid() {
        eval_str(STARTER).unwrap();
    }
}
