// Headless check of Browser.qml against a fake kurad that speaks the same
// open_dir / dir_page / close_dir protocol and pushes events.
//   QT_QPA_PLATFORM=offscreen python app/tests/run_qml_tests.py
pragma ComponentBehavior: Bound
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
        signal event(string name, var params)
        property var calls: []
        property var views: ({})
        property int nextHandle: 1
        property int gen: 1
        property var fs: ({
            "/home/roben": [
                { name: "Projects", kind: "dir", size: 0, mtime: 0, hidden: false },
                { name: "notes10.md", kind: "file", size: 1200, mtime: 5, hidden: false },
                { name: "notes9.md", kind: "file", size: 900, mtime: 9, hidden: false },
                { name: "Docs", kind: "symlink", target_kind: "dir", size: 4, mtime: 0, hidden: false },
                { name: ".config", kind: "dir", size: 0, mtime: 0, hidden: true }
            ],
            "/home": [ { name: "aaa", kind: "dir", size: 0, mtime: 0, hidden: false },
                       { name: "roben", kind: "dir", size: 0, mtime: 0, hidden: false } ],
            "/big": Array.from({ length: 1000 }, (_, i) => ({ name: "f" + String(i).padStart(4, "0"), kind: "file", size: i, mtime: 0, hidden: false }))
        })
        function sorted(rows, sort) {
            const dir = e => e.kind === "dir" || e.target_kind === "dir"
            const k = sort.key === "size" ? (e => e.size) : (e => e.name.toLowerCase())
            const out = rows.slice().sort((a, b) => {
                if (dir(a) !== dir(b)) return dir(a) ? -1 : 1
                const x = k(a), y = k(b)
                const c = x < y ? -1 : x > y ? 1 : 0
                return sort.descending ? -c : c
            })
            return out
        }
        function view(h) {
            const v = views[h], dirs = v.rows.filter(e => e.kind === "dir" || e.target_kind === "dir").length
            return { handle: h, path: v.path, generation: gen, total: v.rows.length, dirs, files: v.rows.length - dirs, sort: v.sort }
        }
        function request(method, p, cb) {
            calls.push(method + " " + (p.path ?? p.offset ?? p.handle))
            if (method === "open_dir") {
                const e = fs[p.path]
                if (!e) { cb(null, { code: "not_found", message: "No such file or directory" }); return }
                const h = nextHandle++
                views[h] = { path: p.path, rows: sorted(e.filter(x => p.show_hidden || !x.hidden), p.sort), sort: p.sort, hidden: p.show_hidden }
                const v = view(h)
                if (p.select) { const i = views[h].rows.findIndex(r => r.name === p.select); if (i >= 0) v.select_index = i }
                cb(v, null)
            } else if (method === "dir_page") {
                const v = views[p.handle]
                if (!v) { cb(null, { code: "no_such_handle", message: "gone" }); return }
                cb({ handle: p.handle, generation: gen, offset: p.offset, entries: v.rows.slice(p.offset, p.offset + p.limit) }, null)
            } else if (method === "close_dir") {
                delete views[p.handle]; cb(null, null)
            }
        }
        // Simulate a file appearing in an open folder.
        function touch(h, entry) {
            views[h].rows = sorted(views[h].rows.concat([entry]), views[h].sort)
            gen++
            event("dir_changed", view(h))
        }
    }

    Browser { id: b; anchors.fill: parent; client: fake }

    function rows(n) { const out = []; for (let i = 0; i < n; i++) { const r = b.rowAt(i, b.revision); out.push(r ? r.name : null) } return out }

    // Steps run one per event-loop turn, so page fetches the Browser defers
    // with Qt.callLater (as with the real, async kurad) complete in between.
    property int step: 0
    property var steps: [
        () => { b.load("/home/roben") },
        () => {
            check(b.path === "/home/roben", "path set")
            check(b.dirCount === 2 && b.fileCount === 2, `counts ${b.dirCount}/${b.fileCount}`)
            rows(4)
        },
        () => {
            check(rows(4).join(",") === "Docs,Projects,notes10.md,notes9.md", "order " + rows(4).join(","))
            b.showHidden = true; b.load()
        },
        () => {
            check(b.dirCount === 3, "hidden shown")
            b.showHidden = false; b.load()
        },
        () => {
            check(Object.keys(fake.views).length === 1, "old views closed: " + Object.keys(fake.views).length)
            b.up()
        },
        () => { b.currentName() },
        () => {
            check(b.path === "/home", "up -> /home")
            check(b.currentIndex === 1 && b.currentName() === "roben", "cursor on the folder we left: " + b.currentIndex + " " + b.currentName())
            // Live update: a new file shows up without a reload.
            fake.touch(b.handle, { name: "new.txt", kind: "file", size: 1, mtime: 0, hidden: false })
            rows(3)
        },
        () => {
            check(b.total === 3 && b.fileCount === 1, "dir_changed applied: " + b.total)
            check(rows(3)[2] === "new.txt", "new row visible: " + rows(3))
            fake.event("dir_changed", { handle: 999, generation: 99, total: 0, dirs: 0, files: 0 })
            check(b.total === 3, "events for other handles ignored")
            // Paging: a 1000-row folder only fetches the pages that are asked for.
            fake.calls = []
            b.load("/big")
        },
        () => { rows(3); b.rowAt(999, b.revision) },
        () => {
            const pages = fake.calls.filter(c => c.startsWith("dir_page"))
            check(b.total === 1000, "total 1000")
            check(pages.indexOf("dir_page 768") >= 0 && pages.indexOf("dir_page 256") < 0, "paged fetches: " + pages.join(" | "))
            check(b.rowAt(999, b.revision) && b.rowAt(999, b.revision).name === "f0999", "last row")
            b.load("/big", "f0010")
        },
        () => { b.currentName() },
        () => {
            check(b.currentName() === "f0010", "select by name: " + b.currentName())
            b.setSort("size")
        },
        () => { b.currentName() },
        () => { b.setSort("size") },
        () => { rows(1); b.currentName() },
        () => {
            check(b.sortKey === "size" && b.sortDescending, "size desc")
            check(rows(1)[0] === "f0999", "largest first: " + rows(1))
            check(b.currentName() === "f0010", "cursor kept on f0010: " + b.currentName())
            b.load("/nope")
        },
        () => {
            check(b.path === "/big" && b.error.indexOf("No such") === 0, "error keeps path: " + b.error)
            check(b.join("/", "x") === "/x" && b.parentOf("/a/b") === "/a" && b.parentOf("/a") === "/", "path helpers")
            check(b.fileUrl("/home/r/a b#.txt") === "file:///home/r/a%20b%23.txt", "fileUrl")
            check(b.humanSize(899000) === "899 KB" && b.humanSize(1700000) === "1.7 MB" && b.humanSize(5) === "5 B", "humanSize")
            done = true
        }
    ]
    // Called by run_qml_tests.py, which processes events between calls.
    function next() {
        if (t.step < t.steps.length) t.steps[t.step++]()
        return t.step < t.steps.length
    }
}
