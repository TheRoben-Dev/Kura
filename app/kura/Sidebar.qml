pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// Places 場所 · Saved searches 保存 · Devices 機器 · Remote 遠隔.
// Places and Devices are live from kurad; the other two sections show what
// is coming instead of pretending to work.
Rectangle {
    id: side
    required property var theme
    required property var client
    property string currentPath: ""
    signal navigate(string path)

    property var places: []
    property var devices: []
    color: theme.paperSunken

    readonly property var glosses: ({
        home: "ホーム", desktop: "机上", documents: "文書", download: "ダウンロード",
        pictures: "写真", music: "音楽", videos: "動画", trash: "ごみ箱"
    })

    function refresh() {
        side.client.request("places", undefined, (res, err) => { if (!err) side.places = res })
        side.client.request("devices", undefined, (res, err) => { if (!err) side.devices = res })
    }

    function gb(n) {
        if (n >= 1e12) return (n / 1e12).toFixed(1) + " TB"
        return Math.round(n / 1e9) + " GB"
    }

    // A place is "current" for its own folder only, so Home doesn't light up
    // everywhere below it.
    function isCurrent(p) { return p === side.currentPath }

    Rectangle { anchors.right: parent.right; width: 1; height: parent.height; color: side.theme.hairline }

    Flickable {
        anchors.fill: parent
        anchors.rightMargin: 1
        contentHeight: col.implicitHeight + side.theme.unit * 4
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

        ColumnLayout {
            id: col
            x: side.theme.unit * 1.5
            y: side.theme.unit * 2
            width: parent.width - side.theme.unit * 3
            spacing: 2

            SectionLabel { theme: side.theme; text: "Places"; gloss: "場所"; Layout.fillWidth: true; Layout.bottomMargin: 4 }
            Repeater {
                model: side.places
                delegate: SideItem {
                    required property var modelData
                    theme: side.theme
                    Layout.fillWidth: true
                    label: modelData.name
                    gloss: side.glosses[modelData.id] ?? ""
                    glyphDir: true
                    active: side.isCurrent(modelData.path)
                    onClicked: side.navigate(modelData.path)
                }
            }

            SectionLabel { theme: side.theme; text: "Saved searches"; gloss: "保存"; Layout.fillWidth: true; Layout.topMargin: 18; Layout.bottomMargin: 4 }
            SideNote { theme: side.theme; Layout.fillWidth: true; text: "Search ships with the index (week 8). Any query will save here." }

            SectionLabel { theme: side.theme; text: "Devices"; gloss: "機器"; Layout.fillWidth: true; Layout.topMargin: 18; Layout.bottomMargin: 4 }
            Repeater {
                model: side.devices
                delegate: ColumnLayout {
                    id: dev
                    required property var modelData
                    Layout.fillWidth: true
                    spacing: 0
                    SideItem {
                        theme: side.theme
                        Layout.fillWidth: true
                        label: dev.modelData.name
                        detail: dev.modelData.fstype + (dev.modelData.removable ? " · USB" : "")
                        glyphDir: false
                        glyphDrive: true
                        active: side.isCurrent(dev.modelData.path)
                        onClicked: side.navigate(dev.modelData.path)
                    }
                    // Usage: a hairline track with an ink fill.
                    RowLayout {
                        Layout.fillWidth: true
                        Layout.leftMargin: side.theme.unit * 3.5
                        Layout.rightMargin: side.theme.unit
                        Layout.bottomMargin: 6
                        visible: dev.modelData.size > 0
                        spacing: side.theme.unit
                        Rectangle {
                            Layout.fillWidth: true
                            height: 3
                            color: side.theme.hairline
                            Rectangle {
                                height: parent.height
                                width: parent.width * Math.min(1, dev.modelData.used / Math.max(1, dev.modelData.size))
                                color: side.theme.inkDim
                            }
                        }
                        Text {
                            text: side.gb(dev.modelData.used) + " / " + side.gb(dev.modelData.size)
                            color: side.theme.inkFaint
                            font.family: side.theme.monoFamily
                            font.pixelSize: side.theme.fontSizeTiny
                        }
                    }
                }
            }

            SectionLabel { theme: side.theme; text: "Remote"; gloss: "遠隔"; Layout.fillWidth: true; Layout.topMargin: 18; Layout.bottomMargin: 4 }
            SideNote { theme: side.theme; Layout.fillWidth: true; text: "SFTP, SMB and MTP through GVfs arrive in week 6. Type an sftp:// path then." }
        }
    }

    component SideNote: Text {
        required property var theme
        wrapMode: Text.Wrap
        color: theme.inkFaint
        font.family: theme.fontFamily
        font.pixelSize: theme.fontSizeSmall
        font.italic: true
        leftPadding: theme.unit
        rightPadding: theme.unit
        lineHeight: 1.15
    }
}
