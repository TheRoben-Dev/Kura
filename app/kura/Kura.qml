pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts

// The whole window: path bar on top, sidebar, content, inspector, status bar.
// Knows nothing about Quickshell; shell.qml hosts it with a real kurad
// client, tests and screenshots host it with a fake one.
FocusScope {
    id: root
    required property var client
    property string home: "/"
    property string startPath: home
    property bool showSidebar: true
    property bool showInspector: true

    readonly property Theme theme: Theme {}
    readonly property Fmt fmt: Fmt {}
    readonly property alias browserPane: browser

    // History of visited folders, browser style.
    property var backStack: []
    property var forwardStack: []
    property bool _travelling: false
    property var git: null
    property var snapshot: null
    property string _lastPath: ""

    // ---- File ops. kurad does the work; this tracks what the user sees.
    // Clipboard is in-window for now: {mode: "copy" | "cut", paths: [...]}.
    property var clipboard: null
    property var opList: []               // op_progress params of running ops
    property bool showOps: false          // only ops that outlive 250 ms get a bar
    property string notice: ""
    property var _mine: ({})              // op id -> true: started here, reveal its result
    property var _finished: ({})          // op_done that beat its op_start answer
    property string _nameMode: ""         // rename | mkdir

    function _count(paths) { return paths.length === 1 ? `“${paths[0].slice(paths[0].lastIndexOf("/") + 1)}”` : `${paths.length} items` }
    function say(msg) { root.notice = msg; noticeTimer.restart() }

    function copySelection(cut) {
        const t = browser.targets()
        if (!t.length) return
        root.clipboard = { mode: cut ? "cut" : "copy", paths: t }
        const set = {}
        if (cut) for (const p of t) set[p] = true
        browser.cutSet = set
        say(`${cut ? "Cut" : "Copied"} ${_count(t)} · Ctrl+V to paste`)
    }
    function paste() {
        const c = root.clipboard
        if (!c || !browser.path) return
        startOp({ kind: c.mode === "cut" ? "move" : "copy", sources: c.paths, dest: browser.path })
        // A cut is used up by its paste; a copy can be pasted again.
        if (c.mode === "cut") { root.clipboard = null; browser.cutSet = {} }
    }
    function trashSelection() {
        const t = browser.targets()
        if (!t.length) return
        startOp({ kind: "trash", paths: t })
        browser.clearSelection()
    }
    function renameCurrent() {
        const e = browser.currentEntry
        if (!e) return
        root._nameMode = "rename"
        nameBar.open("Rename", e.name, !root.fmt.isDir(e))
    }
    function newFolder() {
        if (!browser.path) return
        root._nameMode = "mkdir"
        nameBar.open("New folder in " + (browser.path.slice(browser.path.lastIndexOf("/") + 1) || "/"), "New folder", false)
    }
    function nameAccepted(name) {
        if (root._nameMode === "rename" && browser.currentEntry && name !== browser.currentEntry.name)
            startOp({ kind: "rename", path: browser.join(browser.path, browser.currentEntry.name), name })
        else if (root._nameMode === "mkdir")
            startOp({ kind: "mkdir", dir: browser.path, name })
        browser.forceActiveFocus()
    }
    function undo() {
        root.client.request("undo", undefined, (res, err) => {
            if (err) { say(err.code === "not_found" ? "Nothing to undo" : err.message); return }
            _started(res.op)
        })
    }
    function cancelOp(op) { root.client.request("op_cancel", { op }, () => {}) }
    function startOp(params) {
        root.client.request("op_start", params, (res, err) => {
            if (err) { say(err.message); return }
            _started(res.op)
        })
    }
    function _started(op) {
        root._mine[op] = true
        const early = root._finished[op]
        if (early) { delete root._finished[op]; _done(early) }
    }

    function _progress(p) {
        const list = root.opList.filter(o => o.op !== p.op).concat([p])
        root.opList = list
        if (!root.showOps && !opDelay.running) opDelay.start()
    }
    function _done(d) {
        root.opList = root.opList.filter(o => o.op !== d.op)
        if (!root.opList.length) { root.showOps = false; opDelay.stop() }
        if (!root._mine[d.op]) {
            // Another client's op, or ours with the op_start answer still on
            // its way; _started picks it up then. Keep only the last few.
            const keys = Object.keys(root._finished)
            if (keys.length > 32) delete root._finished[keys[0]]
            root._finished[d.op] = d
            return
        }
        delete root._mine[d.op]
        _report(d, true)
    }
    function _report(d, mine) {
        if (d.error) say(`${d.label} failed: ${d.error}`)
        else if (d.cancelled) say(`${d.label}: cancelled${d.undoable ? " · Ctrl+Z undoes what was done" : ""}`)
        else if (mine) say(d.label + (d.undoable ? " · Ctrl+Z to undo" : ""))
        // Put the cursor on the result when it landed in this folder.
        const first = (d.paths || [])[0]
        if (mine && first && browser.parentOf(first) === browser.path)
            browser.reveal(first.slice(first.lastIndexOf("/") + 1))
    }

    Connections {
        target: root.client
        function onEvent(name, params) {
            if (name === "op_progress") root._progress(params)
            else if (name === "op_done") root._done(params)
        }
    }
    Timer { id: opDelay; interval: 250; onTriggered: root.showOps = root.opList.length > 0 }
    Timer { id: noticeTimer; interval: 6000; onTriggered: root.notice = "" }

    function go(path) { browser.load(path) }
    function back() {
        if (!backStack.length) return
        const p = backStack[backStack.length - 1]
        backStack = backStack.slice(0, -1)
        forwardStack = forwardStack.concat([browser.path])
        _travelling = true
        browser.load(p)
    }
    function forward() {
        if (!forwardStack.length) return
        const p = forwardStack[forwardStack.length - 1]
        forwardStack = forwardStack.slice(0, -1)
        backStack = backStack.concat([browser.path])
        _travelling = true
        browser.load(p)
    }

    function start() {
        sidebar.refresh()
        // A window opened mid-copy still shows the copy.
        root.client.request("ops", undefined, (res, err) => { if (!err && res) for (const p of res) root._progress(p) })
        browser.load(browser.path || root.startPath)
    }

    function onFolder(path) {
        if (!_travelling && _lastPath && _lastPath !== path) {
            backStack = backStack.concat([_lastPath])
            forwardStack = []
        }
        _travelling = false
        _lastPath = path
        root.git = null
        root.snapshot = null
        root.client.request("git_status", { path }, (res, err) => { if (!err && browser.path === path) root.git = res })
        root.client.request("snapshot_status", { path }, (res, err) => { if (!err && browser.path === path) root.snapshot = res })
    }

    Keys.onPressed: ev => {
        if (nameBar.visible || pathBar.editing) return
        const ctrl = ev.modifiers & Qt.ControlModifier, alt = ev.modifiers & Qt.AltModifier
        const shift = ev.modifiers & Qt.ShiftModifier
        // Some mice and keyboards send dedicated Back/Forward keys.
        if (ev.key === Qt.Key_Back) { back(); ev.accepted = true }
        else if (ev.key === Qt.Key_Forward) { forward(); ev.accepted = true }
        else if (alt && ev.key === Qt.Key_Left) { back(); ev.accepted = true }
        else if (alt && ev.key === Qt.Key_Right) { forward(); ev.accepted = true }
        else if (ctrl && ev.key === Qt.Key_L) { pathBar.edit(); ev.accepted = true }
        else if (ctrl && ev.key === Qt.Key_B) { root.showSidebar = !root.showSidebar; ev.accepted = true }
        else if (ctrl && ev.key === Qt.Key_I) { root.showInspector = !root.showInspector; ev.accepted = true }
        else if (ctrl && ev.key === Qt.Key_C) { copySelection(false); ev.accepted = true }
        else if (ctrl && ev.key === Qt.Key_X) { copySelection(true); ev.accepted = true }
        else if (ctrl && ev.key === Qt.Key_V) { paste(); ev.accepted = true }
        else if (ctrl && ev.key === Qt.Key_Z) { undo(); ev.accepted = true }
        else if (ctrl && shift && ev.key === Qt.Key_N) { newFolder(); ev.accepted = true }
        else if (ev.key === Qt.Key_F2) { renameCurrent(); ev.accepted = true }
        else if (ev.key === Qt.Key_Delete && !shift) { trashSelection(); ev.accepted = true }
        else if (ev.key === Qt.Key_Escape && root.showOps && root.opList.length) { cancelOp(root.opList[root.opList.length - 1].op); ev.accepted = true }
    }

    Rectangle { anchors.fill: parent; color: root.theme.paper }

    // Mouse side buttons (buttons 8/9) anywhere in the window. Child handlers
    // only take the left button, so these presses reach the root.
    TapHandler {
        acceptedButtons: Qt.BackButton | Qt.ForwardButton
        gesturePolicy: TapHandler.WithinBounds
        onTapped: (point, button) => button === Qt.ForwardButton ? root.forward() : root.back()
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        PathBar {
            id: pathBar
            Layout.fillWidth: true
            theme: root.theme
            path: browser.path
            home: root.home
            git: root.git
            viewMode: browser.viewMode
            canBack: root.backStack.length > 0
            canForward: root.forwardStack.length > 0
            onNavigate: p => root.go(p)
            onBack: root.back()
            onForward: root.forward()
            onUp: browser.up()
            onViewModeRequested: m => { browser.viewMode = m; browser.forceActiveFocus() }
            onEditFinished: browser.forceActiveFocus()
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            spacing: 0

            Sidebar {
                id: sidebar
                visible: root.showSidebar
                Layout.preferredWidth: root.theme.sidebarWidth
                Layout.fillHeight: true
                theme: root.theme
                client: root.client
                currentPath: browser.path
                onNavigate: p => { root.go(p); browser.forceActiveFocus() }
            }

            Browser {
                id: browser
                Layout.fillWidth: true
                Layout.fillHeight: true
                focus: true
                client: root.client
                theme: root.theme
                fmt: root.fmt
                onNavigated: p => root.onFolder(p)
            }

            Inspector {
                visible: root.showInspector
                Layout.preferredWidth: root.theme.inspectorWidth
                Layout.fillHeight: true
                theme: root.theme
                fmt: root.fmt
                entry: browser.currentEntry
                folder: browser.path
                dirCount: browser.dirCount
                fileCount: browser.fileCount
                snapshot: root.snapshot
                git: root.git
                onOpen: browser.activate(browser.currentIndex)
            }
        }

        StatusBar {
            Layout.fillWidth: true
            theme: root.theme
            fmt: root.fmt
            total: browser.total
            dirs: browser.dirCount
            files: browser.fileCount
            selected: browser.currentEntry
            selectionCount: browser.selectionCount
            notice: root.notice
            ops: root.showOps ? root.opList : []
            onCancelOp: op => root.cancelOp(op)
            sortKey: browser.sortKey
            sortDescending: browser.sortDescending
            showHidden: browser.showHidden
            error: browser.error
            connected: !!root.client.connected
        }
    }

    NameBar {
        id: nameBar
        theme: root.theme
        anchors.horizontalCenter: parent.horizontalCenter
        y: root.theme.barHeight + root.theme.unit * 3
        z: 10
        onAccepted: name => root.nameAccepted(name)
        onCancelled: browser.forceActiveFocus()
    }
}
