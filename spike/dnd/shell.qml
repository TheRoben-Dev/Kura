// Quickshell roots for the spike. Kura's main window is a FloatingWindow
// (xdg_toplevel); the Super+E drop-down is meant to be a layer-shell panel,
// which compositors treat differently for input, so both are tested.
//   quickshell -p spike/dnd/shell.qml
//   KURA_DND_PANEL=1 quickshell -p spike/dnd/shell.qml   # layer-shell variant
import QtQuick
import Quickshell

ShellRoot {
    id: shell
    readonly property bool panel: Quickshell.env("KURA_DND_PANEL") === "1"

    FloatingWindow {
        visible: !shell.panel
        title: "kura dnd spike (quickshell)"
        implicitWidth: 900
        implicitHeight: 620
        color: "#0b0b0a"
        DndSpike { anchors.fill: parent; variant: "qs-floating" }
    }

    PanelWindow {
        visible: shell.panel
        anchors.top: true
        margins.top: 40
        implicitWidth: 900
        implicitHeight: 620
        exclusiveZone: 0
        color: "#0b0b0a"
        DndSpike { anchors.fill: parent; variant: "qs-layershell" }
    }
}
