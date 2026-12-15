<p align="center">
  <img src="assets/icon-1024.png" width="128" alt="Genie icon">
</p>

<h1 align="center">Genie</h1>

<p align="center">
  <b>Everything on your Mac, one shortcut away.</b><br>
  A fast, native launcher for macOS: apps, files, math, the web, system commands and clipboard history.
</p>

<p align="center">
  <a href="https://github.com/hansbala/genie/releases/latest"><img src="https://img.shields.io/github/v/release/hansbala/genie?label=release&color=5e5ce6" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/macOS-14%2B-black?logo=apple" alt="macOS 14 or later">
  <img src="https://img.shields.io/badge/Apple%20Silicon-native-black" alt="Apple Silicon">
  <img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license">
</p>

<p align="center">
  <img src="docs/images/search.jpg" width="640" alt="Genie searching apps">
</p>

## Install

```sh
brew install --cask hansbala/tap/genie
```

Homebrew asks once whether to trust the cask: answer `y`. Genie opens a short welcome that
sets your shortcut and permissions, then lives in your menu bar.

## What it does

**Find anything.** Apps, files and folders as you type, ranked so the right one is first.
Type a path like `~/Desktop/` or `/Applications/` to browse folders live, and ⇥ to drill in.

**Clipboard history.** <kbd>⌘</kbd><kbd>⇧</kbd><kbd>C</kbd> brings back everything you copied,
including text, images and files, with fuzzy search and a preview. ↩ pastes it straight into the app
you're using.

**Calculate.** Sums, percentages and unit conversions appear as you type: `15% of 80`,
`5 km to mi`, `2 hours 30 minutes in minutes`.

**Emoji.** Type `:` and a word (`:party`, `:+1`) for a grid of emoji. ↩ pastes it where
you're typing, and your recent ones come first.

**Go links.** `go/prs`, `go/logs`, `go/standup`: short names for long URLs, with arguments
(`go/prs/bradfitz`). Kept in a Lua file you control, so private links can stay private.
**Create Go Link** fills in the URL from your browser, and a Tailscale
[golink](https://github.com/tailscale/golink) server's links show up beside yours.

**Search the web.** Type `g` and a space for Google, `gh` for GitHub, `yt` for YouTube, `w` for
Wikipedia, or add your own.

**Snap windows.** Halves, quarters, thirds, maximize, center and next display, with
Rectangle's shortcuts (<kbd>⌃</kbd><kbd>⌥</kbd> + arrows). Turn it on in the welcome window.

**Control your Mac.** Lock, sleep, screen saver, restart, shut down and log out, all by name.

**Pick up where you left off.** <kbd>↑</kbd> in an empty search brings back what you typed
before, and `!` searches it. Reopen Genie within 5 minutes and your last search is still there.

**Native and private.** Written in Rust and drawn with Liquid Glass. It follows light and dark
mode and your accent colour. Your clipboard history and searches never leave your Mac.

<p align="center">
  <img src="docs/images/clipboard.jpg" width="49%" alt="Clipboard history with preview">
  <img src="docs/images/paths.jpg" width="49%" alt="Browsing /Applications">
</p>
<p align="center">
  <img src="docs/images/calculator.jpg" width="49%" alt="Unit conversion">
  <img src="docs/images/welcome.jpg" width="49%" alt="The welcome window">
</p>

## Keys

| Key | Does |
| --- | --- |
| <kbd>⌘</kbd><kbd>Space</kbd> or <kbd>⌘</kbd><kbd>⇧</kbd><kbd>Space</kbd> | Open Genie (you choose on first launch) |
| <kbd>⌘</kbd><kbd>⇧</kbd><kbd>C</kbd> | Clipboard history |
| <kbd>↩</kbd> | Open, or paste a clipboard entry |
| <kbd>⌘</kbd><kbd>↩</kbd> | Show in Finder (copy, in the clipboard) |
| <kbd>⇧</kbd><kbd>⇧</kbd> | Quick Look the selected file or image |
| <kbd>⇥</kbd> / <kbd>⇧</kbd><kbd>⇥</kbd> | Into / out of a folder while browsing a path |
| <kbd>⌃</kbd><kbd>⌥</kbd><kbd>←</kbd> <kbd>→</kbd> <kbd>↑</kbd> <kbd>↓</kbd> | Window halves (when window management is on) |
| <kbd>:</kbd> | Emoji picker (↩ pastes, <kbd>⌘</kbd><kbd>↩</kbd> copies) |
| <kbd>↑</kbd> (empty search), <kbd>⌘</kbd><kbd>↑</kbd> <kbd>⌘</kbd><kbd>↓</kbd> | Step through past searches (`!` searches them) |
| <kbd>⌘</kbd><kbd>1</kbd>–<kbd>9</kbd> | Pick a result directly |
| <kbd>Esc</kbd> | Leave a mode, then close |

## Make it yours

Genie is configured in Lua, in `~/.config/genie/init.lua`. Search **Edit Genie Config** to
open a commented starter, then **Reload Genie Config** to apply changes.

```lua
require("genie").setup {
  hotkey = "cmd+space",
  menubar = true,
  launch_at_login = true,

  clipboard = { hotkey = "cmd+shift+c", max_items = 10000, keep_days = 60 },

  files = { dirs = { "~" }, exclude = { "Archive" } },

  web = {
    default = "g",
    engines = {
      rs = { name = "docs.rs", url = "https://docs.rs/releases/search?query=%s" },
    },
  },
}
```

Every option is documented in [docs/CONFIGURATION.md](docs/CONFIGURATION.md), and the starter
[`examples/init.lua`](examples/init.lua) has comments for each.

## Set up with an AI agent

Genie is configured entirely in plain files, so an AI coding agent (Claude Code, Codex, Cursor,
opencode, …) can set it up for you. Copy this prompt, change the parts in `<…>`, and give it to
your agent:

```text
Read https://github.com/hansbala/genie/blob/main/docs/CONFIGURATION.md, the full reference
for Genie's configuration.

Then set up my Genie config in ~/.config/genie/init.lua:
- <use ⌘Space to open Genie>
- <turn on window management with my Rectangle shortcuts from ~/path/to/rectangle/config.json>
- <add go links for my GitHub PRs and our Grafana logs to ~/path/to/private/golinks.lua>

Keep my existing settings and comments, and check that every Lua file you touch parses.
When you're done, tell me to run "Reload Genie Config" in Genie.
```

Good to know when an agent does this:

- `init.lua` is the only settings file; go links live in the file(s) named by `golinks`.
- Unknown keys are errors, which makes mistakes visible: after Reload Genie Config, a broken
  config shows its error as the first row in Genie.
- Leave `~/Library/Application Support/com.hansbala.genie/` alone; it's Genie's state.
- If your dotfiles use GNU Stow, keep Genie's files at `genie/.config/genie/` in the dotfiles repo.

## Development

Built in Rust with [Rune](https://github.com/anomalyco/rune). See
[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md) to build, test and run it from source, and
[docs/RELEASING.md](docs/RELEASING.md) for how releases are signed and published.

## License

MIT. Third-party icons and their licenses: [docs/THIRD_PARTY_NOTICES.md](docs/THIRD_PARTY_NOTICES.md).
