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

## Features

### Find anything

Apps, files and folders as you type, ranked so the one you want is first. Type a few letters
and press <kbd>↩</kbd>.

<p align="center">
  <img src="docs/images/apps.jpg" width="620" alt="Genie finding Safari">
</p>

### Browse folders

Type a path like `~/Desktop/` or `/Applications/` to look through folders without opening
Finder. <kbd>⇥</kbd> goes into a folder, <kbd>⇧</kbd><kbd>⇥</kbd> back out, and
<kbd>⇧</kbd><kbd>⇧</kbd> previews the selected file with Quick Look.

<p align="center">
  <img src="docs/images/paths.jpg" width="620" alt="Browsing /Applications">
</p>

### Clipboard history

<kbd>⌘</kbd><kbd>⇧</kbd><kbd>C</kbd> brings back everything you copied: text, links, images
and files, with search and a preview. <kbd>↩</kbd> pastes it straight into the app you're
using. It never leaves your Mac.

<p align="center">
  <img src="docs/images/clipboard.jpg" width="620" alt="Clipboard history with an image preview">
</p>

### Calculate

Sums, percentages and unit conversions appear as you type: `15% of 80`, `5 km to mi`,
`2 hours 30 minutes in minutes`. <kbd>↩</kbd> copies the answer.

<p align="center">
  <img src="docs/images/calculator.jpg" width="620" alt="Converting kilometres to miles">
</p>

### Emoji

Type `:` and a word (`:party`, `:+1`) for a grid of emoji. <kbd>↩</kbd> pastes it where you're
typing, and your recent ones come first.

<p align="center">
  <img src="docs/images/emoji.jpg" width="620" alt="The emoji picker">
</p>

### Go links

`go/prs`, `go/logs`, `go/standup`: short names for long URLs, with arguments
(`go/prs/bradfitz`). They live in a Lua file you control, so private links stay private.
**Create Go Link** fills in the URL from your browser, and a Tailscale
[golink](https://github.com/tailscale/golink) server's links show up beside yours.

<p align="center">
  <img src="docs/images/golinks.jpg" width="620" alt="Go links">
</p>

### Search the web

Type `g` and a space for Google, `gh` for GitHub, `yt` for YouTube or `w` for Wikipedia, then
your search. Add any site that has a search URL.

<p align="center">
  <img src="docs/images/web.jpg" width="620" alt="Searching Google">
</p>

### Snap windows

Halves, quarters, thirds, maximize, center and next display, by name or with Rectangle's
shortcuts (<kbd>⌃</kbd><kbd>⌥</kbd> + arrows). Pressing a half again cycles its width
½ → ⅔ → ⅓. Turn it on in the welcome window.

<p align="center">
  <img src="docs/images/windows.jpg" width="620" alt="Window commands">
</p>

### Pick up where you left off

<kbd>↑</kbd> in an empty search brings back what you typed before, and `!` searches it. You can
also have Genie reopen on your last search, the way Spotlight does.

<p align="center">
  <img src="docs/images/history.jpg" width="620" alt="Searching past queries">
</p>

### Find any setting

Jump straight to a page of System Settings, or to what's on it: `login items`, `full disk
access`, `night shift`, `low power mode`. <kbd>↩</kbd> opens System Settings right there.

<p align="center">
  <img src="docs/images/settings.jpg" width="620" alt="Finding Login Items in System Settings">
</p>

### Control your Mac

Lock the screen, sleep, start the screen saver, restart, shut down or log out, all by name.

<p align="center">
  <img src="docs/images/system.jpg" width="620" alt="Lock Screen">
</p>

### Ready in a minute

A short welcome sets your shortcut, starts Genie at login and walks you through the two
permissions it can use. Written in Rust and drawn with Liquid Glass, it follows light and dark
mode and your accent colour.

<p align="center">
  <img src="docs/images/welcome.jpg" width="460" alt="The welcome window">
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
| <kbd>:</kbd> | Emoji picker (<kbd>↩</kbd> pastes, <kbd>⌘</kbd><kbd>↩</kbd> copies) |
| <kbd>↑</kbd> (empty search), <kbd>⌘</kbd><kbd>↑</kbd> <kbd>⌘</kbd><kbd>↓</kbd> | Step through past searches (`!` searches them) |
| <kbd>⌘</kbd><kbd>1</kbd>–<kbd>9</kbd> | Pick a result directly |
| <kbd>Esc</kbd> | Leave a mode, then close |

## Make it yours

Search **Edit Genie Config** in Genie to open a commented starter config, and **Reload Genie
Config** to apply your changes. Every option is in
[docs/CONFIGURATION.md](docs/CONFIGURATION.md).

## Set up with an AI agent

Genie is configured in plain files, so an AI coding agent (Claude Code, Codex, Cursor,
opencode, …) can set it up for you. Paste this into your agent:

```text
Help me set up Genie, a launcher for macOS. Its configuration is documented at
https://github.com/hansbala/genie/blob/main/docs/CONFIGURATION.md — read it first.

Then ask me what I'd like Genie to do (for example its shortcut, web searches, go links,
window management or clipboard history), and set that up in ~/.config/genie/init.lua.
Keep any settings and comments already there, and check that every Lua file you change
still parses. When you're done, tell me to run "Reload Genie Config" in Genie.
```

## License

MIT. Third-party icons and their licenses: [docs/THIRD_PARTY_NOTICES.md](docs/THIRD_PARTY_NOTICES.md).
