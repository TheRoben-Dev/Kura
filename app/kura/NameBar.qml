import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// One-line name prompt over the content: F2 rename and Ctrl+Shift+N new
// folder. Enter accepts, Esc cancels. Renames preselect the name without its
// extension, like every other file manager.
Rectangle {
    id: nb
    required property var theme
    property string title: ""
    property string hint: "Enter to confirm · Esc to cancel"
    property string error: ""
    signal accepted(string name)
    signal cancelled()

    visible: false
    implicitWidth: 460
    implicitHeight: col.implicitHeight + theme.unit * 3
    color: theme.paperRaised
    border.color: theme.hairlineStrong
    radius: theme.radius

    function open(title, text, selectStem) {
        nb.title = title
        nb.error = ""
        field.text = text
        nb.visible = true
        field.forceActiveFocus()
        const dot = text.lastIndexOf(".")
        if (selectStem && dot > 0) field.select(0, dot)
        else field.selectAll()
    }
    function close() { nb.visible = false }

    ColumnLayout {
        id: col
        anchors.fill: parent
        anchors.margins: nb.theme.unit * 1.5
        spacing: nb.theme.unit
        Text {
            text: nb.title.toUpperCase()
            color: nb.theme.inkFaint
            font.family: nb.theme.fontFamily
            font.pixelSize: nb.theme.fontSizeTiny
            font.letterSpacing: 1.4
            font.weight: Font.DemiBold
        }
        TextField {
            id: field
            objectName: "nameField"
            Layout.fillWidth: true
            color: nb.theme.ink
            selectionColor: nb.theme.plate
            selectedTextColor: nb.theme.plateInk
            font.family: nb.theme.fontFamily
            font.pixelSize: nb.theme.fontSize
            background: Rectangle { color: nb.theme.paperSunken; border.color: nb.theme.hairline; radius: nb.theme.radius }
            Keys.onPressed: ev => {
                if (ev.key === Qt.Key_Escape) { nb.close(); nb.cancelled(); ev.accepted = true }
                else if (ev.key === Qt.Key_Return || ev.key === Qt.Key_Enter) {
                    const name = field.text.trim()
                    if (!name || name.indexOf("/") >= 0 || name === "." || name === "..") nb.error = "Not a valid name"
                    else { nb.close(); nb.accepted(name) }
                    ev.accepted = true
                }
            }
        }
        Text {
            text: nb.error || nb.hint
            color: nb.error ? nb.theme.ink : nb.theme.inkFaint
            font.bold: !!nb.error
            font.family: nb.theme.fontFamily
            font.pixelSize: nb.theme.fontSizeTiny
        }
    }
}
