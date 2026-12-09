// Kura entry point for Quickshell:
//   kura ui            (or: quickshell -p /usr/share/kura/qml/shell.qml)
// The QML side stays thin: all file system work happens in kurad.
import QtQuick
import Quickshell

ShellRoot {
    id: shell
    readonly property string home: Quickshell.env("HOME") || "/"

    KuradClient {
        id: kurad
        readonly property string home: shell.home
        onReady: kura.start()
    }

    FloatingWindow {
        title: "Kura"
        implicitWidth: 1280
        implicitHeight: 800
        color: "#0b0b0a"

        Kura {
            id: kura
            anchors.fill: parent
            focus: true
            client: kurad
            home: shell.home
            startPath: Quickshell.env("KURA_START") || shell.home
        }
    }
}
