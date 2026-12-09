import QtQuick
import QtQuick.Controls

// Flat hairline button; `primary` is a bone plate. Disabled buttons stay
// visible with a tooltip that says when the feature lands.
Rectangle {
    id: b
    required property var theme
    property string text
    property string tip
    property bool primary: false
    signal clicked()
    implicitWidth: label.implicitWidth + 22
    implicitHeight: 28
    radius: theme.radius
    color: !enabled ? "transparent" : primary ? theme.plate : (hover.hovered ? theme.paperHover : "transparent")
    border.color: primary && enabled ? theme.plate : theme.hairlineStrong
    opacity: enabled ? 1 : 0.45
    Text {
        id: label
        anchors.centerIn: parent
        text: b.text
        color: b.primary && b.enabled ? b.theme.plateInk : b.theme.ink
        font.family: b.theme.fontFamily
        font.pixelSize: b.theme.fontSizeSmall
        font.weight: b.primary ? Font.DemiBold : Font.Normal
    }
    HoverHandler { id: hover; cursorShape: b.enabled ? Qt.PointingHandCursor : Qt.ArrowCursor }
    TapHandler { onTapped: if (b.enabled) b.clicked() }
    ToolTip.visible: hover.hovered && !!b.tip
    ToolTip.text: b.tip
}
