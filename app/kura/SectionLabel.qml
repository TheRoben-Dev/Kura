import QtQuick
import QtQuick.Layouts

// Section heading in Ryoku style: small spaced caps with a kanji gloss.
RowLayout {
    id: s
    required property var theme
    property string text
    property string gloss
    spacing: theme.unit
    Text {
        text: s.text.toUpperCase()
        color: s.theme.inkDim
        font.family: s.theme.fontFamily
        font.pixelSize: s.theme.fontSizeTiny
        font.letterSpacing: 1.6
        font.weight: Font.DemiBold
    }
    Text {
        text: s.gloss
        color: s.theme.inkFaint
        font.family: s.theme.kanjiFamily
        font.pixelSize: s.theme.fontSizeTiny
    }
    Item { Layout.fillWidth: true }
}
