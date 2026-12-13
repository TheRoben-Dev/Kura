pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// The content pane: a folder as a List (columns) or Grid. Pure QtQuick: talks to kurad only
// through `client.request(method, params, cb)` and `client.event(name, params)`,
// so it runs without Quickshell in tests (see app/tests).
//
// Rows live in kurad. The view only knows the row count and fetches pages of
// PAGE rows as delegates scroll into view, so a 100k-file folder costs QML
// the visible rows and nothing else.
FocusScope {
    id: pane
    required property var client
    property Theme theme: Theme {}
    property Fmt fmt: Fmt {}
    property string viewMode: "list"      // list | grid | columns
    // The row under the cursor (null while its page loads).
    readonly property var currentEntry: currentIndex >= 0 ? rowAt(currentIndex, revision) : null
    property int currentIndex: -1
    signal navigated(string path)

    readonly property int pageSize: 256
    property string path: ""
    property bool showHidden: false
    property string error: ""
    property string sortKey: "name"       // name | size | modified | type
    property bool sortDescending: false

    // The open view in kurad.
    property int handle: 0
    property int generation: 0
    property int total: 0
    property int dirCount: 0
    property int fileCount: 0
    // Bumped whenever cached rows change; delegates re-read through it.
    property int revision: 0
    property var _pages: ({})            // page index -> array of rows
    property var _pending: ({})          // page index -> generation asked for
    property var _wanted: ({})           // pages asked for during this frame

    readonly property var activeView: viewMode === "grid" ? grid : viewMode === "columns" ? colView : view
    onCurrentIndexChanged: {
        if (view.currentIndex !== currentIndex) view.currentIndex = currentIndex
        if (grid.currentIndex !== currentIndex) grid.currentIndex = currentIndex
        if (colView.currentIndex !== currentIndex) colView.currentIndex = currentIndex
    }
    onViewModeChanged: Qt.callLater(() => activeView.positionViewAtIndex(Math.max(currentIndex, 0), ListView.Contain))

    function sortParams() { return { key: pane.sortKey, descending: pane.sortDescending, dirs_first: true } }

    // Open `p` (or reload the current folder). `selectName` puts the cursor on
    // that row once known, e.g. the folder we just came out of.
    function load(p, selectName) {
        const target = p || pane.path
        const keep = selectName || (target === pane.path ? currentName() : "")
        pane.client.request("open_dir", { path: target, show_hidden: pane.showHidden, sort: sortParams(), select: keep || undefined }, (res, err) => {
            if (err) { pane.error = err.message; return }
            if (pane.handle) pane.client.request("close_dir", { handle: pane.handle }, () => {})
            pane.error = ""
            pane.path = res.path
            pane.handle = res.handle
            applyView(res)
            pane.currentIndex = res.total === 0 ? -1 : (res.select_index ?? 0)
            pane.activeView.positionViewAtIndex(Math.max(pane.currentIndex, 0), ListView.Contain)
            pane.navigated(res.path)
        })
    }

    function applyView(v) {
        pane.generation = v.generation
        pane.total = v.total
        pane.dirCount = v.dirs
        pane.fileCount = v.files
        pane._pages = {}
        pane._pending = {}
        pane._wanted = {}
        pane.revision++
        if (pane.currentIndex >= v.total) pane.currentIndex = v.total - 1
    }

    function setSort(key) {
        if (pane.sortKey === key) pane.sortDescending = !pane.sortDescending
        else { pane.sortKey = key; pane.sortDescending = false }
        // Reopen with the new order, keeping the cursor on the same file.
        load(pane.path, currentName())
    }

    // Row `i`, or null while its page is loading. `rev` is only there so
    // bindings re-evaluate when pages arrive.
    function rowAt(i, rev) {
        const page = Math.floor(i / pane.pageSize)
        const rows = pane._pages[page]
        if (rows) return rows[i - page * pane.pageSize] ?? null
        // Never fetch from inside a binding: queue it and fetch after the
        // current evaluation, once per page, however many rows asked.
        pane._wanted[page] = true
        Qt.callLater(pane._flushFetches)
        return null
    }

    function _flushFetches() {
        const pages = Object.keys(pane._wanted)
        pane._wanted = {}
        for (const p of pages) fetchPage(Number(p))
    }

    function fetchPage(page) {
        if (pane._pending[page] === pane.generation) return
        pane._pending[page] = pane.generation
        const handle = pane.handle, gen = pane.generation
        pane.client.request("dir_page", { handle, offset: page * pane.pageSize, limit: pane.pageSize }, (res, err) => {
            if (err || handle !== pane.handle) return
            // Rows from before a change are dropped; the change refetches.
            if (res.generation !== pane.generation) return
            pane._pages[page] = res.entries
            pane.revision++
        })
    }

    function currentName() {
        const r = pane.currentIndex >= 0 ? rowAt(pane.currentIndex, pane.revision) : null
        return r ? r.name : ""
    }

    function isDir(e) { return e.kind === "dir" || (e.kind === "symlink" && e.target_kind === "dir") }
    function join(dir, name) { return dir === "/" ? "/" + name : dir + "/" + name }
    function parentOf(p) { const i = p.lastIndexOf("/"); return i <= 0 ? "/" : p.slice(0, i) }
    function fileUrl(p) { return "file://" + p.split("/").map(encodeURIComponent).join("/") }

    function activate(i) {
        const row = i >= 0 ? rowAt(i, pane.revision) : null
        if (!row) return
        const full = join(pane.path, row.name)
        if (isDir(row)) load(full)
        else Qt.openUrlExternally(fileUrl(full))
    }

    function up() {
        if (pane.path === "/") return
        load(parentOf(pane.path), pane.path.slice(pane.path.lastIndexOf("/") + 1))
    }

    function humanSize(n) { return pane.fmt.size(n) }

    Connections {
        target: pane.client
        function onEvent(name, params) {
            if (params.handle !== pane.handle) return
            if (name === "dir_changed") pane.applyView(params)
            else if (name === "dir_gone") {
                pane.handle = 0
                pane.error = "This folder was deleted or moved"
                pane.up()
            }
        }
    }

    function move(delta) {
        if (pane.total === 0) return
        pane.currentIndex = Math.max(0, Math.min(pane.total - 1, pane.currentIndex + delta))
        pane.activeView.positionViewAtIndex(pane.currentIndex, ListView.Contain)
    }
    readonly property int gridColumns: Math.max(1, Math.floor(grid.width / grid.cellWidth))

    Keys.onPressed: ev => {
        const ctrl = ev.modifiers & Qt.ControlModifier
        const grid = pane.viewMode === "grid"
        if (ev.key === Qt.Key_Backspace || (ev.key === Qt.Key_Up && ev.modifiers & Qt.AltModifier) || ev.key === Qt.Key_H && !ev.modifiers) { up(); ev.accepted = true }
        else if (ev.key === Qt.Key_Return || ev.key === Qt.Key_Enter || ev.key === Qt.Key_L && !ev.modifiers) { activate(pane.currentIndex); ev.accepted = true }
        else if (ev.key === Qt.Key_H && ctrl) { pane.showHidden = !pane.showHidden; load(); ev.accepted = true }
        else if (ev.key === Qt.Key_Down || ev.key === Qt.Key_J && !ev.modifiers) { move(grid ? pane.gridColumns : 1); ev.accepted = true }
        else if (ev.key === Qt.Key_Up || ev.key === Qt.Key_K && !ev.modifiers) { move(grid ? -pane.gridColumns : -1); ev.accepted = true }
        else if (grid && ev.key === Qt.Key_Right) { move(1); ev.accepted = true }
        else if (grid && ev.key === Qt.Key_Left) { move(-1); ev.accepted = true }
        // Miller columns: Left goes to the parent column, Right into a folder.
        else if (pane.viewMode === "columns" && ev.key === Qt.Key_Left && !ev.modifiers) { up(); ev.accepted = true }
        else if (pane.viewMode === "columns" && ev.key === Qt.Key_Right && !ev.modifiers) { if (pane.fmt.isDir(pane.currentEntry)) activate(pane.currentIndex); ev.accepted = true }
        else if (ev.key === Qt.Key_PageDown) { move(Math.max(1, Math.floor(pane.activeView.height / pane.theme.rowHeight)) * (grid ? pane.gridColumns : 1)); ev.accepted = true }
        else if (ev.key === Qt.Key_PageUp) { move(-Math.max(1, Math.floor(pane.activeView.height / pane.theme.rowHeight)) * (grid ? pane.gridColumns : 1)); ev.accepted = true }
        else if (ev.key === Qt.Key_G && ev.modifiers & Qt.ShiftModifier) { move(pane.total); ev.accepted = true }
        else if (ev.key === Qt.Key_Home) { move(-pane.total); ev.accepted = true }
        else if (ev.key === Qt.Key_End) { move(pane.total); ev.accepted = true }
        else if (ev.key === Qt.Key_1 && ctrl) { setSort("name"); ev.accepted = true }
        else if (ev.key === Qt.Key_2 && ctrl) { setSort("size"); ev.accepted = true }
        else if (ev.key === Qt.Key_3 && ctrl) { setSort("modified"); ev.accepted = true }
        else if (ev.key === Qt.Key_4 && ctrl) { setSort("type"); ev.accepted = true }
        else if (ev.key === Qt.Key_1 && ev.modifiers & Qt.AltModifier) { pane.viewMode = "grid"; ev.accepted = true }
        else if (ev.key === Qt.Key_2 && ev.modifiers & Qt.AltModifier) { pane.viewMode = "list"; ev.accepted = true }
        else if (ev.key === Qt.Key_3 && ev.modifiers & Qt.AltModifier) { pane.viewMode = "columns"; ev.accepted = true }
        else if (ev.key === Qt.Key_F5) { load(); ev.accepted = true }
    }

    Rectangle { anchors.fill: parent; color: pane.theme.paper }

    // ---- List view: header with sortable columns, then rows.
    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        visible: pane.viewMode === "list"

        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: 26
            color: pane.theme.paper
            Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: pane.theme.hairline }
            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: pane.theme.unit * 2
                anchors.rightMargin: pane.theme.unit * 2 + 10
                spacing: pane.theme.unit * 2
                ColumnHead { key: "name"; label: "Name"; Layout.fillWidth: true }
                ColumnHead { key: "type"; label: "Type"; Layout.preferredWidth: 130 }
                ColumnHead { key: "size"; label: "Size"; Layout.preferredWidth: 80; align: Text.AlignRight }
                ColumnHead { key: "modified"; label: "Modified"; Layout.preferredWidth: 120 }
            }
        }

        ListView {
            id: view
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            focus: pane.viewMode === "list"
            model: pane.total
            highlightMoveDuration: 0
            reuseItems: true
            boundsBehavior: Flickable.StopAtBounds
            onCurrentIndexChanged: if (pane.viewMode === "list" && pane.currentIndex !== currentIndex) pane.currentIndex = currentIndex
            ScrollBar.vertical: ScrollBar {}

            delegate: Rectangle {
                id: row
                required property int index
                readonly property var entry: pane.rowAt(index, pane.revision)
                readonly property bool dir: pane.fmt.isDir(entry)
                readonly property bool current: index === pane.currentIndex
                readonly property string name: entry ? entry.name : ""
                readonly property string fullPath: pane.join(pane.path, name)
                width: ListView.view.width
                height: pane.theme.rowHeight
                color: current ? pane.theme.plate : (rowHover.hovered ? pane.theme.paperHover : (index % 2 ? pane.theme.paper : "#0d0d0c"))

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: pane.theme.unit * 2
                    anchors.rightMargin: pane.theme.unit * 2
                    spacing: pane.theme.unit * 2
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: pane.theme.unit
                        FileGlyph {
                            theme: pane.theme
                            dir: row.dir
                            ext: pane.fmt.ext(row.name)
                            link: !!row.entry && row.entry.kind === "symlink"
                            inverted: row.current
                            Layout.preferredWidth: 15; Layout.preferredHeight: 15
                        }
                        Text {
                            Layout.fillWidth: true
                            text: row.entry ? row.name : "…"
                            elide: Text.ElideMiddle
                            color: row.current ? pane.theme.plateInk : (row.entry && row.entry.hidden ? pane.theme.inkDim : pane.theme.ink)
                            font.family: pane.theme.fontFamily
                            font.pixelSize: pane.theme.fontSize
                            font.weight: row.dir ? Font.Medium : Font.Normal
                        }
                    }
                    Cell { text: pane.fmt.typeOf(row.entry); Layout.preferredWidth: 130; on: row.current }
                    Cell { text: row.entry && !row.dir ? pane.fmt.size(row.entry.size) : "—"; Layout.preferredWidth: 80; horizontalAlignment: Text.AlignRight; on: row.current; mono: true }
                    Cell { text: row.entry ? pane.fmt.date(row.entry.mtime) : ""; Layout.preferredWidth: 120; on: row.current; mono: true }
                }

                HoverHandler { id: rowHover }
                TapHandler {
                    onTapped: { pane.currentIndex = row.index; pane.forceActiveFocus() }
                    onDoubleTapped: pane.activate(row.index)
                }

                // Drag out, same mechanism the week-1 spike proves (spike/dnd).
                DragHandler { id: dragger; target: null; enabled: !!row.entry }
                Drag.active: dragger.active
                Drag.dragType: Drag.Automatic
                Drag.supportedActions: Qt.CopyAction | Qt.MoveAction | Qt.LinkAction
                Drag.proposedAction: Qt.CopyAction
                Drag.mimeData: ({ "text/uri-list": pane.fileUrl(row.fullPath) + "\r\n", "text/plain": row.fullPath })
            }
        }
    }

    // ---- Grid view: large glyph tiles, same paged rows.
    GridView {
        id: grid
        anchors.fill: parent
        anchors.margins: pane.theme.unit
        visible: pane.viewMode === "grid"
        focus: pane.viewMode === "grid"
        clip: true
        model: pane.total
        cellWidth: 124
        cellHeight: 132
        reuseItems: true
        boundsBehavior: Flickable.StopAtBounds
        highlightMoveDuration: 0
        onCurrentIndexChanged: if (pane.viewMode === "grid" && pane.currentIndex !== currentIndex) pane.currentIndex = currentIndex
        ScrollBar.vertical: ScrollBar {}

        delegate: Item {
            id: tile
            required property int index
            readonly property var entry: pane.rowAt(index, pane.revision)
            readonly property bool dir: pane.fmt.isDir(entry)
            readonly property bool current: index === pane.currentIndex
            readonly property string name: entry ? entry.name : ""
            readonly property string fullPath: pane.join(pane.path, name)
            width: grid.cellWidth
            height: grid.cellHeight

            Rectangle {
                anchors.fill: parent
                anchors.margins: 4
                radius: pane.theme.radius
                color: tile.current ? pane.theme.plate : (tileHover.hovered ? pane.theme.paperHover : "transparent")
                border.color: tile.current ? pane.theme.plate : (tileHover.hovered ? pane.theme.hairline : "transparent")

                FileGlyph {
                    anchors.horizontalCenter: parent.horizontalCenter
                    y: 12
                    width: 56; height: 56
                    theme: pane.theme
                    dir: tile.dir
                    ext: pane.fmt.ext(tile.name)
                    link: !!tile.entry && tile.entry.kind === "symlink"
                    inverted: tile.current
                }
                Text {
                    anchors.left: parent.left; anchors.right: parent.right
                    anchors.leftMargin: 6; anchors.rightMargin: 6
                    y: 76
                    horizontalAlignment: Text.AlignHCenter
                    text: tile.entry ? tile.name : "…"
                    wrapMode: Text.WrapAtWordBoundaryOrAnywhere
                    maximumLineCount: 2
                    elide: Text.ElideRight
                    color: tile.current ? pane.theme.plateInk : pane.theme.ink
                    font.family: pane.theme.fontFamily
                    font.pixelSize: pane.theme.fontSizeSmall
                }
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.bottom: parent.bottom; anchors.bottomMargin: 6
                    text: tile.entry && !tile.dir ? pane.fmt.size(tile.entry.size) : ""
                    color: tile.current ? pane.theme.plateInk : pane.theme.inkFaint
                    font.family: pane.theme.monoFamily
                    font.pixelSize: pane.theme.fontSizeTiny
                }
            }
            HoverHandler { id: tileHover }
            TapHandler {
                onTapped: { pane.currentIndex = tile.index; pane.forceActiveFocus() }
                onDoubleTapped: pane.activate(tile.index)
            }
            DragHandler { id: tileDrag; target: null; enabled: !!tile.entry }
            Drag.active: tileDrag.active
            Drag.dragType: Drag.Automatic
            Drag.supportedActions: Qt.CopyAction | Qt.MoveAction | Qt.LinkAction
            Drag.proposedAction: Qt.CopyAction
            Drag.mimeData: ({ "text/uri-list": pane.fileUrl(tile.fullPath) + "\r\n", "text/plain": tile.fullPath })
        }
    }

    // ---- Columns view: parent | this folder | selected folder's contents.
    RowLayout {
        id: columns
        anchors.fill: parent
        visible: pane.viewMode === "columns"
        spacing: 0
        readonly property real colWidth: Math.max(180, Math.min(320, width / 3))

        DirColumn {
            Layout.preferredWidth: columns.colWidth
            Layout.fillHeight: true
            client: pane.client
            theme: pane.theme
            fmt: pane.fmt
            showHidden: pane.showHidden
            path: pane.viewMode === "columns" && pane.path !== "/" ? pane.parentOf(pane.path) : ""
            markName: pane.path.slice(pane.path.lastIndexOf("/") + 1)
            onPicked: (name, dir) => { if (dir) pane.load(pane.join(pane.parentOf(pane.path), name)) }
        }

        ListView {
            id: colView
            Layout.preferredWidth: columns.colWidth
            Layout.fillHeight: true
            clip: true
            focus: pane.viewMode === "columns"
            model: pane.viewMode === "columns" ? pane.total : 0
            reuseItems: true
            highlightMoveDuration: 0
            boundsBehavior: Flickable.StopAtBounds
            onCurrentIndexChanged: if (pane.viewMode === "columns" && pane.currentIndex !== currentIndex) pane.currentIndex = currentIndex
            ScrollBar.vertical: ScrollBar {}
            Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: pane.theme.hairline; z: 1 }
            delegate: Rectangle {
                id: crow
                required property int index
                readonly property var entry: pane.rowAt(index, pane.revision)
                readonly property bool dir: pane.fmt.isDir(entry)
                readonly property bool current: index === pane.currentIndex
                width: ListView.view.width - 1
                height: pane.theme.rowHeight - 2
                color: current ? pane.theme.plate : (chov.hovered ? pane.theme.paperHover : "transparent")
                Row {
                    anchors.verticalCenter: parent.verticalCenter
                    x: pane.theme.unit * 1.5
                    spacing: pane.theme.unit
                    FileGlyph { theme: pane.theme; dir: crow.dir; ext: pane.fmt.ext(crow.entry ? crow.entry.name : ""); inverted: crow.current; width: 13; height: 13; anchors.verticalCenter: parent.verticalCenter }
                    Text {
                        width: colView.width - pane.theme.unit * 6 - 27
                        text: crow.entry ? crow.entry.name : "…"
                        elide: Text.ElideMiddle
                        color: crow.current ? pane.theme.plateInk : pane.theme.ink
                        font.family: pane.theme.fontFamily
                        font.pixelSize: pane.theme.fontSizeSmall + 1
                    }
                }
                Text {
                    visible: crow.dir
                    anchors.right: parent.right; anchors.rightMargin: pane.theme.unit
                    anchors.verticalCenter: parent.verticalCenter
                    text: "›"; color: crow.current ? pane.theme.plateInk : pane.theme.inkFaint
                    font.pixelSize: pane.theme.fontSize
                }
                HoverHandler { id: chov }
                TapHandler {
                    onTapped: { pane.currentIndex = crow.index; pane.forceActiveFocus() }
                    onDoubleTapped: pane.activate(crow.index)
                }
                DragHandler { id: cdrag; target: null; enabled: !!crow.entry }
                Drag.active: cdrag.active
                Drag.dragType: Drag.Automatic
                Drag.supportedActions: Qt.CopyAction | Qt.MoveAction | Qt.LinkAction
                Drag.proposedAction: Qt.CopyAction
                Drag.mimeData: crow.entry ? ({ "text/uri-list": pane.fileUrl(pane.join(pane.path, crow.entry.name)) + "\r\n" }) : ({})
            }
        }

        // Right: the selected folder's contents, or a file card.
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            DirColumn {
                id: childCol
                anchors.fill: parent
                visible: pane.fmt.isDir(pane.currentEntry)
                client: pane.client
                theme: pane.theme
                fmt: pane.fmt
                showHidden: pane.showHidden
                // Debounced so holding j/k doesn't open a view per row.
                path: ""
                onPicked: (name, dir) => {
                    const base = pane.join(pane.path, pane.currentEntry.name)
                    if (dir) pane.load(pane.join(base, name))
                }
            }
            Timer {
                id: childTimer
                interval: 90
                onTriggered: childCol.path = pane.viewMode === "columns" && pane.fmt.isDir(pane.currentEntry)
                    ? pane.join(pane.path, pane.currentEntry.name) : ""
            }
            Connections {
                target: pane
                function onCurrentEntryChanged() { childTimer.restart() }
                function onViewModeChanged() { childTimer.restart() }
            }
            Column {
                visible: !!pane.currentEntry && !pane.fmt.isDir(pane.currentEntry)
                anchors.centerIn: parent
                spacing: 10
                FileGlyph {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: 72; height: 72
                    theme: pane.theme
                    ext: pane.currentEntry ? pane.fmt.ext(pane.currentEntry.name) : ""
                }
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: pane.currentEntry ? pane.currentEntry.name : ""
                    color: pane.theme.ink
                    font.family: pane.theme.fontFamily
                    font.pixelSize: pane.theme.fontSize
                }
                Text {
                    anchors.horizontalCenter: parent.horizontalCenter
                    text: pane.currentEntry ? `${pane.fmt.typeOf(pane.currentEntry)} · ${pane.fmt.size(pane.currentEntry.size)}` : ""
                    color: pane.theme.inkDim
                    font.family: pane.theme.fontFamily
                    font.pixelSize: pane.theme.fontSizeSmall
                }
            }
        }
    }

    // Empty and error states, centred over either view.
    Column {
        anchors.centerIn: parent
        visible: pane.total === 0 && pane.viewMode !== "columns"
        spacing: 6
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            text: pane.error ? "Can't open this folder" : (pane.handle ? "Empty folder" : "Waiting for kurad…")
            color: pane.theme.inkDim
            font.family: pane.theme.fontFamily
            font.pixelSize: pane.theme.fontSize
        }
        Text {
            anchors.horizontalCenter: parent.horizontalCenter
            text: pane.error ? pane.error : (pane.handle ? "空" : "")
            color: pane.theme.inkFaint
            font.family: pane.error ? pane.theme.monoFamily : pane.theme.kanjiFamily
            font.pixelSize: pane.error ? pane.theme.fontSizeSmall : 28
        }
    }

    component ColumnHead: Item {
        id: ch
        property string key
        property string label
        property int align: Text.AlignLeft
        readonly property bool on: pane.sortKey === key
        implicitHeight: 26
        Text {
            anchors.fill: parent
            verticalAlignment: Text.AlignVCenter
            horizontalAlignment: ch.align
            text: ch.label.toUpperCase() + (ch.on ? (pane.sortDescending ? "  ↓" : "  ↑") : "")
            color: ch.on ? pane.theme.ink : pane.theme.inkFaint
            font.family: pane.theme.fontFamily
            font.pixelSize: pane.theme.fontSizeTiny
            font.letterSpacing: 1.4
            font.weight: Font.DemiBold
        }
        HoverHandler { cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: pane.setSort(ch.key) }
    }

    component Cell: Text {
        property bool on: false
        property bool mono: false
        elide: Text.ElideRight
        color: on ? pane.theme.plateInk : pane.theme.inkDim
        font.family: mono ? pane.theme.monoFamily : pane.theme.fontFamily
        font.pixelSize: pane.theme.fontSizeSmall
    }
}
