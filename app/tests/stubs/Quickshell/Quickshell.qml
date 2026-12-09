pragma Singleton
import QtQuick
// Test stub of Quickshell's API surface that Kura uses. Not Quickshell.
QtObject {
    function env(name) { return name === "HOME" ? "/tmp" : "" }
}
