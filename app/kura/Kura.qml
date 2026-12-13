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
        const ctrl = ev.modifiers & Qt.ControlModifier, alt = ev.modifiers & Qt.AltModifier
        // Some mice and keyboards send dedicated Back/Forward keys.
        if (ev.key === Qt.Key_Back) { back(); ev.accepted = true }
        else if (ev.key === Qt.Key_Forward) { forward(); ev.accepted = true }
        else if (alt && ev.key === Qt.Key_Left) { back(); ev.accepted = true }
        else if (alt && ev.key === Qt.Key_Right) { forward(); ev.accepted = true }
        else if (ctrl && ev.key === Qt.Key_L) { pathBar.edit(); ev.accepted = true }
        else if (ctrl && ev.key === Qt.Key_B) { root.showSidebar = !root.showSidebar; ev.accepted = true }
        else if (ctrl && ev.key === Qt.Key_I) { root.showInspector = !root.showInspector; ev.accepted = true }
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
            sortKey: browser.sortKey
            sortDescending: browser.sortDescending
            showHidden: browser.showHidden
            error: browser.error
            connected: !!root.client.connected
        }
    }
}
