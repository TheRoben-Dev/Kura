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
    property int selectionCount: 0
    property string notice: ""
    property var ops: []                  // running ops (op_progress params)
    signal cancelOp(int op)
    readonly property var op: ops.length ? ops[ops.length - 1] : null
    readonly property real opFraction: !op ? 0 : op.total_bytes > 0 ? op.done_bytes / op.total_bytes
        : op.total_items > 0 ? op.done_items / op.total_items : 0

    color: theme.paperRaised
    implicitHeight: theme.statusHeight
    Rectangle { width: parent.width; height: 1; color: sb.theme.hairline }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: sb.theme.unit * 2
        anchors.rightMargin: sb.theme.unit * 2
        spacing: sb.theme.unit * 2

        // A running op takes over the left side: label, bar, percent, cancel.
        Row {
            visible: !!sb.op
            spacing: sb.theme.unit
            Text {
                text: sb.op ? sb.op.label + (sb.ops.length > 1 ? `  (+${sb.ops.length - 1} more)` : "") : ""
                color: sb.theme.ink
                font.family: sb.theme.fontFamily
                font.pixelSize: sb.theme.fontSizeSmall
                anchors.verticalCenter: parent.verticalCenter
            }
            Rectangle {
                width: 140; height: 4
                anchors.verticalCenter: parent.verticalCenter
                color: sb.theme.hairline
                Rectangle { width: parent.width * Math.min(1, sb.opFraction); height: parent.height; color: sb.theme.ink }
            }
            Text {
                text: sb.op ? `${Math.floor(sb.opFraction * 100)}%` + (sb.op.total_bytes ? ` · ${sb.fmt.size(sb.op.done_bytes)} of ${sb.fmt.size(sb.op.total_bytes)}` : "") : ""
                color: sb.theme.inkDim
                font.family: sb.theme.monoFamily
                font.pixelSize: sb.theme.fontSizeTiny
                anchors.verticalCenter: parent.verticalCenter
            }
            Text {
                text: "✕ Esc"
                color: cancelHover.hovered ? sb.theme.ink : sb.theme.inkFaint
                font.family: sb.theme.monoFamily
                font.pixelSize: sb.theme.fontSizeTiny
                anchors.verticalCenter: parent.verticalCenter
                HoverHandler { id: cancelHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: if (sb.op) sb.cancelOp(sb.op.op) }
            }
        }
        Text {
            visible: !sb.op && !!sb.notice
            text: sb.notice
            color: sb.theme.ink
            font.family: sb.theme.fontFamily
            font.pixelSize: sb.theme.fontSizeSmall
            Layout.maximumWidth: sb.width * 0.55
            elide: Text.ElideMiddle
        }
        Text {
            visible: !sb.op && !sb.notice
            text: sb.error ? sb.error : `${sb.total.toLocaleString(Qt.locale("C"), "f", 0)} items · ${sb.dirs} folders · ${sb.files} files`
            color: sb.error ? sb.theme.ink : sb.theme.inkDim
            font.bold: !!sb.error
            font.family: sb.theme.fontFamily
            font.pixelSize: sb.theme.fontSizeSmall
        }
        Text {
            visible: !sb.op && !sb.notice && !sb.error && (sb.selectionCount > 0 || !!sb.selected)
            text: sb.selectionCount > 0 ? `${sb.selectionCount} selected`
                : sb.selected ? `1 selected${sb.fmt.isDir(sb.selected) ? "" : " · " + sb.fmt.size(sb.selected.size)}` : ""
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
        Hint { theme: sb.theme; keys: "Ctrl C X V"; label: "copy · cut · paste" }
        Hint { theme: sb.theme; keys: "F2"; label: "rename" }
        Hint { theme: sb.theme; keys: "Del"; label: "trash" }
        Hint { theme: sb.theme; keys: "Ctrl Z"; label: "undo" }
        Hint { theme: sb.theme; keys: "Ctrl L"; label: "path" }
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
