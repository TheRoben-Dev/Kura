pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Top bar: history, breadcrumbs (Ctrl+L to type a path), git badge, search
// and the view switcher.
Rectangle {
    id: bar
    required property var theme
    property string path: ""
    property string home: ""
    property var git: null                // {branch, changed, root} or null
    property string viewMode: "list"
    property bool canBack: false
    property bool canForward: false
    signal navigate(string path)
    signal back()
    signal forward()
    signal up()
    signal viewModeRequested(string mode)
    signal editFinished()

    color: theme.paperRaised
    implicitHeight: theme.barHeight

    function edit() { field.text = bar.path; editing = true; field.forceActiveFocus(); field.selectAll() }
    property bool editing: false

    // "~/Projects/partlab" -> [{label:"~", path:home}, {label:"Projects", ...}, ...]
    readonly property var crumbs: {
        const p = bar.path
        if (!p) return []
        const inHome = bar.home && (p === bar.home || p.startsWith(bar.home + "/"))
        const rest = inHome ? p.slice(bar.home.length) : p
        const parts = rest.split("/").filter(s => s.length)
        const out = [{ label: inHome ? "~" : "/", path: inHome ? bar.home : "/" }]
        let acc = inHome ? bar.home : ""
        for (const s of parts) { acc = acc + "/" + s; out.push({ label: s, path: acc }) }
        return out
    }

    Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: bar.theme.hairline }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: bar.theme.unit * 1.5
        anchors.rightMargin: bar.theme.unit * 1.5
        spacing: bar.theme.unit

        BarButton { theme: bar.theme; glyph: "‹"; enabled: bar.canBack; tip: "Back (Alt+←)"; onClicked: bar.back() }
        BarButton { theme: bar.theme; glyph: "›"; enabled: bar.canForward; tip: "Forward (Alt+→)"; onClicked: bar.forward() }
        BarButton { theme: bar.theme; glyph: "↑"; enabled: bar.path !== "/"; tip: "Parent folder (Backspace)"; onClicked: bar.up() }

        // Breadcrumbs, or a text field while editing.
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: 30
            color: bar.editing ? bar.theme.paperSunken : "transparent"
            border.color: bar.editing ? bar.theme.hairlineStrong : "transparent"
            radius: bar.theme.radius

            Flickable {
                id: crumbFlick
                visible: !bar.editing
                anchors.fill: parent
                contentWidth: crumbRow.implicitWidth
                clip: true
                interactive: contentWidth > width
                // Keep the deepest folder in view.
                onContentWidthChanged: contentX = Math.max(0, contentWidth - width)
                Row {
                    id: crumbRow
                    height: parent.height
                    spacing: 0
                    Repeater {
                        model: bar.crumbs
                        delegate: Row {
                            id: crumb
                            required property var modelData
                            required property int index
                            readonly property bool last: index === bar.crumbs.length - 1
                            height: crumbRow.height
                            Text {
                                visible: crumb.index > 1 || (crumb.index === 1 && bar.crumbs[0].label === "~")
                                text: "/"
                                color: bar.theme.inkFaint
                                font.family: bar.theme.monoFamily
                                font.pixelSize: bar.theme.fontSize
                                anchors.verticalCenter: parent.verticalCenter
                                leftPadding: 2; rightPadding: 2
                            }
                            Rectangle {
                                anchors.verticalCenter: parent.verticalCenter
                                height: 24
                                width: crumbText.implicitWidth + 12
                                radius: bar.theme.radius
                                color: crumbHover.hovered && !crumb.last ? bar.theme.paperHover : "transparent"
                                Text {
                                    id: crumbText
                                    anchors.centerIn: parent
                                    text: crumb.modelData.label
                                    color: crumb.last ? bar.theme.ink : bar.theme.inkDim
                                    font.family: bar.theme.monoFamily
                                    font.pixelSize: bar.theme.fontSize
                                    font.weight: crumb.last ? Font.DemiBold : Font.Normal
                                }
                                HoverHandler { id: crumbHover; cursorShape: Qt.PointingHandCursor }
                                TapHandler { onTapped: bar.navigate(crumb.modelData.path) }
                            }
                        }
                    }
                }
                TapHandler { acceptedButtons: Qt.LeftButton; onDoubleTapped: bar.edit() }
            }

            TextField {
                id: field
                visible: bar.editing
                anchors.fill: parent
                color: bar.theme.ink
                font.family: bar.theme.monoFamily
                font.pixelSize: bar.theme.fontSize
                leftPadding: bar.theme.unit
                selectByMouse: true
                selectionColor: bar.theme.plate
                selectedTextColor: bar.theme.plateInk
                background: null
                onAccepted: { bar.editing = false; bar.navigate(text.replace(/^~(?=\/|$)/, bar.home)); bar.editFinished() }
                Keys.onEscapePressed: { bar.editing = false; bar.editFinished() }
                onActiveFocusChanged: if (!activeFocus) bar.editing = false
            }
        }

        // Git: branch and changed count for the repo this folder is in.
        Rectangle {
            visible: !!bar.git
            Layout.preferredHeight: 24
            Layout.preferredWidth: gitText.implicitWidth + 16
            radius: bar.theme.radius
            color: "transparent"
            border.color: bar.theme.hairlineStrong
            Text {
                id: gitText
                anchors.centerIn: parent
                text: bar.git ? `⎇ ${bar.git.branch}${bar.git.changed ? " · " + bar.git.changed + " changed" : " · clean"}` : ""
                color: bar.theme.inkDim
                font.family: bar.theme.monoFamily
                font.pixelSize: bar.theme.fontSizeSmall
            }
        }

        // Search: visible so the layout is final, disabled until the index lands.
        Rectangle {
            Layout.preferredWidth: 200
            Layout.preferredHeight: 28
            radius: bar.theme.radius
            color: bar.theme.paperSunken
            border.color: bar.theme.hairline
            opacity: 0.6
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 8
                Text { text: "Search"; color: bar.theme.inkFaint; font.family: bar.theme.fontFamily; font.pixelSize: bar.theme.fontSizeSmall; Layout.fillWidth: true }
                Text { text: "week 8"; color: bar.theme.inkFaint; font.family: bar.theme.monoFamily; font.pixelSize: bar.theme.fontSizeTiny }
                Rectangle {
                    width: 16; height: 16; radius: 2; color: "transparent"; border.color: bar.theme.hairlineStrong
                    Text { anchors.centerIn: parent; text: "/"; color: bar.theme.inkFaint; font.family: bar.theme.monoFamily; font.pixelSize: bar.theme.fontSizeTiny }
                }
            }
            HoverHandler { id: searchHover }
            ToolTip.visible: searchHover.hovered
            ToolTip.text: "Instant search over names and contents arrives with the index (week 8)"
        }

        // View switcher: a segmented control; the current view is a bone plate.
        Row {
            spacing: 0
            Repeater {
                model: [
                    { id: "grid", label: "Grid", ready: true, key: "Alt+1" },
                    { id: "list", label: "List", ready: true, key: "Alt+2" },
                    { id: "columns", label: "Columns", ready: true, key: "Alt+3" },
                    { id: "gallery", label: "Gallery", ready: false, key: "" }
                ]
                delegate: Rectangle {
                    id: seg
                    required property var modelData
                    required property int index
                    readonly property bool on: bar.viewMode === modelData.id
                    width: segText.implicitWidth + 20
                    height: 28
                    color: on ? bar.theme.plate : (segHover.hovered && modelData.ready ? bar.theme.paperHover : "transparent")
                    border.color: bar.theme.hairlineStrong
                    Text {
                        id: segText
                        anchors.centerIn: parent
                        text: seg.modelData.label
                        color: seg.on ? bar.theme.plateInk : (seg.modelData.ready ? bar.theme.ink : bar.theme.inkFaint)
                        font.family: bar.theme.fontFamily
                        font.pixelSize: bar.theme.fontSizeSmall
                        font.weight: seg.on ? Font.DemiBold : Font.Normal
                    }
                    HoverHandler { id: segHover; cursorShape: seg.modelData.ready ? Qt.PointingHandCursor : Qt.ArrowCursor }
                    TapHandler { enabled: seg.modelData.ready; onTapped: bar.viewModeRequested(seg.modelData.id) }
                    ToolTip.visible: segHover.hovered
                    ToolTip.text: seg.modelData.ready ? `${seg.modelData.label} view (${seg.modelData.key})` : `${seg.modelData.label} view arrives with thumbnails (week 5)`
                }
            }
        }
    }

    component BarButton: Rectangle {
        id: bb
        required property var theme
        property string glyph
        property string tip
        signal clicked()
        width: 28; height: 28
        radius: theme.radius
        color: bbHover.hovered && enabled ? theme.paperHover : "transparent"
        opacity: enabled ? 1 : 0.35
        Text { anchors.centerIn: parent; text: bb.glyph; color: bb.theme.ink; font.family: bb.theme.fontFamily; font.pixelSize: 16 }
        HoverHandler { id: bbHover }
        TapHandler { onTapped: if (bb.enabled) bb.clicked() }
        ToolTip.visible: bbHover.hovered && tip
        ToolTip.text: tip
    }
}
