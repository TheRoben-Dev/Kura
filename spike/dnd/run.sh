#!/usr/bin/env bash
# Runs one spike variant and saves a log with the environment it ran in.
#   spike/dnd/run.sh standalone | floating | panel
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
variant="${1:-floating}"
out="${KURA_DND_LOG_DIR:-$here/logs}"
mkdir -p "$out"

if [[ -n "${HYPRLAND_INSTANCE_SIGNATURE:-}" ]]; then comp="hyprland $(hyprctl version -j 2>/dev/null | sed -n 's/.*"tag": "\([^"]*\)".*/\1/p' | head -1)"
elif [[ -n "${NIRI_SOCKET:-}" ]]; then comp="niri $(niri --version 2>/dev/null | awk '{print $2}')"
else comp="unknown (${XDG_CURRENT_DESKTOP:-unset})"; fi
comp_id="${comp%% *}"
log="$out/$(date +%Y%m%d-%H%M%S)-$comp_id-$variant.log"

qml_bin="$(command -v qml6 || command -v qml || echo /usr/lib/qt6/bin/qml)"
{
  echo "# kura dnd spike"
  echo "variant:     $variant"
  echo "compositor:  $comp"
  echo "qt:          $(pacman -Q qt6-base qt6-wayland 2>/dev/null | tr '\n' ' ' || echo unknown)"
  echo "quickshell:  $(quickshell --version 2>/dev/null | head -1 || echo none)"
  echo "QT_QPA_PLATFORM=${QT_QPA_PLATFORM:-unset} WAYLAND_DISPLAY=${WAYLAND_DISPLAY:-unset}"
  echo
} | tee "$log"

export QT_LOGGING_RULES="${QT_LOGGING_RULES:-qt.qpa.wayland.*=false}"
case "$variant" in
  standalone) cmd=("$qml_bin" "$here/standalone.qml") ;;
  floating)   cmd=(quickshell -p "$here/shell.qml") ;;
  panel)      export KURA_DND_PANEL=1; cmd=(quickshell -p "$here/shell.qml") ;;
  *) echo "usage: $0 standalone|floating|panel" >&2; exit 2 ;;
esac
echo "running: ${cmd[*]}  (close the window when done; log: $log)"
"${cmd[@]}" 2>&1 | grep --line-buffered -E 'kura-dnd|qml|QML|warning|error|wl_' | tee -a "$log"
