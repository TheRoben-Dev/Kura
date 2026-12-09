# Spike: Wayland drag and drop (week 1)

**Question.** Can a Qt Quick window running under Quickshell drag files out
to other Wayland apps and take drops in, on Hyprland and on niri? The pitch
calls this the least proven part of the stack, so it is tested before
anything is built on it.

**Why it should work.** Quickshell's `FloatingWindow` is a `QQuickWindow`, so
drags go through Qt Wayland's `wl_data_device` code like any Qt app.
`Drag.dragType: Drag.Automatic` hands off to `QDrag`, which is what leaves
the window; `DropArea` receives external drops as `text/uri-list`. Nothing
in this path is compositor specific, which keeps Kura safe for a later
switch from Hyprland to niri.

**What could break it.** (1) Quickshell-specific window handling. (2)
Layer-shell surfaces: the Super+E drop-down is meant to be a layer-shell
panel, and compositors treat their input differently. (3) Compositor bugs
in either direction. The spike separates these with three variants:

| Variant | Command | Tests |
| --- | --- | --- |
| standalone | `spike/dnd/run.sh standalone` | Plain Qt `Window`: Qt Wayland only |
| floating | `spike/dnd/run.sh floating` | Quickshell `FloatingWindow` (main Kura window) |
| panel | `spike/dnd/run.sh panel` | Quickshell `PanelWindow` (layer-shell, drop-down Kura) |

Each run writes `spike/dnd/logs/<time>-<compositor>-<variant>.log` with the
compositor, Qt and Quickshell versions and every drag/drop event.

The spike lists `~/Pictures` (folders and files). Clicking selects; dragging
any selected row drags all selected files. It only ever **accepts drops as
copy and never touches files**, so it is safe to try on real data.

## Test matrix

Run each case in each variant. "Out" = drag from the spike, "In" = drop onto
the spike's right-hand panel. Expected results are what a Nautilus drag
does today.

| # | Case | Expected |
| --- | --- | --- |
| 1 | Out: 1 image to Firefox (upload field or a tab) | Upload / opens file |
| 2 | Out: 3 files to Nautilus folder | Copies all 3; log shows `drag finished: … copy` |
| 3 | Out: 1 file to a terminal (kitty/foot/ghostty) | Pastes path |
| 4 | Out: file to Discord / Vesktop (Electron) | Attaches file |
| 5 | Out: STL to OrcaSlicer | Loads model |
| 6 | In: files from Nautilus | `DROPPED: n url(s)` with file:// URLs |
| 7 | In: image from Firefox page | URL or file; log shows offered formats |
| 8 | In: text selection from any app | `DROPPED text:` |
| 9 | Internal: drag a row onto the drop panel | `source=internal` |
| 10 | Out with Shift / Ctrl held | Move / copy action reported back |
| 11 | Cancel with Esc mid-drag | `drag finished: … ignore`, nothing stuck |
| 12 | Drag across monitors / workspaces (if used) | Drag survives |

Hyprland is the primary target. niri is checked whenever it is installed, or
before a switch: Kura cannot ship a feature that works on only one.

## What to send back

The `logs/` files plus a one-line pass/fail per case. A failure in
`standalone` points at Qt or the compositor. A failure only in `floating` or
`panel` points at Quickshell, which decides whether the drop-down stays
layer-shell or becomes a regular toplevel.

## Known follow-ups (not blockers)

- **Flatpak targets.** A sandboxed app can't open a host `file://` path it was
  not granted. GTK apps accept `application/vnd.portal.filetransfer` keys from
  the FileTransfer portal instead. Kura's drags should offer that format too
  (kurad registers the files over D-Bus). No Flatpak apps are in daily use yet,
  so this is scheduled after the MVP.
- **`x-special/gnome-copied-files`** is clipboard, not DnD; it belongs to the
  copy/paste work in week 3 so Ctrl+C in Kura pastes in Nautilus and back.
- **Drag preview** uses `grabToImage` of the row. It can be swapped for a
  stacked-thumbnail image once thumbnails exist.
