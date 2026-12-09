import QtQuick
import QtQuick.Layouts

// Bottom line: counts, selection, sort, key hints and daemon state.
Rectangle {
    id: sb
    required property var theme
    required property var fmt
    property int total: 0
    property int dirs: 0
    property int files: 0
    property var selected: null
    property string sortKey: "name"
    property bool sortDescending: false
    property bool showHidden: false
    property string error: ""
    property bool connected: false

    color: theme.paperRaised
    implicitHeight: theme.statusHeight
    Rectangle { width: parent.width; height: 1; color: sb.theme.hairline }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: sb.theme.unit * 2
        anchors.rightMargin: sb.theme.unit * 2
        spacing: sb.theme.unit * 2

        Text {
            text: sb.error ? sb.error : `${sb.total.toLocaleString(Qt.locale("C"), "f", 0)} items · ${sb.dirs} folders · ${sb.files} files`
            color: sb.error ? sb.theme.ink : sb.theme.inkDim
            font.bold: !!sb.error
            font.family: sb.theme.fontFamily
            font.pixelSize: sb.theme.fontSizeSmall
        }
        Text {
            visible: !!sb.selected && !sb.error
            text: sb.selected ? `1 selected${sb.fmt.isDir(sb.selected) ? "" : " · " + sb.fmt.size(sb.selected.size)}` : ""
            color: sb.theme.ink
            font.family: sb.theme.fontFamily
            font.pixelSize: sb.theme.fontSizeSmall
        }
        Text {
            text: `by ${sb.sortKey}${sb.sortDescending ? " ↓" : " ↑"}${sb.showHidden ? " · hidden shown" : ""}`
            color: sb.theme.inkFaint
            font.family: sb.theme.monoFamily
            font.pixelSize: sb.theme.fontSizeTiny
        }
        Item { Layout.fillWidth: true }
        Hint { theme: sb.theme; keys: "Ctrl 1–4"; label: "sort" }
        Hint { theme: sb.theme; keys: "Ctrl L"; label: "path" }
        Hint { theme: sb.theme; keys: "Ctrl H"; label: "hidden" }
        Hint { theme: sb.theme; keys: "Space"; label: "Quick Look · soon"; faint: true }
        Row {
            spacing: 6
            Rectangle {
                width: 7; height: 7; radius: 4
                anchors.verticalCenter: parent.verticalCenter
                color: sb.connected ? sb.theme.ink : "transparent"
                border.color: sb.theme.ink
            }
            Text {
                text: sb.connected ? "kurad" : "kurad offline"
                color: sb.connected ? sb.theme.inkDim : sb.theme.ink
                font.family: sb.theme.monoFamily
                font.pixelSize: sb.theme.fontSizeTiny
            }
        }
    }

    component Hint: Row {
        id: h
        required property var theme
        property string keys
        property string label
        property bool faint: false
        spacing: 5
        opacity: faint ? 0.55 : 1
        Rectangle {
            width: k.implicitWidth + 8; height: 16; radius: 2
            anchors.verticalCenter: parent.verticalCenter
            color: "transparent"; border.color: h.theme.hairlineStrong
            Text { id: k; anchors.centerIn: parent; text: h.keys; color: h.theme.inkDim; font.family: h.theme.monoFamily; font.pixelSize: h.theme.fontSizeTiny }
        }
        Text { text: h.label; color: h.theme.inkFaint; font.family: h.theme.fontFamily; font.pixelSize: h.theme.fontSizeTiny; anchors.verticalCenter: parent.verticalCenter }
    }
}
