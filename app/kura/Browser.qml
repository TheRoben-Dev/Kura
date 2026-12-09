pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// One pane: path bar, list, status line. Pure QtQuick: talks to kurad only
// through `client.request(method, params, cb)`, so it runs without Quickshell
// in tests (see app/tests).
FocusScope {
    id: pane
    required property var client
    property Theme theme: Theme {}
    property string path: ""
    property bool showHidden: false
    property string error: ""
    property int dirCount: 0
    property int fileCount: 0
    readonly property alias currentIndex: view.currentIndex
    readonly property alias entries: model

    // selectName: row to put the cursor on after loading (e.g. the folder we
    // just came out of); defaults to keeping the current row on a refresh.
    function load(p, selectName) {
        const target = p || pane.path
        pane.client.request("list_dir", { path: target, show_hidden: pane.showHidden }, (res, err) => {
            if (err) { pane.error = err.message; return }
            const keepName = selectName
                || (target === pane.path && view.currentIndex >= 0 && view.currentIndex < model.count
                    ? model.get(view.currentIndex).name : "")
            pane.error = ""
            pane.path = res.path
            const rows = res.entries.slice().sort((a, b) => {
                const ad = pane.isDir(a), bd = pane.isDir(b)
                if (ad !== bd) return ad ? -1 : 1
                return pane.naturalCompare(a.name, b.name)
            })
            model.clear()
            let dirs = 0, sel = 0
            rows.forEach((e, i) => {
                const d = pane.isDir(e)
                if (d) dirs++
                if (e.name === keepName) sel = i
                model.append({ name: e.name, dir: d, size: e.size, mtime: e.mtime, hidden: e.hidden, link: e.kind === "symlink" })
            })
            pane.dirCount = dirs
            pane.fileCount = rows.length - dirs
            view.currentIndex = rows.length ? sel : -1
        })
    }

    // QML's localeCompare ignores {numeric: true}, so split digit runs ourselves:
    // "clip9" < "clip10", case-insensitive, then byte order as a tie-break.
    function naturalCompare(a, b) {
        const ra = a.toLowerCase().match(/\d+|\D+/g) || [], rb = b.toLowerCase().match(/\d+|\D+/g) || []
        for (let i = 0; i < Math.min(ra.length, rb.length); i++) {
            const x = ra[i], y = rb[i]
            if (x === y) continue
            const nx = /^\d/.test(x), ny = /^\d/.test(y)
            if (nx && ny) {
                const d = parseInt(x, 10) - parseInt(y, 10)
                if (d !== 0) return d
                return x.length - y.length
            }
            return x < y ? -1 : 1
        }
        if (ra.length !== rb.length) return ra.length - rb.length
        return a < b ? -1 : a > b ? 1 : 0
    }

    function isDir(e) { return e.kind === "dir" || (e.kind === "symlink" && e.target_kind === "dir") }
    function join(dir, name) { return dir === "/" ? "/" + name : dir + "/" + name }
    function parentOf(p) { const i = p.lastIndexOf("/"); return i <= 0 ? "/" : p.slice(0, i) }
    function fileUrl(p) { return "file://" + p.split("/").map(encodeURIComponent).join("/") }

    function activate(i) {
        if (i < 0 || i >= model.count) return
        const row = model.get(i)
        const full = join(pane.path, row.name)
        if (row.dir) load(full)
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

    Keys.onPressed: ev => {
        if (ev.key === Qt.Key_Backspace || (ev.key === Qt.Key_Up && ev.modifiers & Qt.AltModifier) || ev.key === Qt.Key_H && !ev.modifiers) { up(); ev.accepted = true }
        else if (ev.key === Qt.Key_Return || ev.key === Qt.Key_Enter || ev.key === Qt.Key_L && !ev.modifiers) { activate(view.currentIndex); ev.accepted = true }
        else if (ev.key === Qt.Key_H && ev.modifiers & Qt.ControlModifier) { pane.showHidden = !pane.showHidden; load(); ev.accepted = true }
        else if (ev.key === Qt.Key_J && !ev.modifiers) { view.incrementCurrentIndex(); ev.accepted = true }
        else if (ev.key === Qt.Key_K && !ev.modifiers) { view.decrementCurrentIndex(); ev.accepted = true }
        else if (ev.key === Qt.Key_L && ev.modifiers & Qt.ControlModifier) { pathField.forceActiveFocus(); pathField.selectAll(); ev.accepted = true }
        else if (ev.key === Qt.Key_F5) { load(); ev.accepted = true }
    }

    ListModel { id: model }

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
            model: model
            keyNavigationEnabled: true
            highlightMoveDuration: 0
            reuseItems: true
            ScrollBar.vertical: ScrollBar {}

            delegate: Rectangle {
                id: row
                required property int index
                required property string name
                required property bool dir
                required property bool link
                required property bool hidden
                required property real size
                readonly property bool current: ListView.isCurrentItem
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
                        text: row.name + (row.link ? "  →" : "")
                        elide: Text.ElideMiddle
                        color: row.current ? pane.theme.plateInk : (row.hidden ? pane.theme.inkDim : pane.theme.ink)
                        font.pixelSize: pane.theme.fontSize
                    }
                    Label {
                        text: row.dir ? "" : pane.humanSize(row.size)
                        color: row.current ? pane.theme.plateInk : pane.theme.inkDim
                        font.pixelSize: pane.theme.fontSizeSmall
                    }
                }

                TapHandler {
                    onTapped: { view.currentIndex = row.index; view.forceActiveFocus() }
                    onDoubleTapped: pane.activate(row.index)
                }

                // Drag out, same mechanism the week-1 spike proves (spike/dnd).
                DragHandler { id: dragger; target: null }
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
                    : `${pane.dirCount} folders · ${pane.fileCount} files${pane.showHidden ? " · hidden shown" : ""}`
                color: pane.error ? pane.theme.ink : pane.theme.inkDim
                font.bold: !!pane.error
                font.pixelSize: pane.theme.fontSizeSmall
            }
        }
    }
}
