import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

// Picks a key combination. Hyprland takes Super combinations that are already
// bound before any window sees them, so the modifiers are toggles and only
// the key itself is captured from the keyboard (held modifiers count too).
Dialog {
    id: dialog
    property bool addMode: false
    property var binding: ({})
    property string key: ""
    property bool superOn: false
    property bool ctrlOn: false
    property bool altOn: false
    property bool shiftOn: false
    signal accepted2(string keys, string description, string command)

    readonly property string combo: {
        if (key.length === 0) return ""
        const parts = []
        if (superOn) parts.push("SUPER")
        if (ctrlOn) parts.push("CTRL")
        if (altOn) parts.push("ALT")
        if (shiftOn) parts.push("SHIFT")
        parts.push(key)
        return parts.join(" + ")
    }
    readonly property var conflict: {
        if (combo.length === 0) return null
        const found = backend.bindingFor(combo)
        if (!found.keys) return null
        if (!addMode && found.keys === binding.keys) return null
        return found
    }

    function startEdit(b) {
        addMode = false
        binding = b
        load(b.keys)
        open()
    }
    function startAdd() {
        addMode = true
        binding = ({})
        load("SUPER + ")
        nameField.text = ""
        commandField.text = ""
        open()
    }
    function load(keys) {
        const parts = keys.split("+").map(s => s.trim()).filter(s => s.length > 0)
        superOn = parts.indexOf("SUPER") >= 0
        ctrlOn = parts.indexOf("CTRL") >= 0
        altOn = parts.indexOf("ALT") >= 0
        shiftOn = parts.indexOf("SHIFT") >= 0
        const rest = parts.filter(p => ["SUPER", "CTRL", "ALT", "SHIFT"].indexOf(p) < 0)
        key = rest.length ? rest[rest.length - 1] : ""
    }

    anchors.centerIn: parent
    modal: true
    width: 560
    title: addMode ? qsTr("New binding") : (binding.title || qsTr("Binding"))
    standardButtons: Dialog.Cancel | Dialog.Ok
    onOpened: capture.forceActiveFocus()
    Component.onCompleted: standardButton(Dialog.Ok).text = qsTr("Save")
    onAboutToShow: standardButton(Dialog.Cancel).text = qsTr("Cancel")

    onAccepted: accepted2(combo, nameField.text, commandField.text)

    ColumnLayout {
        anchors.fill: parent
        spacing: 14

        Label {
            visible: !dialog.addMode
            text: qsTr("Now: %1").arg(dialog.binding.pretty || "")
            color: theme.muted
        }

        TextField {
            id: nameField
            visible: dialog.addMode
            Layout.fillWidth: true
            placeholderText: qsTr("Name (for example, “Telegram”)")
        }
        TextField {
            id: commandField
            visible: dialog.addMode
            Layout.fillWidth: true
            placeholderText: qsTr("Command (for example, uwsm-app -- telegram-desktop)")
        }

        Label { text: qsTr("Modifiers"); color: theme.muted }
        RowLayout {
            spacing: 8
            Repeater {
                model: [["Super", "superOn"], ["Ctrl", "ctrlOn"], ["Alt", "altOn"], ["Shift", "shiftOn"]]
                delegate: Button {
                    required property var modelData
                    text: modelData[0]
                    checkable: true
                    checked: dialog[modelData[1]]
                    onToggled: { dialog[modelData[1]] = checked; capture.forceActiveFocus() }
                    highlighted: checked
                    focusPolicy: Qt.NoFocus
                }
            }
        }

        Label { text: qsTr("Key"); color: theme.muted }
        Rectangle {
            id: capture
            Layout.fillWidth: true
            height: 64
            radius: Math.min(8, theme.radius)
            color: theme.background
            border.width: activeFocus ? 2 : 1
            border.color: activeFocus ? theme.accent : theme.muted
            focus: true
            activeFocusOnTab: true

            Label {
                anchors.centerIn: parent
                text: dialog.combo.length ? backend.prettyKeys(dialog.combo)
                                          : (capture.activeFocus ? qsTr("Press a key…") : qsTr("Click, then press a key"))
                font.pixelSize: 20
                font.bold: dialog.combo.length > 0
                color: dialog.combo.length ? theme.foreground : theme.muted
            }
            TapHandler { onTapped: capture.forceActiveFocus() }

            Keys.onPressed: (event) => {
                // Esc and Enter stay with the dialog unless a modifier is held.
                if ((event.key === Qt.Key_Escape || event.key === Qt.Key_Return) && event.modifiers === Qt.NoModifier
                        && dialog.key.length > 0) {
                    return
                }
                const combo = backend.comboFromEvent(event.key, event.modifiers, event.nativeScanCode)
                if (combo.length === 0) { event.accepted = true; return }
                const parts = combo.split(" + ")
                dialog.key = parts[parts.length - 1]
                if (event.modifiers & Qt.MetaModifier) dialog.superOn = true
                if (event.modifiers & Qt.ControlModifier) dialog.ctrlOn = true
                if (event.modifiers & Qt.AltModifier) dialog.altOn = true
                if (event.modifiers & Qt.ShiftModifier) dialog.shiftOn = true
                event.accepted = true
            }
        }

        Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            visible: dialog.conflict !== null
            color: theme.danger
            text: dialog.conflict ? qsTr("This combination is already taken by “%1”. It will be replaced.").arg(dialog.conflict.title) : ""
        }
        Label {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            visible: !dialog.superOn && !dialog.ctrlOn && !dialog.altOn && dialog.key.length === 1
            color: theme.muted
            text: qsTr("Without a modifier, this key will stop typing in every app.")
        }
    }
}
