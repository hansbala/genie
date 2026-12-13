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

  web = {
    -- Keyword of the engine for the "Search … for" row under every query.
    default = "g",
    -- Built in: g (Google), ddg, gh (GitHub), yt, w (Wikipedia), maps.
    builtin_engines = true,
    -- Type "rs serde" to search docs.rs. %s is replaced with the search terms.
    engines = {
      rs = { name = "docs.rs", url = "https://docs.rs/releases/search?query=%s" },
    },
  },
}
