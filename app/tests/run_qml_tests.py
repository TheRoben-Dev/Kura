"""Load each tst_*.qml headless and report its `failures` list.
Needs PySide6 (pip install PySide6-Essentials). Exit code 1 on any failure."""
import pathlib, sys
from PySide6.QtCore import Q_RETURN_ARG, QMetaObject, Qt, QUrl, qInstallMessageHandler
from PySide6.QtGui import QGuiApplication
from PySide6.QtQml import QQmlApplicationEngine
from PySide6.QtQuick import QQuickView

warnings = []
qInstallMessageHandler(lambda _t, _c, m: warnings.append(m))
app = QGuiApplication(sys.argv)
bad = 0
for f in sorted(pathlib.Path(__file__).parent.glob("tst_*.qml")):
    v = QQuickView()
    v.setSource(QUrl.fromLocalFile(str(f)))
    root = v.rootObject()
    # Step-driven tests expose next(): run a step, then let queued work
    # (Qt.callLater, signal handlers) settle before the next one.
    if root and root.metaObject().indexOfMethod("next()") >= 0:
        for _ in range(1000):
            more = QMetaObject.invokeMethod(root, "next", Qt.DirectConnection, Q_RETURN_ARG("QVariant"))
            for _ in range(5):
                app.processEvents()
            if not more:
                break
    errs = [str(e.toString()) for e in v.errors()]
    fails = list(root.property("failures").toVariant()) if root else []
    if root and not root.property("done"):
        fails.append("did not finish")
    real_warn = [w for w in warnings if "locale" not in w.lower()]
    status = "ok" if not (errs or fails or real_warn) else "FAIL"
    print(f"{f.name}: {status}")
    for m in errs + fails + real_warn:
        print("   ", m)
    bad += status != "ok"
    warnings.clear()
# Entry points that need Quickshell: load them against the API stubs in
# stubs/ so a missing or misspelled type fails here, not on the desktop.
here = pathlib.Path(__file__).parent
for f in [here.parent / "kura" / "shell.qml", here.parents[1] / "spike" / "dnd" / "shell.qml"]:
    eng = QQmlApplicationEngine()
    eng.addImportPath(str(here / "stubs"))
    eng.load(QUrl.fromLocalFile(str(f)))
    app.processEvents()
    real_warn = [w for w in warnings if "locale" not in w.lower() and not w.startswith("[kura-dnd]")]
    ok = bool(eng.rootObjects()) and not real_warn
    print(f"{f.relative_to(here.parents[1])} (stubbed Quickshell): {'ok' if ok else 'FAIL'}")
    for m in real_warn:
        print("   ", m)
    bad += not ok
    warnings.clear()
    del eng

sys.exit(1 if bad else 0)
