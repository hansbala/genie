//! `~/.config/genie/init.lua` (or `$XDG_CONFIG_HOME/genie/init.lua`).
//!
//! The file is plain Lua: it calls `require("genie").setup { ... }` with a table that maps onto
//! [`Config`]. Unknown keys are errors, so typos don't fail silently. Without a file, defaults apply.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mlua::{Lua, LuaSerdeExt, Table, Value};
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

    match lua.named_registry_value::<Value>(SETUP_KEY)? {
        Value::Nil => Ok(Config::default()),
        opts => lua.from_value(opts),
    }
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
    fn starter_config_is_valid() {
        eval_str(STARTER).unwrap();
    }
}
