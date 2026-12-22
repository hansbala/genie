# Configuring Genie

Everything Genie does is set in plain files you can keep in your dotfiles. This page is the full
reference: where the files are, every option with its default, the go links format, and the state
Genie keeps for itself. It's written so a person or an AI agent can read it once and change
anything correctly.

## Files

| Path | What it is | Who edits it |
| --- | --- | --- |
| `~/.config/genie/init.lua` | Settings (`$XDG_CONFIG_HOME/genie/init.lua` if that's set) | You. The welcome window also changes a few keys in place (see below). |
| `~/.config/genie/golinks.lua` | Go links (default location; the `golinks` setting can point elsewhere) | You, and Genie's Create/Edit Go Link form |
| `~/Library/Application Support/com.hansbala.genie/` | State: clipboard history (`clipboard.db`, `clipboard-images/`), query history (`history.db`), recent emoji, first-run marker, instance lock | Genie only. Don't edit; deleting it resets that state. |
| `~/Library/LaunchAgents/com.hansbala.genie.plist` | Open at login | Genie, from `launch_at_login` |

`~/.config/genie/` may be a symlink (for example, managed by GNU Stow); Genie follows it and
edits files inside it in place.

## How changes apply

- `init.lua`: search **Reload Genie Config** in Genie (it restarts Genie with the new settings).
- Go links files: picked up automatically the next time Genie opens. No reload needed.
- The welcome window (search **Welcome to Genie**) applies its switches at once and writes them into
  `init.lua`: `hotkey`, `menubar`, `launch_at_login` and `windows.enabled`. It changes just that
  line and keeps everything else, including comments.
- A broken `init.lua` doesn't stop Genie: it starts with defaults and shows the error as the first
  row when you open it.

## `init.lua`

`init.lua` is Lua. It calls `setup` once with a table. Every key is optional; an unknown key is an
error, so typos are caught.

```lua
local genie = require("genie")

genie.setup {
  hotkey = "cmd+space",
  -- …
}
```

`init.lua` can `require` your own modules from `~/.config/genie/lua/`.

### Shortcut syntax

Shortcuts are written like `"cmd+shift+space"`: modifiers `cmd`, `ctrl`, `alt` (Option), `shift`,
then one key: a letter or digit, `space`, `enter`, `tab`, `escape`, `backspace`, `delete`, `left`,
`right`, `up`, `down`, `home`, `end`, `pageup`, `pagedown`, `minus`, `equal`, `comma`, `period`,
`slash`, `semicolon`, `quote`, `f1`–`f24`. `""` means none.

### Options

| Key | Type | Default | What it does |
| --- | --- | --- | --- |
| `hotkey` | shortcut | `"cmd+shift+space"` | Opens Genie. `"cmd+space"` needs Spotlight's shortcut turned off (the welcome window walks you through it). |
| `menubar` | bool | `true` | Show the lamp icon in the menu bar. |
| `launch_at_login` | bool | `true` | Start Genie when you log in. |
| `max_results` | number | `8` | Most rows in a normal search. |
| `apps.dirs` | list of paths | `{}` | Extra folders to search for `.app` bundles, besides `/Applications`, `/System/Applications` and `~/Applications`. |
| `settings.enabled` | bool | `true` | Search System Settings: its pages ("Login Items", "Battery") and what's on them ("Open at Login", "Full Disk Access"). |
| `files.enabled` | bool | `true` | Search files and folders (Spotlight's index). |
| `files.dirs` | list of paths | `{ "~" }` | Folders searched, recursively. |
| `files.exclude` | list of names | `{}` | Folder or file names left out anywhere in a path. Hidden folders, `~/Library`, `node_modules`, `target`, `build`, `dist`, `Pods`, `SourcePackages` and `DerivedData` are always left out. |
| `files.max_results` | number | `5` | Most file rows per search. |
| `web.default` | keyword | `"g"` | Engine for the "Search … for" row under every search. |
| `web.builtin_engines` | bool | `true` | Keep the built-in engines: `g` Google, `ddg` DuckDuckGo, `gh` GitHub, `yt` YouTube, `w` Wikipedia, `maps` Apple Maps. |
| `web.engines` | table | `{}` | Your engines by keyword: `{ rs = { name = "docs.rs", url = "https://docs.rs/releases/search?query=%s" } }`. `%s` is the search terms. Each keyword is a prefix: type it and a space to search that engine. |
| `clipboard.enabled` | bool | `true` | Keep a clipboard history (text, images, files; on this Mac only). |
| `clipboard.hotkey` | shortcut | `"cmd+shift+c"` | Opens the clipboard history. Typing `clip` and a space in Genie does too. |
| `clipboard.max_items` | number | `10000` | Most entries kept. |
| `clipboard.keep_days` | number | `60` | Entries older than this are dropped. |
| `clipboard.ignore_apps` | list of bundle ids | `{}` | Apps whose copies are never kept, e.g. `{ "com.bitwarden.desktop" }`. |
| `clipboard.skip_concealed` | bool | `false` | Skip what password managers mark as secret. |
| `windows.enabled` | bool | `false` | Window management (snap windows with shortcuts and commands). |
| `windows.gap` | number | `0` | Points between snapped windows and screen edges. |
| `windows.cycle` | bool | `true` | Pressing a half shortcut again cycles its width ½ → ⅔ → ⅓. |
| `windows.default_hotkeys` | bool | `true` | Start from Rectangle's shortcuts. `false`: only the ones in `windows.hotkeys`. |
| `windows.hotkeys` | table | `{}` | Shortcuts by command (below), over the defaults; `""` turns one off. |
| `emoji.prefix` | text | `":"` | Opens the emoji picker. A symbol works on its own (`:fire`); a word needs a space (`em fire`). |
| `emoji.skin_tone` | text | `"default"` | `"default"`, `"light"`, `"medium-light"`, `"medium"`, `"medium-dark"` or `"dark"`. |
| `emoji.hotkey` | shortcut | `""` | Opens the emoji picker. `"ctrl+cmd+space"` takes over from macOS's Emoji & Symbols viewer. |
| `history.enabled` | bool | `true` | Remember what you type: <kbd>↑</kbd> in an empty search (or <kbd>⌘</kbd><kbd>↑</kbd> / <kbd>⌘</kbd><kbd>↓</kbd> any time) steps through past searches, and `history.prefix` (`!`) searches them. Clipboard searches are never recorded. **Clear Query History** forgets them. |
| `history.save` | bool | `true` | Keep the history across restarts, in `history.db` (readable only by you). `false`: in memory until Genie quits. |
| `history.restore_within` | number | `0` | Reopening Genie within this many seconds brings back your last search, selected, so typing replaces it (`300` = 5 minutes). `0` always opens empty. |
| `history.max_items` | number | `200` | Most past searches kept. |
| `history.prefix` | text | `"!"` | Searches past searches. A symbol works on its own (`!rust`); a word needs a space (`h rust`). `""` turns it off. |
| `golinks` | path or URL, or a list of them | `"~/.config/genie/golinks.lua"` | Go links files, and Tailscale golink servers (`"http://go"`) (below). New links are saved to the first file listed; missing files are skipped. |

### Window commands

For `windows.hotkeys`, with Rectangle's default shortcut:

| Command | Default | Command | Default |
| --- | --- | --- | --- |
| `left_half` | `ctrl+alt+left` | `first_two_thirds` | `ctrl+alt+e` |
| `right_half` | `ctrl+alt+right` | `last_two_thirds` | `ctrl+alt+t` |
| `top_half` | `ctrl+alt+up` | `maximize` | `ctrl+alt+enter` |
| `bottom_half` | `ctrl+alt+down` | `almost_maximize` | none |
| `top_left` | `ctrl+alt+u` | `maximize_height` | `ctrl+alt+shift+up` |
| `top_right` | `ctrl+alt+i` | `smaller` | `ctrl+alt+minus` |
| `bottom_left` | `ctrl+alt+j` | `larger` | `ctrl+alt+equal` |
| `bottom_right` | `ctrl+alt+k` | `center` | `ctrl+alt+c` |
| `first_third` | `ctrl+alt+d` | `restore` | `ctrl+alt+backspace` |
| `center_third` | `ctrl+alt+f` | `next_display` | `ctrl+alt+cmd+right` |
| `last_third` | `ctrl+alt+g` | `previous_display` | `ctrl+alt+cmd+left` |

Quit Rectangle before turning this on: it uses the same shortcuts.

## Go links

Type `go/` in Genie to list your links; `go/name` opens one in your default browser. Links live in
Lua files that return a table, so you can keep private ones out of your public dotfiles:

```lua
-- init.lua
genie.setup { golinks = "~/workspace/dotfiles-private/golinks.lua" }
-- or several: genie.setup { golinks = { "~/private/golinks.lua", "~/work/golinks.lua" } }
```

```lua
-- golinks.lua
return {
  standup = "https://meet.google.com/abc-defg-hij",
  prs = "https://github.com/pulls?q=is:open+is:pr+review-requested:{path:@me}",
  logs = { url = "https://grafana.example.com/explore?query={query}", notes = "Production logs" },
  ["team/oncall"] = { url = "https://pagerduty.example.com/schedules/{1:platform}" },
  jira = function(path) return "https://acme.atlassian.net/browse/" .. path:upper() end,
}
```

- **Values**: a URL template; a table with `url` and optional `notes`; or a Lua function that gets
  the rest of the input as a string and returns the URL.
- **Names** ignore case, `-` and `_` (`go/Eng-Handbook` = `go/enghandbook`) and may contain `/`.
  The longest name that starts the input wins: `go/team/oncall/infra` is link `team/oncall` with
  `infra` left over. Names that aren't plain identifiers need brackets: `["team/oncall"]`.
- **Templates**: what follows the name fills the placeholders.

  | Placeholder | Becomes | `go/prs/bradfitz` |
  | --- | --- | --- |
  | `{path}` | the rest, path-escaped (keeps `/`) | `bradfitz` |
  | `{query}` | the rest, query-escaped | `bradfitz` |
  | `{1}`, `{2}`, … | one segment each | `{1}` → `bradfitz` |
  | `{name:default}` | the default when nothing follows | `go/prs` with `{path:@me}` → `@me` |

  A URL with no placeholder gets the rest appended as a path: `code = "https://github.com/me/repo"`
  makes `go/code/src` → `https://github.com/me/repo/src`.
- **In Genie**: ↩ opens, ⌘↩ copies the URL, ⇥ adds arguments, ⌘E edits, ⌘⌫ deletes (press twice).
  `go/name+` shows where a link points. **Create Go Link** (or `go/newname` → ↩) opens a form,
  with the URL filled from your front browser tab (Safari, Chrome, Arc, Brave, Edge, Vivaldi).
- **Saving**: the form writes one line per link into the first `golinks` file, sorted, keeping your
  comments, other entries and functions. Links written as functions are edited by hand.
- **Later files win**: with several files, a name in a later one overrides an earlier one.

### Tailscale golink

If your tailnet runs [golink](https://github.com/tailscale/golink), list it in `golinks` and its
links show up in Genie beside yours, with full search (names, owners, targets):

```lua
genie.setup { golinks = { "http://go", "~/workspace/dotfiles-private/golinks.lua" } }
```

- Genie reads the server's `/.export` in the background (when it starts, and when you open it if
  the copy is over 5 minutes old) and keeps a copy, so team links stay searchable off the tailnet.
- Team links open through the server (`http://go/prs/bradfitz`), so its Go templates, `.User`
  and query parameters work exactly as in a browser. Typing arguments shows the URL the server
  redirects to; ⌘↩ copies that URL.
- They're listed under **Tailscale**. ⌘E opens a link's page on golink, where golink's owner rules
  decide who may edit it. New links still go to your first file.
- Order matters as with files: here your own `golinks.lua` comes last, so its links win over the
  team's when names clash. A name Genie doesn't know offers "Open on http://go", in case it's
  newer than Genie's copy.
- Any golink address works, such as `"https://go.example.ts.net"`.

## Permissions

| Permission | Used for | Asked |
| --- | --- | --- |
| Accessibility | Pasting clipboard entries and emoji into other apps (⌘V), moving windows | First use, or the welcome window |
| Full Disk Access | Optional: file search in protected folders (Desktop, Documents, iCloud Drive, other drives) | The welcome window |
| Automation | Restart / Shut Down / Log Out dialogs; reading the front browser tab for Create Go Link | First use |

Manage them in System Settings › Privacy & Security.

## Troubleshooting

- **A setting didn't apply**: run Reload Genie Config. If the first row says "Config error", it
  names the line.
- **A shortcut does nothing**: another app may hold it. Genie shows a warning row naming it
  when it can tell (Spotlight, Rectangle).
- **Seeing Genie's messages**: quit Genie, then run `/Applications/Genie.app/Contents/MacOS/genie`
  in a terminal; it prints what it loads and any problems there.
