import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts
import "qml"

ApplicationWindow {
    id: window
    width: 1120
    height: 760
    minimumWidth: 820
    minimumHeight: 560
    visible: true
    title: qsTr("Settings (Kerma)")
    color: theme.background

    Material.theme: Material.Dark
    Material.accent: theme.accent
    Material.foreground: theme.foreground
    Material.roundedScale: theme.radius
    font.family: monoFont
    font.pixelSize: 14

    // Arabic, Hebrew, Persian and Urdu read right to left.
    LayoutMirroring.enabled: Qt.application.layoutDirection === Qt.RightToLeft
    LayoutMirroring.childrenInherit: true

    readonly property string monoFont: backend.currentFont() || "monospace"

    readonly property var pages: [
        { id: "keys", title: qsTr("Key bindings"), icon: "", source: "qml/KeysPage.qml" },
        { id: "displays", title: qsTr("Displays"), icon: "", source: "qml/DisplaysPage.qml" },
        { id: "layout", title: qsTr("Window layout"), icon: "\u{F0570}", source: "qml/LayoutPage.qml" },
        { id: "look", title: qsTr("Appearance"), icon: "\u{F03D8}", source: "qml/LookPage.qml" },
        { id: "input", title: qsTr("Keyboard and mouse"), icon: "\u{F037D}", source: "qml/InputPage.qml" },
        { id: "sound", title: qsTr("Sound"), icon: "", source: "qml/SoundPage.qml" },
        { id: "security", title: qsTr("Security"), icon: "\u{F0483}", source: "qml/SecurityPage.qml" },
        { id: "system", title: qsTr("System"), icon: "", source: "qml/SystemPage.qml" }
    ]
    property int current: {
        for (let i = 0; i < pages.length; ++i)
            if (pages[i].id === startPage) return i
        return 0
    }

    function toast(text, error) {
        toastText.text = text
        toastBox.error = error
        toastBox.opacity = 1
        toastTimer.interval = error ? 7000 : 2500
        toastTimer.restart()
    }

    Connections {
        target: backend
        function onNotice(text, error) { window.toast(text, error) }
    }

    Shortcut { sequence: "Ctrl+Q"; context: Qt.ApplicationShortcut; onActivated: Qt.quit() }
    Shortcut { sequence: "Ctrl+W"; context: Qt.ApplicationShortcut; onActivated: Qt.quit() }
    Shortcut { sequence: "F1"; context: Qt.ApplicationShortcut; onActivated: help.open() }
    Shortcut { sequence: "Ctrl+R"; context: Qt.ApplicationShortcut; onActivated: backend.refresh() }
    Shortcut { sequence: "Ctrl+PgDown"; context: Qt.ApplicationShortcut; onActivated: window.current = (window.current + 1) % pages.length }
    Shortcut { sequence: "Ctrl+PgUp"; context: Qt.ApplicationShortcut; onActivated: window.current = (window.current + pages.length - 1) % pages.length }
    Repeater {
        model: pages.length
        delegate: Item {
            Shortcut {
                sequence: "Alt+" + (index + 1)
                context: Qt.ApplicationShortcut
                onActivated: window.current = index
            }
        }
    }

    RowLayout {
        anchors.fill: parent
        spacing: 0

        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: 250
            color: theme.sidebar

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 14
                spacing: 4

                Label {
                    text: qsTr("Settings")
                    font.pixelSize: 20
                    font.bold: true
                    color: theme.foreground
                    Layout.bottomMargin: 2
                    Layout.leftMargin: 8
                }
                Label {
                    text: "Omarchy"
                    color: theme.muted
                    Layout.leftMargin: 8
                    Layout.bottomMargin: 14
                }

                Repeater {
                    model: pages
                    delegate: Rectangle {
                        required property var modelData
                        required property int index
                        Layout.fillWidth: true
                        height: 40
                        radius: Math.min(6, theme.radius)
                        color: window.current === index ? theme.accent
                             : hover.hovered ? Qt.rgba(1, 1, 1, 0.06) : "transparent"

                        HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: window.current = index }

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: 12
                            spacing: 12
                            Label {
                                text: modelData.icon
                                font.pixelSize: 16
                                Layout.preferredWidth: 20
                                horizontalAlignment: Text.AlignHCenter
                                color: window.current === index ? theme.accentForeground : theme.accent
                            }
                            Label {
                                text: modelData.title
                                Layout.fillWidth: true
                                elide: Text.ElideRight
                                color: window.current === index ? theme.accentForeground : theme.foreground
                            }
                        }
                    }
                }

                Item { Layout.fillHeight: true }

                Label {
                    text: qsTr("F1 — help")
                    color: theme.muted
                    font.pixelSize: 12
                    Layout.leftMargin: 8
                }
            }
        }

        Loader {
            id: pageLoader
            Layout.fillWidth: true
            Layout.fillHeight: true
            source: pages[window.current].source
            asynchronous: false
        }
    }

    BusyIndicator {
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.margins: 12
        running: backend.busy
        visible: running
        width: 36; height: 36
    }

    Rectangle {
        id: toastBox
        property bool error: false
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.horizontalCenterOffset: 125
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 24
        width: Math.min(toastText.implicitWidth + 40, window.width - 320)
        height: toastText.implicitHeight + 24
        radius: Math.min(8, theme.radius)
        color: error ? theme.danger : theme.surface
        border.color: error ? theme.danger : theme.accent
        opacity: 0
        visible: opacity > 0
        Behavior on opacity { NumberAnimation { duration: 180 } }
        Label {
            id: toastText
            anchors.centerIn: parent
            width: parent.width - 40
            wrapMode: Text.Wrap
            horizontalAlignment: Text.AlignHCenter
            color: toastBox.error ? "white" : theme.foreground
        }
        TapHandler { onTapped: toastBox.opacity = 0 }
        Timer { id: toastTimer; onTriggered: toastBox.opacity = 0 }
    }

    Dialog {
        id: help
        anchors.centerIn: parent
        modal: true
        title: qsTr("Keys")
        standardButtons: Dialog.Close
        width: 480
        GridLayout {
            columns: 2
            columnSpacing: 24
            rowSpacing: 8
            Repeater {
                model: [
                    ["Alt + 1…8", qsTr("Go to a page")],
                    ["Ctrl + PgUp / PgDn", qsTr("Previous / next page")],
                    ["Ctrl + F", qsTr("Search bindings")],
                    ["Ctrl + N", qsTr("New binding")],
                    ["Ctrl + R", qsTr("Refresh")],
                    ["F1", qsTr("This help")],
                    ["Ctrl + Q", qsTr("Quit")]
                ]
                delegate: Item {
                    required property var modelData
                    Layout.columnSpan: 2
                    Layout.fillWidth: true
                    implicitHeight: 22
                    Label { text: modelData[0]; color: theme.accent; font.bold: true }
                    Label { x: 200; text: modelData[1] }
                }
            }
        }
    }
}
