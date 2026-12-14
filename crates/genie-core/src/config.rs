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
    pub web: WebConfig,
    pub clipboard: ClipboardConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: "cmd+shift+space".into(),
            menubar: true,
            launch_at_login: true,
            max_results: 8,
            apps: AppsConfig::default(),
            files: FilesConfig::default(),
            web: WebConfig::default(),
            clipboard: ClipboardConfig::default(),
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
/// line that opens `setup {`.
pub fn set_option_in(source: &str, key: &str, value: &Value) -> Result<String, String> {
    let mut lines: Vec<String> = source.lines().map(str::to_owned).collect();
    let assignment = |line: &str| {
        let trimmed = line.trim_start();
        trimmed.strip_prefix(key).is_some_and(|rest| rest.trim_start().starts_with('='))
    };
    if let Some(line) = lines.iter_mut().find(|l| assignment(l)) {
        let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
        *line = format!("{indent}{key} = {},", value.lua());
    } else {
        let opens_setup = |line: &String| {
            let squeezed: String = line.chars().filter(|c| !c.is_whitespace()).collect();
            !squeezed.starts_with("--") && (squeezed.contains("setup{") || squeezed.contains("setup({"))
        };
        let Some(at) = lines.iter().position(opens_setup) else {
            return Err(format!("couldn't find `genie.setup {{` in init.lua; add `{key} = {}` there", value.lua()));
        };
        lines.insert(at + 1, format!("  {key} = {},", value.lua()));
    }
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
    fn set_option_edits_the_starter() {
        let updated = set_option_in(STARTER, "menubar", &Value::Bool(false)).unwrap();
        assert!(!eval_str(&updated).unwrap().menubar);
    }

    #[test]
    fn starter_config_is_valid() {
        eval_str(STARTER).unwrap();
    }
}
