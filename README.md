# Genie

A fast, Apple-like launcher for macOS: apps, files, a calculator, web search, system commands
and clipboard history under one hotkey, configured in Lua. Built in Rust with [Rune](https://github.com/anomalyco/rune).

```sh
brew install --cask hansbala/tap/genie
```

Homebrew asks once whether to trust the cask; answer `y`. (In scripts, run
`brew trust --cask hansbala/tap/genie` first.)

Press **⌘Space** or **⌘⇧Space** (you pick on first launch), and **⌘⇧C** for clipboard history.

## Config

`~/.config/genie/init.lua` (or `$XDG_CONFIG_HOME/genie/init.lua`). Search "Edit Genie Config" to
create a commented starter, or see [`examples/init.lua`](examples/init.lua):

```lua
require("genie").setup {
  hotkey = "cmd+shift+space",
  menubar = true,
  launch_at_login = true,
  web = { default = "g", engines = { rs = { name = "docs.rs", url = "https://docs.rs/releases/search?query=%s" } } },
}
```

## Development

```sh
cargo run                     # run from source
cargo test --workspace
scripts/try-local.sh          # bundle and run in place of the installed app
```

Releases: see [RELEASING.md](RELEASING.md).
