// A fake kurad for screenshots and UI tests: same protocol, in-memory data
// shaped like the pitch mockup. Answers asynchronously, like the real one.
import QtQuick

QtObject {
    id: fake
    property string home: "/home/roben"
    property bool connected: true
    signal ready()
    signal event(string name, var params)
    property var views: ({})
    property int nextHandle: 1
    readonly property int now: Math.floor(Date.now() / 1000)

    function f(name, size, ago) { return { name, kind: "file", size, mtime: now - ago, hidden: false } }
    function d(name, ago) { return { name, kind: "dir", size: 0, mtime: now - (ago ?? 86400 * 3), hidden: false } }

    property var fs: ({
        "/home/roben": [d("Captures", 3600), d("Documents"), d("Downloads", 600), d("Music", 86400 * 40), d("Pictures"), d("Projects", 7200), d("Videos"), d("3D", 86400),
                        { name: ".config", kind: "dir", size: 0, mtime: now - 500, hidden: true }, f("notes.md", 2400, 86400 * 2)],
        "/home/roben/Projects": [d("kura", 300), d("partlab", 3600), d("nightgrid", 86400 * 6), f("ideas.md", 5120, 86400 * 9)],
        "/home/roben/Projects/partlab": [d("renders", 3600), d("src", 86400), f("README.md", 3300, 86400 * 4), f("Cargo.toml", 610, 86400 * 4)],
        "/home/roben/Projects/partlab/renders": [
            d("archive", 86400 * 30), d("v4", 1800),
            f("bracket-v3.stl", 899000, 3600 * 3), f("bracket-v4.3mf", 2310000, 1700), f("bracket-v4.stl", 912000, 1800),
            f("enclosure-lid.step", 4410000, 86400 * 2), f("fan-duct-40mm.stl", 512000, 86400 * 5), f("hinge-pin.gcode", 1830000, 86400),
            f("hero-shot.png", 6120000, 7200), f("hero-shot-dark.png", 5980000, 7100), f("turntable.mp4", 48200000, 86400 * 2),
            f("print-settings.json", 4800, 86400 * 8), f("tolerances.csv", 2100, 86400 * 12), f("ryoku-1.0-x86_64.iso", 1460000000, 86400 * 20)
        ],
        "/home/roben/Projects/partlab/renders/v4": [f("bracket-v4-final.stl", 930000, 1500), f("bracket-v4-print.gcode", 2400000, 1200), f("notes.md", 820, 1300)],
        "/home/roben/Projects/partlab/renders/archive": [d("2026-10"), d("2026-11"), f("bracket-v1.stl", 840000, 86400 * 60), f("bracket-v2.stl", 870000, 86400 * 45)],
        "/home/roben/Projects/partlab/src": [f("main.rs", 9100, 86400), f("mesh.rs", 15300, 86400 * 2)],
        "/home/roben/Downloads": [f("ryoku-1.0-x86_64.iso", 1460000000, 86400), f("ryoku-1.0-x86_64.iso.sig", 566, 86400), f("OrcaSlicer_Linux.AppImage", 118000000, 3600 * 5),
                                  f("Invoice-RX9070XT-2026-11.pdf", 210000, 86400 * 3), f("CachyOS-kernel.tar.zst", 152000000, 7200)]
    })

    function sorted(rows, sort) {
        const dir = e => e.kind === "dir" || e.target_kind === "dir"
        const ext = n => { const i = n.lastIndexOf("."); return i > 0 ? n.slice(i + 1) : "" }
        const k = sort.key === "size" ? (e => e.size) : sort.key === "modified" ? (e => e.mtime) : sort.key === "type" ? (e => ext(e.name) + e.name.toLowerCase()) : (e => e.name.toLowerCase())
        return rows.slice().sort((a, b) => {
            if (dir(a) !== dir(b)) return dir(a) ? -1 : 1
            const x = k(a), y = k(b), c = x < y ? -1 : x > y ? 1 : 0
            return sort.descending ? -c : c
        })
    }

    function view(h) {
        const v = views[h], dirs = v.rows.filter(e => e.kind === "dir").length
        return { handle: h, path: v.path, generation: 1, total: v.rows.length, dirs, files: v.rows.length - dirs, sort: v.sort }
    }

    function answer(cb, res, err) { Qt.callLater(() => cb(res, err ?? null)) }

    function request(method, p, cb) {
        if (method === "open_dir") {
            const e = fs[p.path]
            if (!e) return answer(cb, null, { code: "not_found", message: "No such file or directory (os error 2)" })
            const h = nextHandle++
            views[h] = { path: p.path, rows: sorted(e.filter(x => p.show_hidden || !x.hidden), p.sort), sort: p.sort }
            const v = view(h)
            if (p.select) { const i = views[h].rows.findIndex(r => r.name === p.select); if (i >= 0) v.select_index = i }
            return answer(cb, v)
        }
        if (method === "dir_page") {
            const v = views[p.handle]
            if (!v) return answer(cb, null, { code: "no_such_handle", message: "gone" })
            return answer(cb, { handle: p.handle, generation: 1, offset: p.offset, entries: v.rows.slice(p.offset, p.offset + p.limit) })
        }
        if (method === "close_dir") { delete views[p.handle]; return answer(cb, null) }
        if (method === "places") return answer(cb, [
            { id: "home", name: "Home", path: "/home/roben" },
            { id: "documents", name: "Documents", path: "/home/roben/Documents" },
            { id: "download", name: "Downloads", path: "/home/roben/Downloads" },
            { id: "pictures", name: "Pictures", path: "/home/roben/Pictures" },
            { id: "videos", name: "Videos", path: "/home/roben/Videos" },
            { id: "trash", name: "Trash", path: "/home/roben/.local/share/Trash/files" }
        ])
        if (method === "devices") return answer(cb, [
            { name: "Ryoku-Pixel", path: "/", fstype: "btrfs", size: 507800000000, used: 235800000000, removable: false },
            { name: "VENTOY", path: "/run/media/roben/VENTOY", fstype: "exfat", size: 64000000000, used: 11200000000, removable: true }
        ])
        if (method === "git_status") return answer(cb, p.path.startsWith("/home/roben/Projects/partlab") ? { root: "/home/roben/Projects/partlab", branch: "main", changed: 2 } : null)
        if (method === "snapshot_status") return answer(cb, { state: "no_config", subvolume: "/home/roben" })
        return answer(cb, null, { code: "bad_request", message: "unknown method " + method })
    }
}
