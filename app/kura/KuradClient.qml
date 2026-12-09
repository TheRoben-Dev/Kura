import QtQuick
import Quickshell
import Quickshell.Io

// Line-delimited JSON over kurad's Unix socket (see crates/kura-proto).
// Reconnects on its own, so starting Kura before kurad is fine.
Item {
    id: client
    property string socketPath: Quickshell.env("KURAD_SOCKET")
        || ((Quickshell.env("XDG_RUNTIME_DIR") || "/tmp") + "/kura/kurad.sock")
    readonly property bool connected: sock.connected
    property int _nextId: 1
    property var _pending: ({})

    signal ready()
    // Unsolicited kurad lines: {"event": name, "params": {...}}.
    signal event(string name, var params)

    // cb(result, error): exactly one of them is set.
    function request(method, params, cb) {
        if (!sock.connected) { cb(null, { code: "disconnected", message: "kurad is not running" }); return }
        const id = _nextId++
        _pending[id] = cb
        const msg = params === undefined ? { id, method } : { id, method, params }
        sock.write(JSON.stringify(msg) + "\n")
        sock.flush()
    }

    function _handle(line) {
        let msg
        try { msg = JSON.parse(line) } catch (e) { console.warn("kura: bad line from kurad:", line); return }
        if (msg.event !== undefined) { client.event(msg.event, msg.params); return }
        const cb = _pending[msg.id]
        delete _pending[msg.id]
        if (cb) cb(msg.result ?? null, msg.error ?? null)
    }

    Socket {
        id: sock
        path: client.socketPath
        connected: true
        parser: SplitParser { onRead: line => client._handle(line) }
        onConnectedChanged: {
            if (connected) { client.ready(); return }
            // Fail everything in flight so the UI never waits forever.
            const p = client._pending
            client._pending = {}
            for (const id in p) p[id](null, { code: "disconnected", message: "kurad went away" })
        }
        onError: e => console.warn("kura: socket error", e)
    }

    Timer {
        interval: 2000
        running: !sock.connected
        repeat: true
        onTriggered: sock.connected = true
    }
}
