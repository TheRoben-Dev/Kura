// Host for screenshots: the real Kura window on a fake kurad.
import QtQuick
import "../kura"

Item {
    id: host
    width: 1280; height: 800
    property alias kura: kura
    FakeKurad { id: fake }
    Kura {
        id: kura
        anchors.fill: parent
        focus: true
        client: fake
        home: "/home/roben"
        startPath: "/home/roben/Projects/partlab/renders"
        Component.onCompleted: start()
    }
    // Driven from screenshot.py between captures.
    function setView(m) { kura.browserPane.viewMode = m }
    function go(p) { kura.go(p) }
    function clearSelection() { kura.browserPane.currentIndex = -1 }
    function currentPath() { return kura.browserPane.path }
    function select(name) {
        const b = kura.browserPane
        for (let i = 0; i < b.total; i++) { const r = b.rowAt(i, b.revision); if (r && r.name === name) { b.currentIndex = i; return true } }
        return false
    }
    // File-op steps for screenshot.py.
    function hold(on) { fake.holdOps = on }
    function release() { fake.releaseOps() }
    function names() { const b = kura.browserPane, out = []; for (let i = 0; i < b.total; i++) { const r = b.rowAt(i, b.revision); out.push(r ? r.name : "?") } return out.join(",") }
    function currentName() { return kura.browserPane.currentName() }
    function selection() { return kura.browserPane.selectedNames().join(",") }
    function status() { return kura.notice }
}
