// Kura entry point for Quickshell:
//   quickshell -p app/kura/shell.qml            (kurad must be running)
// The QML side stays thin: all file system work happens in kurad.
import QtQuick
import Quickshell
import "."

ShellRoot {
    id: shell
    readonly property string home: Quickshell.env("HOME") || "/"
    readonly property string startPath: Quickshell.env("KURA_START") || home

    KuradClient {
        id: kurad
        readonly property string home: shell.home
        onReady: pane.load(pane.path || shell.startPath)
    }

    FloatingWindow {
        title: "Kura"
        implicitWidth: 960
        implicitHeight: 640
        color: Theme.paper

        Browser {
            id: pane
            anchors.fill: parent
            focus: true
            client: kurad
            Component.onCompleted: if (!kurad.connected) error = "waiting for kurad…"
        }
    }
}
