import QtQuick

// Stand-in for Ryoku.Ui tokens. Deliberately not a QML singleton: Quickshell
// and plain Qt handle singletons and qmldir files differently, and Kura must
// load in both (tests run without Quickshell). One instance lives at the
// window root and is passed down.
//
// Kura must not own colours: inside Ryoku this file becomes a thin re-export
// of Ryoku.Ui tokens, so the frame retints with the wallpaper. Values mirror
// Ryoku's defaults: bone ink on black paper, hairlines, inversion (a bone
// plate) for selection and emphasis, kanji glosses on section labels.
QtObject {
    // Paper (backgrounds), darkest to lightest.
    readonly property color paper: "#0b0b0a"
    readonly property color paperRaised: "#111110"
    readonly property color paperSunken: "#070706"
    readonly property color paperHover: "#1a1917"
    // Ink (text and marks).
    readonly property color ink: "#e8e2d4"
    readonly property color inkDim: "#9a948a"
    readonly property color inkFaint: "#5d5952"
    readonly property color hairline: "#262521"
    readonly property color hairlineStrong: "#3a3833"
    // Selection is a bone plate: ink background, paper text.
    readonly property color plate: ink
    readonly property color plateInk: paper
    // Frame tint (retints from the wallpaper under Ryoku's matugen pipeline).
    readonly property color frame: "#c9b98f"

    readonly property int unit: 8
    readonly property int rowHeight: 28
    readonly property int barHeight: 44
    readonly property int statusHeight: 28
    readonly property int sidebarWidth: 232
    readonly property int inspectorWidth: 300
    readonly property int radius: 2

    readonly property string fontFamily: "Inter"
    readonly property string monoFamily: "JetBrains Mono"
    readonly property string kanjiFamily: "Noto Sans CJK JP"
    readonly property int fontSize: 13
    readonly property int fontSizeSmall: 11
    readonly property int fontSizeTiny: 10
    readonly property int fontSizeTitle: 17
    readonly property bool clock24h: true
}
