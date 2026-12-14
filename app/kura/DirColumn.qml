pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls

// A read-only column for the Columns view: lists one folder through its own
// kurad view (open_dir/dir_page, live via dir_changed) and marks one name.
// Used for the parent folder on the left and the selected folder's contents
// on the right; the middle column is the Browser itself.
Rectangle {
    id: col
    required property var client
    required property var theme
    required property var fmt
    property string path: ""
    property string markName: ""          // row drawn as a plate (the folder we're in)
    property bool showHidden: false
    property var sort: ({ key: "name", descending: false, dirs_first: true })
    signal picked(string name, bool dir)

    readonly property int pageSize: 256
    property int handle: 0
    property int total: 0
    property int generation: 0
    property int revision: 0
    property string error: ""
    property var _pages: ({})
    property var _pending: ({})
    property var _wanted: ({})
    color: theme.paper

    onPathChanged: reopen()
    onShowHiddenChanged: reopen()
    onSortChanged: reopen()
    Component.onDestruction: if (handle) client.request("close_dir", { handle }, () => {})

    function reopen() {
        const target = col.path
        const old = col.handle
        col.handle = 0
        col.total = 0
        col.error = ""
        col._pages = {}
        col._pending = {}
        col.revision++
        if (old) col.client.request("close_dir", { handle: old }, () => {})
        if (!target) return
        col.client.request("open_dir", { path: target, show_hidden: col.showHidden, sort: col.sort, select: col.markName || undefined }, (res, err) => {
            if (target !== col.path) { if (res) col.client.request("close_dir", { handle: res.handle }, () => {}); return }
            if (err) { col.error = err.message; return }
            col.handle = res.handle
            col.generation = res.generation
            col.total = res.total
            if (res.select_index !== undefined) list.positionViewAtIndex(res.select_index, ListView.Center)
        })
    }

    function rowAt(i, rev) {
        const page = Math.floor(i / col.pageSize)
        const rows = col._pages[page]
        if (rows) return rows[i - page * col.pageSize] ?? null
        col._wanted[page] = true
        Qt.callLater(col._flush)
        return null
    }

    function _flush() {
        const pages = Object.keys(col._wanted)
        col._wanted = {}
        for (const p of pages) {
            const page = Number(p), handle = col.handle, gen = col.generation
            if (!handle || col._pending[page] === gen) continue
            col._pending[page] = gen
            col.client.request("dir_page", { handle, offset: page * col.pageSize, limit: col.pageSize }, (res, err) => {
                if (err || handle !== col.handle || res.generation !== col.generation) return
                col._pages[page] = res.entries
                col.revision++
            })
        }
    }

    Connections {
        target: col.client
        function onEvent(name, params) {
            if (params.handle !== col.handle || !col.handle) return
            if (name === "dir_changed") {
                col.generation = params.generation
                col.total = params.total
                col._pages = {}
                col._pending = {}
                col.revision++
            } else if (name === "dir_gone") {
                col.handle = 0
                col.total = 0
                col.error = "Folder is gone"
            }
        }
    }

    Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: col.theme.hairline; z: 1 }

    ListView {
        id: list
        anchors.fill: parent
        anchors.rightMargin: 1
        clip: true
        model: col.total
        reuseItems: true
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar {}
        delegate: Rectangle {
            id: r
            required property int index
            readonly property var entry: col.rowAt(index, col.revision)
            readonly property bool dir: col.fmt.isDir(entry)
            readonly property bool marked: !!entry && entry.name === col.markName
            width: ListView.view.width
            height: col.theme.rowHeight - 2
            color: marked ? col.theme.hairlineStrong : (hov.hovered ? col.theme.paperHover : "transparent")
            Row {
                anchors.verticalCenter: parent.verticalCenter
                x: col.theme.unit * 1.5
                spacing: col.theme.unit
                FileGlyph { theme: col.theme; dir: r.dir; ext: col.fmt.ext(r.entry ? r.entry.name : ""); width: 13; height: 13; anchors.verticalCenter: parent.verticalCenter }
                Text {
                    width: list.width - col.theme.unit * 6 - 13 - 14
                    text: r.entry ? r.entry.name : "…"
                    elide: Text.ElideMiddle
                    color: r.marked ? col.theme.ink : (r.entry && r.entry.hidden ? col.theme.inkFaint : col.theme.inkDim)
                    font.family: col.theme.fontFamily
                    font.pixelSize: col.theme.fontSizeSmall + 1
                    font.weight: r.marked ? Font.DemiBold : Font.Normal
                }
            }
            Text {
                visible: r.dir
                anchors.right: parent.right; anchors.rightMargin: col.theme.unit
                anchors.verticalCenter: parent.verticalCenter
                text: "›"; color: col.theme.inkFaint
                font.pixelSize: col.theme.fontSize
            }
            HoverHandler { id: hov; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: if (r.entry) col.picked(r.entry.name, r.dir) }
        }
    }

    Text {
        anchors.centerIn: parent
        visible: col.total === 0 && !!col.path
        width: parent.width - 24
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.Wrap
        text: col.error ? col.error : (col.handle ? "Empty" : "")
        color: col.theme.inkFaint
        font.family: col.theme.fontFamily
        font.pixelSize: col.theme.fontSizeSmall
    }
}
