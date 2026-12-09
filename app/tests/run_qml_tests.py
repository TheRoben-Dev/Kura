"""Load each tst_*.qml headless and report its `failures` list.
Needs PySide6 (pip install PySide6-Essentials). Exit code 1 on any failure."""
import pathlib, sys
from PySide6.QtCore import QUrl, qInstallMessageHandler
from PySide6.QtGui import QGuiApplication
from PySide6.QtQuick import QQuickView

warnings = []
qInstallMessageHandler(lambda _t, _c, m: warnings.append(m))
app = QGuiApplication(sys.argv)
bad = 0
for f in sorted(pathlib.Path(__file__).parent.glob("tst_*.qml")):
    v = QQuickView()
    v.setSource(QUrl.fromLocalFile(str(f)))
    root = v.rootObject()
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
sys.exit(1 if bad else 0)
