import QtQuick
import QtQuick.Layouts

// One sidebar row: glyph, label, optional detail, kanji gloss. The current
// row is a bone plate.
Rectangle {
    id: it
    required property var theme
    property string label
    property string gloss
    property string detail
    property bool active: false
    property bool glyphDir: true
    property string glyphExt: ""
    property bool glyphDrive: false
    signal clicked()
    implicitHeight: theme.rowHeight
    radius: theme.radius
    color: active ? theme.plate : (mouse.hovered ? theme.paperHover : "transparent")

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: it.theme.unit
        anchors.rightMargin: it.theme.unit
        spacing: it.theme.unit
        FileGlyph { theme: it.theme; dir: it.glyphDir; drive: it.glyphDrive; ext: it.glyphExt; inverted: it.active; Layout.preferredWidth: 14; Layout.preferredHeight: 14 }
        Text {
            text: it.label
            color: it.active ? it.theme.plateInk : it.theme.ink
            font.family: it.theme.fontFamily
            font.pixelSize: it.theme.fontSize
            elide: Text.ElideRight
            Layout.fillWidth: !it.detail
        }
        Text {
            visible: !!it.detail
            text: it.detail
            color: it.active ? it.theme.plateInk : it.theme.inkFaint
            font.family: it.theme.monoFamily
            font.pixelSize: it.theme.fontSizeTiny
            Layout.fillWidth: true
            elide: Text.ElideRight
        }
        Text {
            text: it.gloss
            color: it.active ? it.theme.plateInk : it.theme.inkFaint
            font.family: it.theme.kanjiFamily
            font.pixelSize: it.theme.fontSizeTiny
        }
    }
    HoverHandler { id: mouse; cursorShape: Qt.PointingHandCursor }
    TapHandler { onTapped: it.clicked() }
}
