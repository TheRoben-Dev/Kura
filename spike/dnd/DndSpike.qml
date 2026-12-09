pragma ComponentBehavior: Bound
// Week-1 spike: prove drag-and-drop between a Qt Quick window and other
// Wayland clients, in both directions, before building anything on it.
//
// Loaded by two roots so a failure can be pinned on the right layer:
//   standalone.qml  plain QtQuick Window   -> Qt Wayland only
//   shell.qml       Quickshell windows     -> Quickshell FloatingWindow
//                                             and PanelWindow (layer-shell)
// Every event is logged with the prefix [kura-dnd] for run.sh to collect.
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import QtCore
import Qt.labs.folderlistmodel

Rectangle {
    id: root
    property string variant: "unknown"
    property url folder: StandardPaths.writableLocation(StandardPaths.PicturesLocation)
    property var selected: ({})          // fileUrl -> true, for multi-file drags

    color: "#0b0b0a"
    implicitWidth: 900
    implicitHeight: 620

    readonly property color ink: "#e8e2d4"
    readonly property color dim: "#8a857a"
    readonly property color hair: "#2a2925"

    function log(msg) {
        const line = `[kura-dnd] [${variant}] ${msg}`
        console.log(line)
        logModel.append({ t: new Date().toLocaleTimeString(Qt.locale(), "HH:mm:ss"), m: msg })
        logView.positionViewAtEnd()
    }

    function selectedUrls(fallback) {
        const urls = Object.keys(selected)
        return urls.length > 0 && selected[fallback] ? urls : [fallback]
    }

    function actionName(a) {
        const n = []
        if (a & Qt.CopyAction) n.push("copy")
        if (a & Qt.MoveAction) n.push("move")
        if (a & Qt.LinkAction) n.push("link")
        return n.length ? n.join("|") : "ignore"
    }

    Component.onCompleted: log(`ready; Qt ${Qt.platform.pluginName}; folder ${folder}`)

    FolderListModel {
        id: files
        folder: root.folder
        showDirs: true
        showDotAndDotDot: false
        sortField: FolderListModel.Name
    }

    ListModel { id: logModel }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 14
        spacing: 10

        RowLayout {
            Layout.fillWidth: true
            Label { text: "蔵 DnD spike · " + root.variant; color: root.ink; font.pixelSize: 15; font.bold: true }
            Item { Layout.fillWidth: true }
            Label { text: decodeURIComponent(root.folder.toString().replace("file://", "")); color: root.dim }
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 10

            // ---- Source: drag these OUT to Firefox, Discord, a terminal, Nautilus...
            Rectangle {
                Layout.fillWidth: true
                Layout.fillHeight: true
                color: "transparent"
                border.color: root.hair
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 8
                    Label { text: "DRAG OUT 出 · click to select, drag any selected to move them all"; color: root.dim; font.pixelSize: 11 }
                    ListView {
                        id: list
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        clip: true
                        model: files
                        delegate: Rectangle {
                            id: tile
                            required property url fileUrl
                            required property string fileName
                            required property bool fileIsDir
                            required property int fileSize
                            readonly property bool isSel: !!root.selected[fileUrl]
                            width: ListView.view.width
                            height: 30
                            color: isSel ? root.ink : (hover.hovered ? "#1a1917" : "transparent")

                            Label {
                                anchors.verticalCenter: parent.verticalCenter
                                x: 8
                                text: (tile.fileIsDir ? "▸ " : "  ") + tile.fileName
                                color: tile.isSel ? "#0b0b0a" : root.ink
                            }

                            // Grab the drag preview on hover: a grab needs a visible
                            // window, and a drag always starts from a hovered row.
                            HoverHandler {
                                id: hover
                                onHoveredChanged: if (hovered && tile.Window.window && tile.Window.window.visible)
                                    tile.grabToImage(r => tile.Drag.imageSource = r.url, Qt.size(tile.width, tile.height))
                            }
                            TapHandler {
                                onTapped: {
                                    const s = Object.assign({}, root.selected)
                                    if (s[tile.fileUrl]) delete s[tile.fileUrl]; else s[tile.fileUrl] = true
                                    root.selected = s
                                }
                            }

                            // Drag.Automatic hands the drag to QDrag, which is what
                            // speaks wl_data_device to the compositor. Internal-only
                            // drags (Drag.Internal) never leave the window.
                            // Bound, not set on drag start: Drag.active and an
                            // onActiveChanged handler fire in no fixed order.
                            readonly property var dragUrls: root.selectedUrls(fileUrl.toString())

                            DragHandler {
                                id: drag
                                target: null
                                onActiveChanged: if (active) root.log(`drag start: ${tile.dragUrls.length} item(s), offering text/uri-list + text/plain`)
                            }
                            Drag.mimeData: ({
                                "text/uri-list": dragUrls.join("\r\n") + "\r\n",
                                "text/plain": dragUrls.map(u => decodeURIComponent(u.replace("file://", ""))).join("\n")
                            })
                            Drag.active: drag.active
                            Drag.dragType: Drag.Automatic
                            Drag.supportedActions: Qt.CopyAction | Qt.MoveAction | Qt.LinkAction
                            Drag.proposedAction: Qt.CopyAction
                            Drag.hotSpot.x: 12
                            Drag.hotSpot.y: 12
                            Drag.onDragFinished: dropAction => root.log(`drag finished: target accepted '${root.actionName(dropAction)}'`)
                        }
                    }
                }
            }

            // ---- Target: drop files IN from Nautilus, Firefox downloads, Discord...
            Rectangle {
                Layout.preferredWidth: 320
                Layout.fillHeight: true
                color: drop.containsDrag ? root.ink : "transparent"
                border.color: root.hair
                Label {
                    anchors.centerIn: parent
                    width: parent.width - 30
                    wrapMode: Text.Wrap
                    horizontalAlignment: Text.AlignHCenter
                    text: drop.containsDrag ? "release to drop" : "DROP IN 入\ndrag files here from other apps"
                    color: drop.containsDrag ? "#0b0b0a" : root.dim
                }
                DropArea {
                    id: drop
                    anchors.fill: parent
                    onEntered: d => {
                        root.log(`drop enter: source=${d.source ? "internal" : "external"} formats=[${d.formats.join(", ")}] proposed=${root.actionName(d.proposedAction)} supported=${root.actionName(d.supportedActions)}`)
                        d.accept(d.proposedAction)
                    }
                    onExited: root.log("drop exit")
                    onDropped: d => {
                        const urls = d.hasUrls ? d.urls.map(u => u.toString()) : []
                        root.log(`DROPPED: ${urls.length} url(s) ${urls.slice(0, 5).join(" ")}${urls.length > 5 ? " …" : ""}`)
                        if (!d.hasUrls && d.hasText) root.log(`DROPPED text: ${d.text.slice(0, 200)}`)
                        for (const f of d.formats)
                            if (f.startsWith("application/vnd.portal") || f.startsWith("x-special"))
                                root.log(`  extra format ${f}: ${String(d.getDataAsString(f)).slice(0, 120)}`)
                        // Accept as copy: the spike must never move or delete anything.
                        d.accept(Qt.CopyAction)
                    }
                }
            }
        }

        // ---- Event log
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: 170
            color: "#060605"
            border.color: root.hair
            ListView {
                id: logView
                anchors.fill: parent
                anchors.margins: 6
                clip: true
                model: logModel
                delegate: Label {
                    required property string t
                    required property string m
                    width: ListView.view.width
                    wrapMode: Text.WrapAnywhere
                    text: `${t}  ${m}`
                    color: root.ink
                    font.family: "monospace"
                    font.pixelSize: 11
                }
            }
        }
    }
}
