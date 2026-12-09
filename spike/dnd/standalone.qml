// Plain Qt Quick window: isolates Qt Wayland's DnD from Quickshell.
//   qml6 spike/dnd/standalone.qml        (Arch: /usr/lib/qt6/bin/qml)
import QtQuick

Window {
    width: 900
    height: 620
    visible: true
    title: "kura dnd spike (standalone)"
    color: "#0b0b0a"
    DndSpike { anchors.fill: parent; variant: "qt-window" }
}
