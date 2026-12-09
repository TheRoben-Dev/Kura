import QtQuick

// Stand-in for Ryoku.Ui tokens. Deliberately not a QML singleton: Quickshell
// and plain Qt handle singletons and qmldir files differently, and Kura must
// load in both (tests run without Quickshell). Each pane holds one instance.
// Kura must not own colours: when built inside
// Ryoku this file is replaced by a thin re-export of Ryoku.Ui.Tokens, so the
// frame retints with the wallpaper. Values here mirror Ryoku's defaults:
// bone ink on black paper, hairlines, inversion for emphasis.
QtObject {
    readonly property color paper: "#0b0b0a"
    readonly property color paperRaised: "#121210"
    readonly property color ink: "#e8e2d4"
    readonly property color inkDim: "#8a857a"
    readonly property color hairline: "#2a2925"
    // Selection is a bone plate: ink background, paper text.
    readonly property color plate: ink
    readonly property color plateInk: paper

    readonly property int unit: 8
    readonly property int rowHeight: 28
    readonly property string fontFamily: "Inter"
    readonly property string monoFamily: "monospace"
    readonly property int fontSize: 13
    readonly property int fontSizeSmall: 11
}
