# Developing Genie

## Setup

- macOS 14 or later on Apple Silicon, with the Xcode Command Line Tools (`xcode-select --install`).
- Rust via rustup (`brew install rustup`). The exact toolchain is pinned in `rust-toolchain.toml`
  to match [Rune](https://github.com/anomalyco/rune)'s, and rustup installs it on first build.

```sh
cargo run                                   # run from source
cargo test --workspace                      # unit tests
cargo clippy --workspace --all-targets -- -D warnings
scripts/try-local.sh                        # bundle and run in place of the installed app
```

The first build compiles Rune and takes a few minutes; later builds take seconds.

`cargo run` and the installed app share one config (`~/.config/genie/`) and one state folder, and
only one Genie runs at a time: quit the installed one first (search "Quit Genie"), or use
`scripts/try-local.sh`, which does that for you. Set `GENIE_SIGN_IDENTITY` to your Developer ID
so macOS keeps the permissions it granted the installed app.

## Layout

```
crates/genie-core/   everything that isn't UI (no Rune, fully unit-tested)
  config.rs          init.lua: loading (LuaJIT, JIT off), the options, safe in-place edits
  engine.rs          runs a query through the providers, ranks and groups the results
  item.rs            Item (a result row), Action (what picking it does), Icon
  providers/         apps, files (Spotlight), calc (fend), web, system commands, paths
  clipboard.rs       clipboard history (SQLite + PNG files)
  emoji.rs           emoji search, skin tones, recents (data: assets/emoji.tsv)
  golinks.rs         go links: templates, files, saving
  windows.rs         window management geometry
crates/genie/        the macOS app, drawn with Rune
  main.rs            app state (Genie), modes, hotkeys, startup
  view.rs            the launcher: search bar, results, clipboard and emoji views, go link form
  actions.rs         performs an Action (open, paste, copy, ...)
  welcome.rs         the welcome window; helper.rs, its "drag Genie in" card
  pasteboard.rs      clipboard watching and writing, ⌘V, Accessibility
  window_manager.rs  moving windows through the Accessibility API
  golink_ui.rs       the go/ list and the go link form
  system.rs          lock, sleep, restart, Quick Look, System Settings links
assets/              icons, emoji data
packaging/           Info.plist, entitlements, the Homebrew cask template
scripts/             bundle.sh, try-local.sh, set-signing-secrets.sh
```

How a search flows: each keystroke calls `Genie::query_changed` → `rerun`, which asks the
`Engine` (or a mode: clipboard, emoji, a search engine, go links) for `Item`s; `view.rs` draws them;
picking one hands its `Action` to `actions::run`. Background work (the app list, file search,
clipboard watching) runs on its own threads and calls back with `AppHandle::update`.

## Seeing the UI without clicking

Rune can render a window headless to a PNG, with a named scene setting up the state:

```sh
cargo run -- --snap /tmp/out.png --scene apps --size 720x480
cargo run -- --window welcome --snap /tmp/welcome.png --scene settings
cargo run -- --snap /tmp/out.png --scene emoji --theme light
```

Launcher scenes: `empty`, `apps`, `calc`, `web`, `google`, `system`, `power`, `files`,
`welcome`, `showcase`, `paths`, `paths-filter`, `windows`, `clipboard`, `clipboard-image`,
`emoji`, `emoji-search`, `golinks`, `golinks-args`, `golinks-missing`, `golinks-form`,
`golinks-taken`, `history`, `history-search`, `history-restore`, `clipboard-many`. Welcome window: `hello`, `shortcut`, `waiting`, `settings`, `done`. They're
listed in `main.rs` (`AppSpec::scenes`). Headless renders draw Liquid Glass as flat grey.

Memory: `GENIE_TEST_IMAGES=<folder of PNGs> cargo run -- --scene clipboard-images ...` puts
every PNG in the clipboard history; check the running process with `footprint <pid>`.

The README's screenshots (`docs/images/*.jpg`) are these scenes rendered over a grey backdrop
with default settings, so none of your own files or config show up. Regenerate them after UI
changes:

```sh
scripts/readme-screenshots.sh          # all of them
scripts/readme-screenshots.sh emoji    # one
```

## Conventions

- New behaviour that isn't drawing goes in `genie-core`, with tests.
- `unsafe` is denied except in the modules that call system frameworks (`system::lock`,
  `pasteboard`, `window_manager`); each block says why it's sound.
- Every Lua state runs with LuaJIT's compiler off: compiled code needs executable memory the
  hardened runtime refuses.
- No file I/O or subprocesses on the UI thread in per-keystroke paths; use a thread.
- Settings added to `init.lua` get a default, a line in `examples/init.lua`, and a row in
  [CONFIGURATION.md](CONFIGURATION.md).

## Releasing

Push a `v*` tag; CI builds, signs, notarizes, publishes and updates the Homebrew cask after an
approval. See [RELEASING.md](RELEASING.md).
