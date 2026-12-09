pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Right-hand details pane for the selected item, or for the folder itself
// when nothing is selected. Versions come from kurad's snapshot detection,
// so it says plainly when time travel isn't set up.
Rectangle {
    id: ins
    required property var theme
    required property var fmt
    property var entry: null              // selected row, or null
    property string folder: ""
    property int dirCount: 0
    property int fileCount: 0
    property var snapshot: null           // kurad snapshot_status result
    property var git: null
    signal open()

    color: theme.paperSunken
    readonly property string fullPath: entry ? (folder === "/" ? "/" : folder + "/") + entry.name : folder
    readonly property string title: entry ? entry.name : (folder === "/" ? "/" : folder.slice(folder.lastIndexOf("/") + 1))

    Rectangle { anchors.left: parent.left; width: 1; height: parent.height; color: ins.theme.hairline }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: ins.theme.unit * 2
        anchors.leftMargin: ins.theme.unit * 2 + 1
        spacing: ins.theme.unit * 1.5

        // Preview well. Real previews (images, video, STL) come with Quick Look.
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: width * 0.62
            color: ins.theme.paper
            border.color: ins.theme.hairline
            FileGlyph {
                anchors.centerIn: parent
                width: parent.height * 0.42; height: width
                theme: ins.theme
                dir: !ins.entry || ins.fmt.isDir(ins.entry)
                ext: ins.entry ? ins.fmt.ext(ins.entry.name) : ""
                link: !!ins.entry && ins.entry.kind === "symlink"
            }
            Text {
                anchors.bottom: parent.bottom; anchors.right: parent.right; anchors.margins: 6
                text: "Quick Look · Space · week 5"
                color: ins.theme.inkFaint
                font.family: ins.theme.monoFamily
                font.pixelSize: ins.theme.fontSizeTiny
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 2
            Text {
                Layout.fillWidth: true
                text: ins.title || "—"
                color: ins.theme.ink
                font.family: ins.theme.fontFamily
                font.pixelSize: ins.theme.fontSizeTitle
                font.weight: Font.DemiBold
                wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                maximumLineCount: 3
                elide: Text.ElideRight
            }
            Text {
                text: ins.entry ? ins.fmt.typeOf(ins.entry) : `Folder · ${ins.dirCount} folders, ${ins.fileCount} files`
                color: ins.theme.inkDim
                font.family: ins.theme.fontFamily
                font.pixelSize: ins.theme.fontSizeSmall
            }
        }

        Rectangle { Layout.fillWidth: true; height: 1; color: ins.theme.hairline }

        GridLayout {
            Layout.fillWidth: true
            columns: 2
            columnSpacing: ins.theme.unit * 2
            rowSpacing: 6
            Field { theme: ins.theme; label: "Size"; visible: !!ins.entry && !ins.fmt.isDir(ins.entry) }
            Value { theme: ins.theme; text: ins.entry ? `${ins.fmt.size(ins.entry.size)}  (${ins.entry.size.toLocaleString(Qt.locale("C"), "f", 0)} B)` : ""; visible: !!ins.entry && !ins.fmt.isDir(ins.entry) }
            Field { theme: ins.theme; label: "Modified"; visible: !!ins.entry }
            Value { theme: ins.theme; text: ins.entry ? ins.fmt.date(ins.entry.mtime) : ""; visible: !!ins.entry }
            Field { theme: ins.theme; label: "Location" }
            Value { theme: ins.theme; text: ins.folder; mono: true }
            Field { theme: ins.theme; label: "Git"; visible: !!ins.git }
            Value { theme: ins.theme; visible: !!ins.git; text: ins.git ? `${ins.git.branch} · ${ins.git.changed ? ins.git.changed + " changed" : "clean"}` : ""; mono: true }
            Field { theme: ins.theme; label: "Versions" }
            Value {
                theme: ins.theme
                text: {
                    const s = ins.snapshot
                    if (!s) return "Checking…"
                    if (s.state === "available") return `Snapper config “${s.config}” · browse in week 11`
                    if (s.state === "no_config") return `No snapshots for ${s.subvolume}. Kura will offer to set this up (week 11).`
                    return "Not on Btrfs: no versions"
                }
            }
        }

        Item { Layout.fillHeight: true }

        RowLayout {
            Layout.fillWidth: true
            spacing: ins.theme.unit
            ActionButton { theme: ins.theme; text: ins.entry && !ins.fmt.isDir(ins.entry) ? "Open" : "Open folder"; primary: true; enabled: !!ins.entry; onClicked: ins.open() }
            ActionButton { theme: ins.theme; text: "Versions"; enabled: false; tip: "Time travel arrives in week 11" }
            ActionButton { theme: ins.theme; text: "Terminal"; enabled: false; tip: "Terminal here (Ctrl+`) arrives in week 4" }
        }
    }

    component Field: Text {
        required property var theme
        property string label
        text: label
        color: theme.inkFaint
        font.family: theme.fontFamily
        font.pixelSize: theme.fontSizeSmall
        Layout.alignment: Qt.AlignTop
    }
    component Value: Text {
        required property var theme
        property bool mono: false
        Layout.fillWidth: true
        color: theme.ink
        font.family: mono ? theme.monoFamily : theme.fontFamily
        font.pixelSize: theme.fontSizeSmall
        wrapMode: Text.WrapAtWordBoundaryOrAnywhere
    }
}
