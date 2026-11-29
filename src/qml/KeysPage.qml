import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

Item {
    id: page
    property var all: []
    property string query: ""

    function reload() {
        const list = backend.bindings()
        const ranks = { ours: 0, user: 1, omarchy: 10, other: 900, disabled: 1000 }
        const rank = b => ranks[b.groupId] !== undefined ? ranks[b.groupId] : 900
        list.forEach((b, i) => b.order = i)
        list.sort((a, b) => rank(a) - rank(b) || (rank(a) === 10 ? a.group.localeCompare(b.group) : 0) || a.order - b.order)
        all = list
    }
    readonly property var shown: {
        const q = query.trim().toLowerCase()
        if (!q) return all
        return all.filter(b => (b.title + " " + b.english + " " + b.pretty + " " + b.keys + " " + (b.arg || "")).toLowerCase().indexOf(q) >= 0)
    }

    Component.onCompleted: reload()
    Connections { target: backend; function onChanged() { page.reload() } }

    Shortcut { sequence: "Ctrl+F"; onActivated: search.forceActiveFocus() }
    Shortcut { sequence: "Ctrl+N"; onActivated: capture.startAdd() }

    KeyCaptureDialog {
        id: capture
        parent: Overlay.overlay
        onAccepted2: (keys, description, command) => {
            if (addMode) backend.addBinding(keys, description, command)
            else backend.moveBinding(binding, keys)
        }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 28
        spacing: 12

        PageHeader {
            title: qsTr("Key bindings")
            subtitle: qsTr("Every Hyprland and Omarchy shortcut. Changes are written to ~/.config/hypr/kerma.lua and apply at once; your own files are not touched.")
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: 10
            TextField {
                id: search
                Layout.fillWidth: true
                placeholderText: qsTr("Search by name, keys or command")
                onTextChanged: page.query = text
                Keys.onEscapePressed: text = ""
            }
            Button {
                text: "  " + qsTr("Add")
                highlighted: true
                onClicked: capture.startAdd()
            }
            Button {
                text: qsTr("Reset all")
                visible: { backend.revision; return backend.overrideCount() > 0 }
                onClicked: confirmReset.open()
            }
        }

        Label {
            text: qsTr("%1 of %2").arg(page.shown.length).arg(page.all.length)
            color: theme.muted
            font.pixelSize: 12
        }

        ListView {
            id: list
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: page.shown
            spacing: 2
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
            section.property: "group"
            section.delegate: Label {
                required property string section
                text: section
                color: theme.accent
                font.bold: true
                font.pixelSize: 13
                font.capitalization: Font.AllUppercase
                topPadding: 18
                bottomPadding: 6
                leftPadding: 4
            }

            delegate: Rectangle {
                id: row
                required property var modelData
                width: list.width - 14
                height: 48
                radius: Math.min(6, theme.radius)
                color: hover.hovered ? theme.surface : "transparent"
                opacity: modelData.disabled ? 0.55 : 1
                HoverHandler { id: hover }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 6
                    spacing: 12

                    // The keys, drawn as key caps.
                    Row {
                        Layout.preferredWidth: 300
                        spacing: 4
                        clip: true
                        Repeater {
                            model: row.modelData.pretty.split(" + ")
                            delegate: Rectangle {
                                required property string modelData
                                height: 26
                                width: Math.max(26, capLabel.implicitWidth + 14)
                                radius: Math.min(5, theme.radius)
                                color: theme.background
                                border.color: Qt.rgba(1, 1, 1, 0.12)
                                Label {
                                    id: capLabel
                                    anchors.centerIn: parent
                                    text: parent.modelData
                                    font.pixelSize: 12
                                    color: theme.foreground
                                }
                            }
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        Label {
                            text: row.modelData.title || row.modelData.arg || qsTr("(untitled)")
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                            color: theme.foreground
                            font.strikeout: row.modelData.disabled
                        }
                        Label {
                            text: row.modelData.kind === "exec" ? row.modelData.arg
                                : row.modelData.kind === "func" ? qsTr("Lua function") : ""
                            visible: text.length > 0 && hover.hovered
                            elide: Text.ElideMiddle
                            Layout.fillWidth: true
                            color: theme.muted
                            font.pixelSize: 11
                        }
                    }

                    ToolButton {
                        text: ""
                        visible: !row.modelData.disabled
                        enabled: row.modelData.editable
                        ToolTip.visible: hovered
                        ToolTip.text: row.modelData.editable ? qsTr("Change keys") : qsTr("This action is a Lua function — it can only be switched off")
                        onClicked: capture.startEdit(row.modelData)
                    }
                    ToolButton {
                        text: row.modelData.disabled ? "" : ""
                        ToolTip.visible: hovered
                        ToolTip.text: row.modelData.disabled ? qsTr("Switch back on") : qsTr("Switch off")
                        onClicked: row.modelData.disabled ? backend.resetBinding(row.modelData) : backend.disableBinding(row.modelData)
                    }
                    ToolButton {
                        text: ""
                        visible: row.modelData.ours && !row.modelData.disabled
                        ToolTip.visible: hovered
                        ToolTip.text: qsTr("Restore")
                        onClicked: backend.resetBinding(row.modelData)
                    }
                }
            }
        }
    }

    Dialog {
        id: confirmReset
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        title: qsTr("Reset every change?")
        width: 480
        standardButtons: Dialog.Yes | Dialog.No
        Label { text: qsTr("Every binding changed here goes back to your files and Omarchy's defaults.") ; wrapMode: Text.Wrap; width: parent.width }
        onAccepted: backend.resetAllBindings()
    }
}
