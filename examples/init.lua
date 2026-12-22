-- Genie config: ~/.config/genie/init.lua
-- Everything is optional; delete a line to get its default.
-- "Reload Genie Config" (search for it, or use the menu bar icon) applies changes.

local genie = require("genie")

genie.setup {
  -- Toggle the launcher. Examples: "cmd+space", "alt+space", "ctrl+shift+k".
  hotkey = "cmd+shift+space",

  -- Show the lamp icon in the menu bar. Genie never shows a Dock icon.
  menubar = true,

  -- Start Genie when you log in.
  launch_at_login = true,

  max_results = 8,

  apps = {
    -- Extra folders to search for .app bundles.
    dirs = {},
  },

  -- System Settings: its pages ("Login Items", "Battery") and what's on them ("Open at Login",
  -- "Full Disk Access", "Night Shift"). ↩ opens System Settings right there.
  settings = { enabled = true },

  -- Files and folders, from Spotlight's index. ↩ opens (folders open in Finder),
  -- ⌘↩ reveals in Finder, double-tap ⇧ previews with Quick Look.
  files = {
    enabled = true,
    dirs = { "~" },
    -- Folder or file names to leave out anywhere in a path. Hidden folders, ~/Library,
    -- node_modules, target, build, dist, Pods and DerivedData are always left out.
    exclude = {},
    max_results = 5,
  },

  -- Type a path ("/Applications/", "~/Desk") to browse folders: ↩ opens in Finder,
  -- ⇥ completes into the selected folder, ⇧⇥ goes up.

  -- Clipboard history: text, images and copied files, kept on this Mac only.
  -- ↩ pastes into the app you were using (needs Accessibility), ⌘↩ copies, ⌘⌫ deletes.
  -- Type "clip" and a space in Genie to get here too.
  clipboard = {
    enabled = true,
    hotkey = "cmd+shift+c",
    max_items = 10000,
    keep_days = 60,
    -- Bundle ids of apps whose copies are never kept, e.g. { "com.bitwarden.desktop" }.
    ignore_apps = {},
    -- Skip what password managers mark as secret (passwords, one-time codes).
    skip_concealed = false,
  },

  -- Go links: type go/ in Genie. Links live in their own Lua file (or a list of files; the first
  -- is where Create Go Link saves), so private ones can stay out of public dotfiles.
  -- golinks = "~/.config/genie/golinks.lua",
  -- A Tailscale golink server can be listed too, and its links are searchable beside yours:
  -- golinks = { "http://go", "~/workspace/dotfiles-private/golinks.lua" },

  -- Emoji picker: type the prefix (":fire", ":+1") and pick from the grid. ↩ pastes, ⌘↩ copies,
  -- ⌥↩ pastes the :shortcode:. A word as prefix needs a space after it ("em fire").
  emoji = {
    prefix = ":",
    -- "default", "light", "medium-light", "medium", "medium-dark" or "dark".
    skin_tone = "default",
    -- A shortcut that opens the picker too, e.g. "ctrl+cmd+space" (takes over from
    -- Edit › Emoji & Symbols). "" for none.
    hotkey = "",
  },

  -- Query history: ↑ in an empty search (or ⌘↑ / ⌘↓ any time) steps through what you typed
  -- before, and "!" searches it. Clipboard searches are never recorded. "Clear Query History"
  -- forgets it all.
  history = {
    enabled = true,
    -- Keep it across restarts (history.db in Genie's state folder, readable only by you).
    -- false keeps it in memory until Genie quits.
    save = true,
    -- Reopening Genie within this many seconds brings back your last search, selected, so
    -- typing replaces it (300 = 5 minutes). 0 always opens empty.
    restore_within = 0,
    max_items = 200,
    -- Typing this searches past searches ("!rust"). A word needs a space after it ("h rust");
    -- "" turns it off.
    prefix = "!",
  },

  -- Window management, with Rectangle's shortcuts (off until you turn it on; quit Rectangle
  -- first, it uses the same keys). Commands are searchable too: "Left Half", "Maximize", ...
  windows = {
    enabled = false,
    gap = 0,
    -- Pressing a half shortcut again cycles its width ½ → ⅔ → ⅓, as Rectangle does.
    cycle = true,
    -- false: bind only the shortcuts listed below, none of Rectangle's.
    default_hotkeys = true,
    -- Change any shortcut, or turn one off with "". Names: left_half, right_half, top_half,
    -- bottom_half, top_left, top_right, bottom_left, bottom_right, first_third, center_third,
    -- last_third, first_two_thirds, last_two_thirds, maximize, almost_maximize, maximize_height,
    -- smaller, larger, center, restore, next_display, previous_display.
    hotkeys = {
      -- left_half = "ctrl+alt+left",
    },
  },

  -- Search engines. Each keyword is also a prefix: type "g" and a space to enter Google mode,
  -- then everything you type searches Google. Backspace on an empty query or Esc leaves it.
  web = {
    -- Keyword of the engine for the "Search … for" row under every query.
    default = "g",
    -- Built in: g (Google), ddg, gh (GitHub), yt, w (Wikipedia), maps.
    builtin_engines = true,
    -- Add your own prefixes. %s is replaced with the search terms.
    engines = {
      rs = { name = "docs.rs", url = "https://docs.rs/releases/search?query=%s" },
      npm = { name = "npm", url = "https://www.npmjs.com/search?q=%s" },
    },
  },
}
