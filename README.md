<p align="center">
  <img src="assets/icon.png" width="96" alt="Reyminal">
</p>

<h1 align="center">Reyminal</h1>

<p align="center">
  A fast, lightweight terminal for Windows, macOS and Linux — written in Rust, idles at 0% CPU.
  <br>
  <b>English</b> · <a href="README.tr.md">Türkçe</a>
</p>

<p align="center">
  <a href="https://github.com/ahmetcdincer/reyminal/releases/latest"><img src="https://img.shields.io/github/v/release/ahmetcdincer/reyminal?label=download&color=d9a35e" alt="Download"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-2b2d31" alt="Windows | macOS | Linux">
  <img src="https://img.shields.io/badge/license-MIT-2b2d31" alt="MIT">
</p>

![Reyminal](docs/screenshots/en/main.png)

## Why

Modern terminals look great but often keep working in the background: polling git every few seconds,
spawning shells, redrawing when nothing changed. Reyminal only does work when something actually
happens — shell output, a key press, a file change reported by the OS.

| | |
|---|---|
| **Idle CPU** | 0 ms — no timers, no polling; redraws only on output or input |
| **Memory** | ~55 MB with one shell, ~70 MB with several (measured on Windows) |
| **Startup** | window in ~0.7 s |
| **Binary** | a single file (`.exe` on Windows, `Reyminal.app` on macOS, one binary on Linux), fonts and icons embedded |

## Features

- **Groups and tabs** — projects in the sidebar, their tabs on top. Colors, icons, pinning,
  drag & drop, rename, "reopen closed tab". Sessions are restored on start; only the active tab's
  shell is started, the rest stay asleep until you open them.
- **Split panes** — split right/down, drag dividers, zoom a pane to full size, move between panes.
- **Command palette** (`Ctrl+Shift+P`) — tabs, groups, commands, saved snippets and launch
  configurations in one search box.
- **AI assistant panel** — session info (folder, git branch, last command with exit code and time)
  and one-click **Summarize**: sends the tab's recent output to your local
  [Claude Code](https://claude.com/claude-code) (`claude -p`, tools disabled) and shows a summary,
  next steps and suggested commands. Runs only when you press the button.
- **Built for Claude Code** — `Ctrl+V` pastes screenshots from the clipboard as image files,
  `Shift+Enter` inserts a newline, copied files paste as quoted paths.
- **Built-in lightweight editor** — `Ctrl+click` a path in the terminal (`src/main.rs:12` works) to
  open it next to the terminal. Syntax colors, find, undo, comment toggle, line move; reloads when
  the file changes on disk.
- **Search the scrollback** (`Ctrl+Shift+F`), clickable links, mouse reporting, truecolor, CJK and
  emoji, box-drawing characters drawn pixel-perfect.
- **Command status** — ✓/✗ and duration after each command; a long command finishing in the
  background marks its tab (and flashes the taskbar on Windows).
- **Settings screen** — themes (dark/light/follow the system), accent color, transparency and blur,
  font, ligatures, cursor, pane dimming, and **UI zoom** for the whole window (`Ctrl+wheel`).
- **Customizable keyboard shortcuts** — click a shortcut, press new keys; conflicts are resolved
  for you.
- **Languages** — English, Türkçe, Deutsch. Picks your system language automatically
  (unknown languages fall back to English); change it under *Settings → General*.
- **Path completion** — type `cd D:/` (or `cd ~/` on macOS/Linux) and a list of folders opens under the cursor; Tab completes, ↑/↓ selects.
- **Output survives restarts** — each tab's output (with colors) comes back when you reopen Reyminal, so commands like `claude --resume …` stay on screen.
- **Git branch without polling** — read from `.git/HEAD` when the prompt is drawn, no extra processes.

<table>
  <tr>
    <td><img src="docs/screenshots/en/split.png" alt="Split panes and editor"></td>
    <td><img src="docs/screenshots/en/palette.png" alt="Command palette"></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/en/settings.png" alt="Settings"></td>
    <td><img src="docs/screenshots/en/keys.png" alt="Keyboard shortcuts"></td>
  </tr>
</table>

## Install

Download from [**Releases**](https://github.com/ahmetcdincer/reyminal/releases/latest). A new
release is built automatically from every push to `main`.

- **Windows 10/11** — `reyminal-vX.Y.Z-windows-x64.exe` (or the `.zip`). Just run it: no installer,
  no admin rights.
- **macOS 11+** (Apple Silicon and Intel) — `reyminal-vX.Y.Z-macos-universal.zip`. Unzip and move
  `Reyminal.app` to *Applications*. The app is not notarized by Apple, so the first time
  **right-click → Open → Open** (or run `xattr -dr com.apple.quarantine /Applications/Reyminal.app`).
- **Linux x64** (X11 and Wayland) — `reyminal-vX.Y.Z-linux-x64.tar.gz`. Extract and run
  `./install.sh` to put it in `~/.local/bin` and your app menu (`./install.sh --uninstall` removes it).
  Needs a Vulkan-capable GPU driver.

Shell integration (current folder, command duration, notifications, completion) works with
PowerShell on Windows and bash, zsh and fish on macOS/Linux — your own rc files are still loaded.
On macOS, shortcuts use `Cmd` instead of `Ctrl`.

```
reyminal [folder] [-e command...]
```

Opens `folder` as a group (or the last session), and optionally runs a command in the first tab.

## Keyboard shortcuts

All of these can be changed in *Settings → Keyboard shortcuts*. On macOS the defaults use `Cmd`
where the table says `Ctrl` (except `Ctrl+Tab`), and `Option` for `Alt`; `Cmd+Q` quits.

| Shortcut | Action |
|---|---|
| `Ctrl+Shift+P` | Command palette |
| `Ctrl+Shift+T` / `Ctrl+Shift+W` | New tab / close pane |
| `Ctrl+Shift+N` | New group |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous tab |
| `Ctrl+Shift+↓` / `↑` | Next / previous group |
| `Ctrl+1`…`8`, `Ctrl+9` | Go to tab, last tab |
| `Ctrl+Shift+D` / `Ctrl+Shift+E` | Split right / down |
| `Ctrl+Shift+Enter` | Zoom pane |
| `Ctrl+Alt+←` / `→` | Previous / next pane |
| `Ctrl+Shift+O` | Find file in this folder |
| `Ctrl+Shift+F` | Search terminal output |
| `Ctrl+Shift+B` / `Ctrl+Shift+A` | Toggle sidebar / AI panel |
| `Ctrl+,` | Settings |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0`, `Ctrl+wheel` | UI zoom |

In the terminal: `Ctrl+C` copies when there is a selection (otherwise sends ^C), `Ctrl+V` pastes
(text, files or images), right-click copies or pastes, `Ctrl+click` opens links and files. On macOS `Cmd+C` / `Cmd+V` copy and
paste, and `Ctrl+C` always sends ^C.

## Configuration

Everything in the settings screen is stored in `config.toml` — `%APPDATA%\reyminal` on Windows,
`~/Library/Application Support/reyminal` on macOS, `~/.config/reyminal` on Linux — a commented file
created on first run. Edits are applied the moment you save; errors show up as a banner instead of
crashing. Other files in the same folder: `workspace.toml` (groups and tabs), `snippets.toml`
(saved commands), `launch\*.toml` (saved group configurations).

```toml
[general]
language = "auto"        # "auto", "en", "tr", "de"

[appearance]
theme = "dark"           # "dark", "light", "system"
zoom = 100

[font]
family = "Hack"
size = 14

[keys]
new_tab = "ctrl+t, ctrl+shift+t"
toggle_ai = ""           # no shortcut
```

## Build from source

Requires Rust (stable). On Windows: the MSVC toolchain and the Windows SDK (Visual Studio Build
Tools). On macOS: Xcode command line tools. On Linux (Debian/Ubuntu):

```
sudo apt install pkg-config clang libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
  libx11-xcb-dev libxcb1-dev libfontconfig1-dev libfreetype6-dev libvulkan-dev libzstd-dev
```

On Linux/macOS, `rust-toolchain.toml` pins the Windows toolchain — build with `cargo +stable build --release`.

```
git clone https://github.com/ahmetcdincer/reyminal
cd reyminal
cargo build --release
```

The binary is `target/release/reyminal` (`reyminal.exe` on Windows).

Reyminal is built on [GPUI](https://www.gpui.rs/) (the UI framework of Zed) and
[`alacritty_terminal`](https://github.com/alacritty/alacritty). GPUI is vendored with a small
patch so an idle window doesn't wake up for vsync, and to support whole-UI zoom — see
[`vendor/gpui/REYMINAL.md`](vendor/gpui/REYMINAL.md).

## License

MIT. The bundled [Hack](https://sourcefoundry.org/hack/) font is under the MIT / Bitstream Vera
license (`assets/fonts/HACK-LICENSE.md`).
