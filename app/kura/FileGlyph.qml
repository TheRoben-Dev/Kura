import QtQuick

// Monochrome file-type mark, drawn from hairlines: a folder tab, or a page
// with a folded corner and the extension. No icon theme needed, and it
// inverts cleanly on a bone plate.
Item {
    id: g
    required property var theme
    property bool dir: false
    property string ext: ""
    property bool inverted: false
    property bool link: false
    property bool drive: false
    readonly property color ink: inverted ? theme.plateInk : theme.ink
    readonly property color dim: inverted ? theme.plateInk : theme.inkDim
    implicitWidth: 18
    implicitHeight: 18

    // Drive: a flat box with an activity light.
    Item {
        visible: g.drive
        anchors.fill: parent
        Rectangle {
            x: 0; y: parent.height * 0.28
            width: parent.width; height: parent.height * 0.5
            color: "transparent"; border.color: g.ink; border.width: 1
            Rectangle { width: 2; height: 2; color: g.ink; anchors.right: parent.right; anchors.rightMargin: 3; anchors.verticalCenter: parent.verticalCenter }
        }
    }

    // Folder: tab + body.
    Item {
        visible: g.dir && !g.drive
        anchors.fill: parent
        Rectangle {
            x: 0; y: parent.height * 0.12
            width: parent.width * 0.42; height: parent.height * 0.18
            color: "transparent"; border.color: g.ink; border.width: 1
        }
        Rectangle {
            x: 0; y: parent.height * 0.26
            width: parent.width; height: parent.height * 0.62
            color: "transparent"; border.color: g.ink; border.width: 1
        }
    }

    // Page: body + folded corner + extension.
    Item {
        visible: !g.dir && !g.drive
        anchors.fill: parent
        readonly property real w: parent.width * 0.78
        Rectangle {
            x: (parent.width - parent.w) / 2; y: 0
            width: parent.w; height: parent.height
            color: "transparent"; border.color: g.dim; border.width: 1
        }
        Rectangle {
            x: (parent.width + parent.w) / 2 - width; y: 0
            width: parent.w * 0.32; height: width
            color: g.inverted ? g.theme.plate : g.theme.paper
            border.color: g.dim; border.width: 1
        }
        Text {
            visible: parent.parent.height >= 30 && g.ext.length > 0
            anchors.horizontalCenter: parent.horizontalCenter
            anchors.bottom: parent.bottom
            anchors.bottomMargin: parent.height * 0.14
            text: g.ext.toUpperCase().slice(0, 4)
            color: g.ink
            font.family: g.theme.monoFamily
            font.pixelSize: Math.max(8, parent.height * 0.17)
            font.bold: true
        }
    }

    Text {
        visible: g.link
        anchors.right: parent.right; anchors.bottom: parent.bottom
        text: "↗"; color: g.ink
        font.pixelSize: Math.max(8, parent.height * 0.4)
    }
}
