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

call("setView", "list")
call("go", "/home/roben/Downloads")
settle()
call("clearSelection")
shot("kura-downloads.png")

if warnings:
    print("QML warnings:", *warnings, sep="\n  ")
    sys.exit(1)
