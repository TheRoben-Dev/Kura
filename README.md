# 蔵 Kura

A keyboard-first file browser for the Ryoku Wayland desktop: a QML front end on
`Ryoku.Ui` tokens, backed by `kurad`, a small Rust daemon that owns the index,
thumbnails, file operations and watchers. Goal: become the only file browser
on the machine, replacing Nautilus, including the system file picker.

## Status

_Last updated: 2026-12-13 · week 3 of 13 · this file is kept current in every PR._

### Done
- **Repo scaffold**: Rust workspace (`kurad`, `kura` CLI, `kura-proto`), QML app, CI.
- **kurad skeleton**: Unix socket IPC with line-delimited JSON; `ping`, `list_dir`, `snapshot_status`.
- **Time-travel detection**: finds the innermost Btrfs subvolume holding a path and reports `not_btrfs`, `no_config`, or `available`. Tested on a layout with `@home` and a nested `@home/<user>`, where a `/home` snapper config does **not** cover the user's files.
- **Window UI** (pulled forward from later weeks so testing happens on the real layout). From left to right:
  - **Sidebar**: Places 場所 (Home, XDG folders, Trash, all live from kurad), Saved searches 保存, Devices 機器 (real mounts with usage bars, Btrfs subvolume mounts collapsed into one row) and Remote 遠隔.
  - **Path bar**: back, forward and up, clickable breadcrumbs (Ctrl+L or double-click to type a path), a git badge showing branch and changed count, the search box, and the view switcher.
  - **Views**: List (sortable Name, Type, Size and Modified columns), Grid, and Columns. Columns is a Miller view showing the parent folder, the current folder, and the selected folder's contents, each live. ← and → move between levels.
  - **Inspector**: type, size, 24-hour modified time, location, git, and versions from snapshot detection.
  - **Status bar**: counts, selection, sort order, key hints, kurad state, and the progress of running file operations.
  - **Not built yet**: Search, Saved searches, Remote, the Gallery view, Quick Look, Versions and Terminal are shown disabled, each labelled with the week it lands. The style is bone ink on black paper with hairlines, a bone plate marks the selection, and section labels carry kanji glosses. Screenshots are below; CI regenerates them on every PR.
- **First-install fixes** (from the first real install on CachyOS + Hyprland): the window failed with `KuradClient is not a type` because Quickshell mishandled a hand-written `qmldir`, so the QML no longer uses one. kurad now starts through socket activation (`kurad.socket`), so it is reachable with or without a graphical session, including over SSH. `kura ui` finds the desktop's Wayland display when run from SSH. CI now launches the installed UI with the real Quickshell under headless Weston.
- **Fast folders (week 2)**: kurad keeps each open folder as a sorted model (natural order, folders first, by name, size, modified or type). The window only fetches the 256-row pages it shows. On a 100k-file folder here, opening and sorting takes about 215 ms (target under 300 ms), a re-sort about 22 ms, and a page well under 1 ms (`cargo run --release -p kurad --example bench_open`). inotify watches open folders and pushes debounced `dir_changed` events, so files appear and disappear live. A deleted folder sends you to its parent.
- **File operations (week 3–4)**: copy, cut and paste (Ctrl+C/X/V), F2 rename, Del to Trash, Ctrl+Shift+N new folder and Ctrl+Z undo. Multi-select with Shift+arrows, Shift+click, Ctrl+click and Ctrl+A. kurad does all the work in the background: copies use reflinks (`FICLONE`) on Btrfs and `copy_file_range` elsewhere; nothing is ever overwritten (a clash becomes "name (2).ext", renames use `RENAME_NOREPLACE`); files are written to a hidden partial name and renamed into place, so a cancelled or failed copy never leaves half a file; a cross-device move removes the source only after the copy is synced. Trash follows the freedesktop spec (home Trash, or `.Trash-$uid` on other drives), so it shows up in Nautilus and `gio trash` too. Progress, with cancel (Esc or ✕), shows in the status bar and is broadcast to every client. The undo journal survives restarts (`$XDG_STATE_HOME/kura/undo.json`, last 100 ops). Undo never deletes: undoing a copy moves the copies to the Trash.
- **Auto-update**: installs as the pacman package `kura-git`, built from `main`. `kura update` rebuilds and reinstalls it, and a daily user timer checks for updates and sends a desktop notification. CI builds and installs the real package in an Arch container.

### In progress
- **Wayland drag-and-drop spike** (the pitch's top risk). The test bench is in `spike/dnd`, with three variants: a plain Qt window, a Quickshell floating window, and a layer-shell panel. Waiting on a run on Hyprland. See [docs/spikes/wayland-dnd.md](docs/spikes/wayland-dnd.md).

### Next
1. Clipboard interop with other apps (`x-special/gnome-copied-files` / `text/uri-list`, so Ctrl+C in Kura pastes in Nautilus and the reverse); dropping files into Kura runs the same copy/move ops; a context menu for the ops.
2. Act on the DnD results: decide whether the drop-down (Super+E) can stay a layer-shell panel.
3. Gallery view and thumbnails streamed by viewport.
4. Incremental updates: apply single inotify changes without rescanning the whole folder (today a change rescans it, debounced to 120 ms).
5. Then, per the pitch: tabs and split panes, Quick Look, search index, portal FileChooser, and time travel UI.

### Open questions
- **License**: none chosen yet (`publish = false`, PKGBUILD says `custom:unlicensed`).
- **Compositor**: Hyprland today, niri possibly later. Everything must stay compositor-agnostic.
- **Snapper for home**: no config exists yet. Kura will offer to create one for the user's own subvolume (`/home/<user>`), not `/home`.
- **Quickshell vs Qt version skew**: Arch's `quickshell` was built against Qt 6.12.0 and the system has 6.12.1. Quickshell warns about this, and a distro rebuild fixes it. Kura can't fix it, but watch for crashes until the rebuild lands.
- **`Ryoku.Ui` tokens**: `app/kura/Theme.qml` is a stand-in until Kura is wired to the real token module.

## Screenshots

These are rendered headless from the real QML on sample data (`make screenshots`).

![List view](docs/screenshots/kura-list.png)
![Grid view](docs/screenshots/kura-grid.png)
![Columns view](docs/screenshots/kura-columns.png)
![New folder prompt](docs/screenshots/kura-rename.png)
![Move in progress](docs/screenshots/kura-progress.png)

## Install (CachyOS / Arch)

```sh
git clone https://github.com/TheRoben-Dev/Kura && cd Kura/packaging/arch
makepkg -si                                   # builds kura-git from main
systemctl --user daemon-reload
systemctl --user enable --now kurad.socket kura-update-check.timer
kura ui                                       # or "Kura" in the launcher
```

### Updating

```sh
kura update --check     # compare the installed commit with main (exit 10 = update available)
kura update             # rebuild and reinstall kura-git through makepkg/pacman, then restart kurad
```

The timer only checks for updates and never installs anything without you.
Pacman owns every installed file, so `sudo pacman -R kura-git` removes Kura completely.
Because `main` is what gets installed, changes only reach it through PRs with green CI.

## Develop

```sh
make test        # cargo tests + headless QML tests (needs PySide6)
make lint        # rustfmt + clippy -D warnings
make run         # QML window from this checkout (needs quickshell, kurad running)
make spike-dnd   # drag-and-drop spike
make install     # dev install into ~/.local (no auto-update)
```

| Path | What |
| --- | --- |
| `crates/kurad` | Daemon: every file-system call lives here |
| `crates/kura-cli` | `kura`: `ping`, `ls`, `snapshots`, `update`, `ui` |
| `crates/kura-proto` | Wire protocol shared by every client |
| `app/kura` | QML front end (Quickshell) |
| `spike/` | One-question experiments |
| `packaging/` | PKGBUILD, systemd user units, desktop file |

Architecture and decisions: [docs/architecture.md](docs/architecture.md).

## Keys

| Key | Action |
| --- | --- |
| ↑ ↓ / j k | Move |
| Enter / l / double-click | Open |
| Backspace / h / Alt+↑ | Parent folder |
| Ctrl+L | Edit path |
| Alt+← / Alt+→, mouse side buttons | Back / forward |
| Alt+1 / Alt+2 / Alt+3 | Grid / List / Columns view |
| ← / → (Columns view) | Parent column / into folder |
| Ctrl+B / Ctrl+I | Toggle sidebar / inspector |
| Ctrl+H | Toggle hidden files |
| Home / End / Shift+G | First / last row |
| Ctrl+1 … Ctrl+4 | Sort by name, size, modified, type (press again to reverse) |
| F5 | Refresh |
| Shift+↑ ↓ / Shift+click / Ctrl+click / Ctrl+A / Esc | Extend / toggle / select all / clear selection |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy / cut / paste (into the current folder) |
| F2 | Rename |
| Del | Move to Trash |
| Ctrl+Shift+N | New folder |
| Ctrl+Z | Undo the last file operation |
| Esc (while an op runs) | Cancel it |
