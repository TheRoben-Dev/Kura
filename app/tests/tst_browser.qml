// Headless check of Browser.qml against a fake kurad.
//   QT_QPA_PLATFORM=offscreen python app/tests/run_qml_tests.py
import QtQuick
import "../kura"

Item {
    id: t
    width: 800; height: 600
    property var failures: []
    property bool done: false

    function check(cond, msg) { if (!cond) failures.push(msg) }

    QtObject {
        id: fake
        property string home: "/home/roben"
        property var calls: []
        property var fs: ({
            "/home/roben": [
                { name: "Projects", kind: "dir", size: 0, mtime: 0, hidden: false },
                { name: "notes10.md", kind: "file", size: 1200, mtime: 0, hidden: false },
                { name: "notes9.md", kind: "file", size: 900, mtime: 0, hidden: false },
                { name: "Docs", kind: "symlink", target_kind: "dir", size: 4, mtime: 0, hidden: false },
                { name: ".config", kind: "dir", size: 0, mtime: 0, hidden: true }
            ],
            "/home": [ { name: "roben", kind: "dir", size: 0, mtime: 0, hidden: false },
                       { name: "aaa", kind: "dir", size: 0, mtime: 0, hidden: false } ],
            "/home/roben/Projects": []
        })
        function request(method, params, cb) {
            calls.push(method + " " + params.path)
            const e = fs[params.path]
            if (!e) { cb(null, { code: "not_found", message: "No such file or directory" }); return }
            cb({ path: params.path, entries: e.filter(x => params.show_hidden || !x.hidden) }, null)
        }
    }

    Browser { id: b; anchors.fill: parent; client: fake }

    Component.onCompleted: {
        b.load("/home/roben")
        check(b.path === "/home/roben", "path set")
        check(b.dirCount === 2 && b.fileCount === 2, `counts ${b.dirCount}/${b.fileCount}`)
        // Dirs first (symlink-to-dir counts as dir), natural sort: notes9 before notes10.
        const names = []
        for (let i = 0; i < 4; i++) names.push(b.entries.get(i).name)
        check(names.join(",") === "Docs,Projects,notes9.md,notes10.md", "order " + names.join(","))

        b.showHidden = true; b.load()
        check(b.dirCount === 3, "hidden shown")
        b.showHidden = false; b.load()

        b.up()
        check(b.path === "/home", "up -> /home")
        const m = b.entries
        check(m.get(b.currentIndex).name === "roben", "cursor lands on folder we left, got " + m.get(b.currentIndex).name)

        b.load("/nope")
        check(b.path === "/home" && b.error.indexOf("No such") === 0, "error keeps path: " + b.error)

        check(b.join("/", "x") === "/x" && b.parentOf("/a/b") === "/a" && b.parentOf("/a") === "/", "path helpers")
        check(b.fileUrl("/home/r/a b#.txt") === "file:///home/r/a%20b%23.txt", "fileUrl " + b.fileUrl("/home/r/a b#.txt"))
        check(b.humanSize(899000) === "899 KB" && b.humanSize(1700000) === "1.7 MB" && b.humanSize(5) === "5 B", "humanSize")
        check(b.naturalCompare("Clip2", "clip10") < 0 && b.naturalCompare("b", "A") > 0, "naturalCompare")
        done = true
    }
}
