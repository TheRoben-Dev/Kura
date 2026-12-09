# 蔵 Kura

A keyboard-first file browser for the Ryoku Wayland desktop: a QML front end on
`Ryoku.Ui` tokens, backed by `kurad`, a small Rust daemon that owns the index,
thumbnails, file operations and watchers.

Status: week 1, scaffolding and the Wayland drag-and-drop spike.

## Try it

```sh
make build && make install            # kurad + kura into ~/.local/bin, user unit
systemctl --user daemon-reload && systemctl --user enable --now kurad
kura ping
kura snapshots ~                      # is time travel possible for your home?
make run                              # QML window (needs quickshell)
make spike-dnd                        # drag-and-drop spike, see docs/spikes/wayland-dnd.md
```

Arch / CachyOS deps: `rust`, `quickshell`, `qt6-declarative`, `qt6-wayland`.

## Layout

See [docs/architecture.md](docs/architecture.md).

| Key | Action |
| --- | --- |
| ↑ ↓ / j k | Move |
| Enter / l / double-click | Open |
| Backspace / h / Alt+↑ | Parent folder |
| Ctrl+L | Edit path |
| Ctrl+H | Toggle hidden files |
| F5 | Refresh |
