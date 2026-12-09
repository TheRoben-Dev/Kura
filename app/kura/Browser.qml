pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// One pane: path bar, list, status line. Pure QtQuick: talks to kurad only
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

    readonly property alias currentIndex: view.currentIndex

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
            view.currentIndex = res.total === 0 ? -1 : (res.select_index ?? 0)
            view.positionViewAtIndex(Math.max(view.currentIndex, 0), ListView.Contain)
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
        if (view.currentIndex >= v.total) view.currentIndex = v.total - 1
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
        const r = view.currentIndex >= 0 ? rowAt(view.currentIndex, pane.revision) : null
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

    function humanSize(n) {
        const u = ["B", "KB", "MB", "GB", "TB"]
        let i = 0
        while (n >= 1000 && i < u.length - 1) { n /= 1000; i++ }
        return (i === 0 ? n : n.toFixed(n < 10 ? 1 : 0)) + " " + u[i]
    }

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

    Keys.onPressed: ev => {
        const ctrl = ev.modifiers & Qt.ControlModifier
        if (ev.key === Qt.Key_Backspace || (ev.key === Qt.Key_Up && ev.modifiers & Qt.AltModifier) || ev.key === Qt.Key_H && !ev.modifiers) { up(); ev.accepted = true }
        else if (ev.key === Qt.Key_Return || ev.key === Qt.Key_Enter || ev.key === Qt.Key_L && !ev.modifiers) { activate(view.currentIndex); ev.accepted = true }
        else if (ev.key === Qt.Key_H && ctrl) { pane.showHidden = !pane.showHidden; load(); ev.accepted = true }
        else if (ev.key === Qt.Key_J && !ev.modifiers) { view.incrementCurrentIndex(); ev.accepted = true }
        else if (ev.key === Qt.Key_K && !ev.modifiers) { view.decrementCurrentIndex(); ev.accepted = true }
        else if (ev.key === Qt.Key_G && ev.modifiers & Qt.ShiftModifier) { view.currentIndex = pane.total - 1; ev.accepted = true }
        else if (ev.key === Qt.Key_Home) { view.currentIndex = pane.total ? 0 : -1; ev.accepted = true }
        else if (ev.key === Qt.Key_End) { view.currentIndex = pane.total - 1; ev.accepted = true }
        else if (ev.key === Qt.Key_L && ctrl) { pathField.forceActiveFocus(); pathField.selectAll(); ev.accepted = true }
        else if (ev.key === Qt.Key_1 && ctrl) { setSort("name"); ev.accepted = true }
        else if (ev.key === Qt.Key_2 && ctrl) { setSort("size"); ev.accepted = true }
        else if (ev.key === Qt.Key_3 && ctrl) { setSort("modified"); ev.accepted = true }
        else if (ev.key === Qt.Key_4 && ctrl) { setSort("type"); ev.accepted = true }
        else if (ev.key === Qt.Key_F5) { load(); ev.accepted = true }
    }

    Rectangle { anchors.fill: parent; color: pane.theme.paper }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Path bar: editable, Ctrl+L focuses it.
        TextField {
            id: pathField
            Layout.fillWidth: true
            text: pane.path
            color: pane.theme.ink
            font.family: pane.theme.monoFamily
            font.pixelSize: pane.theme.fontSize
            leftPadding: pane.theme.unit * 2
            background: Rectangle { color: pane.theme.paperRaised; Rectangle { anchors.bottom: parent.bottom; width: parent.width; height: 1; color: pane.theme.hairline } }
            onAccepted: { pane.load(text.replace(/^~(?=\/|$)/, pane.client.home || "~")); view.forceActiveFocus() }
            Keys.onEscapePressed: { text = pane.path; view.forceActiveFocus() }
        }

        ListView {
            id: view
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            focus: true
            model: pane.total
            keyNavigationEnabled: true
            highlightMoveDuration: 0
            reuseItems: true
            // Fixed row height lets ListView place row 90,000 without
            // instantiating anything above it.
            ScrollBar.vertical: ScrollBar {}

            delegate: Rectangle {
                id: row
                required property int index
                readonly property var entry: pane.rowAt(index, pane.revision)
                readonly property bool dir: entry ? pane.isDir(entry) : false
                readonly property bool current: ListView.isCurrentItem
                readonly property string name: entry ? entry.name : ""
                readonly property string fullPath: pane.join(pane.path, name)
                width: ListView.view.width
                height: pane.theme.rowHeight
                color: current ? pane.theme.plate : "transparent"

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: pane.theme.unit * 2
                    anchors.rightMargin: pane.theme.unit * 2
                    spacing: pane.theme.unit
                    Label {
                        text: row.dir ? "▸" : " "
                        color: row.current ? pane.theme.plateInk : pane.theme.inkDim
                        font.family: pane.theme.monoFamily
                    }
                    Label {
                        Layout.fillWidth: true
                        text: row.entry ? row.name + (row.entry.kind === "symlink" ? "  →" : "") : "…"
                        elide: Text.ElideMiddle
                        color: row.current ? pane.theme.plateInk : (row.entry && row.entry.hidden ? pane.theme.inkDim : pane.theme.ink)
                        font.pixelSize: pane.theme.fontSize
                    }
                    Label {
                        text: row.entry && !row.dir ? pane.humanSize(row.entry.size) : ""
                        color: row.current ? pane.theme.plateInk : pane.theme.inkDim
                        font.pixelSize: pane.theme.fontSizeSmall
                    }
                }

                TapHandler {
                    onTapped: { view.currentIndex = row.index; view.forceActiveFocus() }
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

        // Status line
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: pane.theme.rowHeight
            color: pane.theme.paperRaised
            Rectangle { width: parent.width; height: 1; color: pane.theme.hairline }
            Label {
                anchors.verticalCenter: parent.verticalCenter
                x: pane.theme.unit * 2
                text: pane.error
                    ? pane.error
                    : `${pane.dirCount} folders · ${pane.fileCount} files · by ${pane.sortKey}${pane.sortDescending ? " ↓" : ""}${pane.showHidden ? " · hidden shown" : ""}`
                color: pane.error ? pane.theme.ink : pane.theme.inkDim
                font.bold: !!pane.error
                font.pixelSize: pane.theme.fontSizeSmall
            }
        }
    }
}
