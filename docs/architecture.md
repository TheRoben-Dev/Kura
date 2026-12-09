# Architecture

```
 Kura window (QML, Quickshell)   kura CLI / keybinds   launcher provider   portal FileChooser
              \                         |                    |                  /
               \_______________ $XDG_RUNTIME_DIR/kura/kurad.sock _____________/
                                         |   line-delimited JSON (kura-proto)
                                       kurad  (Rust, systemd --user)
             fs listing · index (SQLite FTS5) · watchers · ops engine + undo journal
             thumbnails · snapshots (snapper/Btrfs) · downloads rules
```

| Path | What |
| --- | --- |
| `crates/kura-proto` | Wire types. One JSON object per line, `{"id","method","params"}` in, `{"id","result"}` or `{"id","error"}` out. |
| `crates/kurad` | The daemon. Every file system call lives here, never in QML. |
| `crates/kura-cli` | `kura` binary: `ping`, `ls`, `snapshots`; grows into the IPC used by keybinds. |
| `app/kura` | QML front end. `Theme.qml` stands in for `Ryoku.Ui` tokens. |
| `app/tests` | Headless QML tests against a fake kurad (PySide6, offscreen). |
| `spike/` | Throwaway experiments that answer one question each. |

## Decisions so far

- **kurad is Rust.** Kura is a personal app for now (public release possible
  later), which is the case the pitch gave for Rust over Go.
- **Compositor-agnostic.** Nothing may depend on Hyprland or niri IPC for
  core behaviour. Compositor-specific extras (e.g. focusing a window) go
  behind a small adapter with both backends.
- **Time travel detects, never assumes.** `snapshot_status` resolves the
  innermost Btrfs subvolume that holds a path and only reports `available`
  if a snapper config names exactly that subvolume. This matters on layouts
  with a nested per-user subvolume (`@home/<user>` inside `@home`), where a
  `/home` snapper config would silently miss every file in the home folder.
  States: `not_btrfs` (hide the feature), `no_config` (offer to create one
  for the reported subvolume), `available`.
