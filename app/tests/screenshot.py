"""Render the real Kura window (on a fake kurad) to PNGs, headless.

    QT_QPA_PLATFORM=offscreen python app/tests/screenshot.py docs/screenshots

Fails if QML logs any warning, so a broken layout can't ship a pretty
screenshot by accident."""
import os, pathlib, sys
os.environ.setdefault("QT_SCALE_FACTOR", "2")
from PySide6.QtCore import QMetaObject, Qt, QTimer, QUrl, Q_ARG, Q_RETURN_ARG, qInstallMessageHandler
from PySide6.QtGui import QGuiApplication
from PySide6.QtQuick import QQuickView

out = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "screenshots")
out.mkdir(parents=True, exist_ok=True)
warnings = []
qInstallMessageHandler(lambda _t, _c, m: warnings.append(m) if "locale" not in m.lower() else None)

app = QGuiApplication(sys.argv)
view = QQuickView()
view.setSource(QUrl.fromLocalFile(str(pathlib.Path(__file__).parent / "shot_kura.qml")))
if view.errors():
    sys.exit("\n".join(e.toString() for e in view.errors()))
view.show()
root = view.rootObject()


def call(fn, *args):
    QMetaObject.invokeMethod(root, fn, Qt.DirectConnection, Q_RETURN_ARG("QVariant"), *[Q_ARG("QVariant", a) for a in args])


def settle(ms=300):
    QTimer.singleShot(ms, app.quit)
    app.exec()


def shot(name):
    settle()
    img = view.grabWindow()
    img.save(str(out / name))
    print("wrote", out / name, img.width(), "x", img.height())


settle(500)
call("select", "bracket-v3.stl")
shot("kura-list.png")

call("setView", "grid")
settle()
call("select", "hero-shot.png")
shot("kura-grid.png")

call("setView", "columns")
settle()
call("select", "v4")
shot("kura-columns.png")

call("setView", "list")
call("go", "/home/roben/Downloads")
settle()
call("clearSelection")
shot("kura-downloads.png")

# Mouse side buttons: Back returns to the previous folder, Forward again.
from PySide6.QtCore import QEvent, QPointF
from PySide6.QtGui import QMouseEvent


def side_button(button):
    pos = QPointF(640, 400)
    for t in (QEvent.MouseButtonPress, QEvent.MouseButtonRelease):
        ev = QMouseEvent(t, pos, view.mapToGlobal(pos), button, button if t == QEvent.MouseButtonPress else Qt.NoButton, Qt.NoModifier)
        QGuiApplication.sendEvent(view, ev)
    settle(150)


def path():
    return QMetaObject.invokeMethod(root, "currentPath", Qt.DirectConnection, Q_RETURN_ARG("QVariant"))


before = path()
side_button(Qt.BackButton)
after_back = path()
side_button(Qt.ForwardButton)
after_fwd = path()
print("side buttons:", before, "->", after_back, "->", after_fwd)
if not (before.endswith("/Downloads") and after_back.endswith("/renders") and after_fwd == before):
    warnings.append(f"mouse side buttons did not navigate: {before} -> {after_back} -> {after_fwd}")

# ---- File ops through real key presses, against the fake kurad's in-memory fs.
from PySide6.QtGui import QKeyEvent


def get(fn):
    return QMetaObject.invokeMethod(root, fn, Qt.DirectConnection, Q_RETURN_ARG("QVariant"))


def key(k, mods=Qt.NoModifier, text=""):
    for t in (QEvent.KeyPress, QEvent.KeyRelease):
        QGuiApplication.sendEvent(view, QKeyEvent(t, k, mods, text))
    settle(60)


def type_text(s):
    for ch in s:
        key(0, Qt.NoModifier, ch)


def expect(cond, msg):
    if not cond:
        warnings.append(msg)


C = Qt.ControlModifier
# Downloads: cursor on the .iso, copy it, paste into the same folder -> a free name.
call("select", "ryoku-1.0-x86_64.iso")
key(Qt.Key_C, C)
expect("Copied" in get("status"), "copy notice: " + str(get("status")))
key(Qt.Key_V, C)
settle(200)
expect("ryoku-1.0-x86_64 (2).iso" in get("names"), "paste made a free name: " + get("names"))
expect(get("currentName") == "ryoku-1.0-x86_64 (2).iso", "cursor on the pasted copy: " + str(get("currentName")))
# F2 rename the copy.
key(Qt.Key_F2)
key(Qt.Key_A, C)
type_text("ryoku-backup.iso")
key(Qt.Key_Return)
settle(200)
expect("ryoku-backup.iso" in get("names") and "(2)" not in get("names"), "rename: " + get("names"))
# Del sends it to the Trash, Ctrl+Z brings it back.
call("select", "ryoku-backup.iso")
key(Qt.Key_Delete)
settle(200)
expect("ryoku-backup.iso" not in get("names"), "trash: " + get("names"))
key(Qt.Key_Z, C)
settle(200)
expect("ryoku-backup.iso" in get("names"), "undo trash: " + get("names"))
# Multi-select with Shift+Down, then trash both and undo.
call("select", "CachyOS-kernel.tar.zst")
key(Qt.Key_Down, Qt.ShiftModifier)
settle(100)
sel = QMetaObject.invokeMethod(root, "names", Qt.DirectConnection, Q_RETURN_ARG("QVariant"))

key(Qt.Key_Delete)
settle(200)
after = get("names")
expect("CachyOS-kernel.tar.zst" not in after and after.count(",") == sel.count(",") - 2, "trash 2 selected: " + after)
key(Qt.Key_Z, C)
settle(200)
expect(get("names") == sel, "undo restores both: " + get("names"))
# Ctrl+Shift+N new folder, named in the prompt.
key(Qt.Key_N, C | Qt.ShiftModifier)
settle(100)
shot("kura-rename.png")
key(Qt.Key_A, C)
type_text("isos")
key(Qt.Key_Return)
settle(200)
expect(get("currentName") == "isos", "new folder selected: " + str(get("currentName")))
# Cut + paste into the new folder, with the op held half way for the progress shot.
call("select", "ryoku-1.0-x86_64.iso")
key(Qt.Key_X, C)
call("go", "/home/roben/Downloads/isos")
settle()
call("hold", True)
key(Qt.Key_V, C)
settle(500)
shot("kura-progress.png")
call("hold", False)
call("release")
settle(200)
expect(get("names") == "ryoku-1.0-x86_64.iso", "moved into isos: " + get("names"))
print("ops:", get("status"))

if warnings:
    print("QML warnings:", *warnings, sep="\n  ")
    sys.exit(1)
