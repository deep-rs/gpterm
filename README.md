# gpterm (Rust / dtk-gpui terminal)

English | [简体中文](README.zh_CN.md)

Repository: <https://github.com/deep-rs/gpterm>

gpterm is a terminal emulator written in Rust, built on
[GPUI Kit](https://crates.io/crates/gpui-kit) and `dtk-gpui` for Linux desktops
(DTK theming, DConfig and D-Bus integration).

DConfig application id: `org.velaos.term`.

## Features

- Terminal core: PTY, scrollback, search, mouse reporting, encoding selection,
  sz/rz upload and download;
- Tabs and split panes: tab reordering, detaching into a new window, merging
  across windows, overflow scrolling;
- Settings, themes and shortcuts: DTK-style settings dialog, built-in,
  dynamic and custom color schemes, shortcut recording, validation and
  conflict detection;
- Remote management, custom commands and the right-side plugin panel;
- D-Bus single instance with argument forwarding, `dsg-terminal-exec://`
  protocol;
- Quake window, window modes and geometry persistence;
- Session restore: tabs, split layout and each pane's working directory are
  saved on exit and reopened on the next launch
  (`advanced.window/restore_session=false` disables it);
- Chinese and English UI/CLI (Chinese by default);
- Optional herdr integration: statically linked `crates/herdr-plugin`; when
  enabled in settings, a non-closable herdr tab is appended. See
  [docs/herdr-integration.md](docs/herdr-integration.md).

## Dependencies

- Rust (stable toolchain)
- `dtk-gpui`: git dependency (`deep-rs/dtk-gpui`) declared in `Cargo.toml`
- System libraries (deb builds): see `Build-Depends` in `debian/control`

## Build and run

```bash
# development build (offline, locked)
cargo build --offline --locked

# run
cargo run --offline --locked

# tests
cargo test --offline --locked

# build the deb
dpkg-buildpackage -b -uc -us
```

> Build outputs such as `target/`, `debian/gpterm/` and `debian/.debhelper/`
> are excluded by `.gitignore`; do not commit them.

## Install

```bash
# Local artifacts live in the user's home, which apt's _apt user cannot read,
# so use dpkg instead of apt.
sudo dpkg -i ./gpterm_*_amd64.deb
sudo apt -f install                  # only when dependencies are missing
```

Launch with `gpterm`; the desktop entry is `gpterm.desktop` (launcher name
`gpterm`) and the application id is `org.velaos.term`.

## Command line

```text
-w, --work-directory <path>   set the working directory
-m, --window-mode <state>     normal | maximum | fullscreen | splitscreen
-e, --execute <command...>    run a command in the terminal
-C, --run-script <script>     run a script string in the terminal
-q, --quake-mode              start in quake mode
    --keep-open              keep the terminal open after the command exits
-h, --help / -v, --version
```

`-e` implies keep-open; `--help-all` prints the same output as `--help`.
An invalid `-m` value or a missing option value prints help and exits 0; an
unknown option writes to stderr and exits 1.

## Layout

```text
src/
  main.rs           entry point, window options
  app.rs            main window, tabs, splits, menus, dialogs
  terminal.rs       terminal view (alacritty_terminal + portable-pty)
  config.rs         settings and window state persistence
  settings_ui.rs    settings dialog rows and groups
  plugins.rs        right-side plugin panel (remote, commands, encoding)
  theme.rs          built-in themes and color schemes
  shortcuts.rs      shortcut configuration, validation and conflicts
  keys.rs           shortcut matching and key name normalization
  fonts.rs          font rules and metrics
  i18n.rs           Chinese/English catalogue and locale detection
  window.rs         window modes and geometry persistence
  session.rs        session restore (tabs, splits, pane directories)
  titles.rs         tab title placeholder expansion
  integration.rs    herdr integration settings and state
  single_instance.rs D-Bus single instance and argument forwarding
  quake.rs          quake window
  cli.rs            command line parsing
  icons.rs          icon assets
crates/herdr-plugin/  herdr integration library (statically linked)
assets/             color schemes, icons, DConfig, default config
debian/             deb packaging
docs/herdr-integration.md  herdr integration behavior and architecture
```

## License

GPL-3.0-or-later, see [LICENSE](LICENSE).
