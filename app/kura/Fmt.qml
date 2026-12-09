import QtQuick

// Formatting shared by every pane: sizes, dates (24-hour, per Ryoku's Hub
// default) and human file types.
QtObject {
    function size(n) {
        const u = ["B", "KB", "MB", "GB", "TB"]
        let i = 0
        while (n >= 1000 && i < u.length - 1) { n /= 1000; i++ }
        return (i === 0 ? n : n.toFixed(n < 10 ? 1 : 0)) + " " + u[i]
    }

    function date(secs) {
        if (!secs) return ""
        const d = new Date(secs * 1000), now = new Date()
        const time = Qt.formatTime(d, "HH:mm")
        const day = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime()
        if (d.getTime() >= day) return "Today " + time
        if (d.getTime() >= day - 86400000) return "Yesterday " + time
        if (d.getFullYear() === now.getFullYear()) return Qt.formatDate(d, "d MMM") + " " + time
        return Qt.formatDate(d, "d MMM yyyy")
    }

    function isDir(e) { return !!e && (e.kind === "dir" || (e.kind === "symlink" && e.target_kind === "dir")) }

    function ext(name) {
        const i = name.lastIndexOf(".")
        return i > 0 ? name.slice(i + 1).toLowerCase() : ""
    }

    readonly property var types: ({
        stl: "3D model", "3mf": "3D print project", obj: "3D model", step: "CAD model", blend: "Blender scene",
        gcode: "Printer G-code",
        mkv: "Video", mp4: "Video", webm: "Video", mov: "Video", avi: "Video",
        png: "Image", jpg: "Image", jpeg: "Image", webp: "Image", gif: "Image", avif: "Image", svg: "Vector image",
        mp3: "Audio", flac: "Audio", ogg: "Audio", wav: "Audio", opus: "Audio",
        pdf: "PDF document", md: "Markdown", txt: "Text", log: "Log", csv: "Spreadsheet data",
        iso: "Disk image", img: "Disk image", appimage: "AppImage",
        zip: "Archive", tar: "Archive", gz: "Archive", zst: "Archive", xz: "Archive", "7z": "Archive", rar: "Archive",
        rs: "Rust source", py: "Python source", cs: "C# source", swift: "Swift source", go: "Go source",
        qml: "QML source", js: "JavaScript", ts: "TypeScript", json: "JSON", toml: "TOML", yaml: "YAML", yml: "YAML",
        sh: "Shell script", desktop: "Desktop entry", cfg: "Config", conf: "Config", ini: "Config",
        sig: "Signature", asc: "Signature", sha256: "Checksum"
    })

    function typeOf(e) {
        if (!e) return ""
        if (isDir(e)) return e.kind === "symlink" ? "Folder link" : "Folder"
        const x = ext(e.name)
        const t = types[x] ?? (x ? x.toUpperCase() + " file" : "File")
        return e.kind === "symlink" ? t + " link" : t
    }
}
