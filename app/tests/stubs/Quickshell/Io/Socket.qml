import QtQuick
QtObject {
    property string path
    property bool connected
    property QtObject parser
    signal error(var error)
    function write(data) {}
    function flush() {}
}
