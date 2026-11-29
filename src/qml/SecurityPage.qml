import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ScrollView {
    id: page
    contentWidth: availableWidth
    clip: true

    property var s: ({})
    property var mic: []
    property var camera: []
    readonly property var fingerList: backend.fingers()
    function fingerName(id) {
        for (const f of fingerList) if (f.id === id) return f.name
        return id
    }
    function reload() {
        s = backend.securityStatus()
        mic = backend.micUsers()
        camera = backend.cameraUsers()
    }
    Component.onCompleted: reload()
    Connections {
        target: backend
        function onChanged() { page.reload() }
        function onPasswordResult(ok, message) {
            passwordDialog.busy = false
            passwordDialog.message = message
            passwordDialog.ok = ok
            if (ok) { current.text = ""; next1.text = ""; next2.text = "" }
        }
        function onEnrollProgress(text, passed) { enrollDialog.text = text; enrollDialog.passed = passed }
        function onEnrollFinished(ok, message) { enrollDialog.running = false; enrollDialog.text = message; enrollDialog.ok = ok; page.reload() }
    }
    Timer { interval: 3000; running: true; repeat: true; onTriggered: { page.mic = backend.micUsers(); page.camera = backend.cameraUsers() } }

    component Status: Label {
        property bool on: false
        property string onText: qsTr("On")
        property string offText: qsTr("Off")
        text: on ? onText : offText
        color: on ? theme.accent : theme.muted
        font.bold: on
    }

    ColumnLayout {
        width: page.availableWidth - 56
        x: 28
        spacing: 4

        Item { height: 28 }
        PageHeader {
            title: qsTr("Security and privacy")
            subtitle: qsTr("Actions that need administrator rights open in Omarchy's terminal, where you can type your password or touch the fingerprint sensor.")
        }

        Section {
            title: qsTr("Password")
            SettingRow {
                label: qsTr("User password")
                hint: qsTr("Used to log in, for sudo and to unlock the screen.")
                Button { text: qsTr("Change…"); onClicked: { passwordDialog.message = ""; passwordDialog.open() } }
            }
            SettingRow {
                label: qsTr("Lock the screen now")
                Button { text: qsTr("Lock"); onClicked: backend.lockNow() }
            }
        }

        Section {
            title: qsTr("Fingerprints")
            Label {
                visible: !page.s.fingerprintDevice
                text: qsTr("No fingerprint sensor found. If it is connected through a monitor's USB hub, check that the monitor is on.")
                color: theme.muted
                wrapMode: Text.Wrap
                Layout.fillWidth: true
                Layout.margins: 8
            }
            SettingRow {
                visible: !!page.s.fingerprintDevice
                label: qsTr("Sensor")
                hint: page.s.fingerprintDeviceName || ""
                Status { on: true; onText: qsTr("Connected") }
            }
            Repeater {
                model: page.s.enrolled || []
                delegate: SettingRow {
                    required property string modelData
                    label: page.fingerName(modelData)
                    hint: qsTr("Enrolled fingerprint")
                    Button { text: qsTr("Delete"); onClicked: { confirmDelete.finger = modelData; confirmDelete.open() } }
                }
            }
            SettingRow {
                visible: !!page.s.fingerprintDevice
                label: qsTr("Enroll a new fingerprint")
                ComboBox {
                    id: fingerBox
                    Layout.preferredWidth: 220
                    model: page.fingerList.map(f => f.name)
                }
                Button {
                    text: qsTr("Enroll")
                    highlighted: true
                    onClicked: {
                        enrollDialog.finger = page.fingerList[fingerBox.currentIndex].id
                        enrollDialog.passed = 0
                        enrollDialog.ok = false
                        enrollDialog.running = true
                        enrollDialog.open()
                        backend.enrollFinger(enrollDialog.finger)
                    }
                }
            }
            SettingRow {
                label: qsTr("Fingerprint for sudo and password prompts")
                hint: page.s.fingerprintLock ? qsTr("A finger instead of the password in the terminal, system dialogs and on the lock screen.") : qsTr("A finger instead of the password in the terminal and system dialogs.")
                Status { on: !!page.s.fingerprintSudo }
                Button {
                    text: page.s.fingerprintSudo ? qsTr("Switch off") : qsTr("Set up")
                    onClicked: backend.runInTerminal(page.s.fingerprintSudo ? "fingerprint-remove" : "fingerprint-setup")
                }
            }
        }

        Section {
            title: qsTr("Sign-in and access")
            SettingRow {
                label: qsTr("Security key (FIDO2)")
                hint: qsTr("A YubiKey or another key instead of the password for sudo.")
                Status { on: !!page.s.fido2 }
                Button {
                    text: page.s.fido2 ? qsTr("Switch off") : qsTr("Set up")
                    onClicked: backend.runInTerminal(page.s.fido2 ? "fido2-remove" : "fido2-setup")
                }
            }
            SettingRow {
                label: qsTr("Passwordless sudo")
                hint: qsTr("Don't ask for the sudo password for a while. Safer to keep off.")
                Status { on: !!page.s.passwordlessSudo; onText: qsTr("Active") }
                Button { text: qsTr("For 15 min"); visible: !page.s.passwordlessSudo; onClicked: backend.runInTerminal("sudo-15") }
                Button { text: qsTr("Switch off"); visible: !!page.s.passwordlessSudo; onClicked: backend.runInTerminal("sudo-off") }
            }
            SettingRow {
                label: qsTr("Remote access (SSH server)")
                hint: qsTr("Lets others connect to this computer over ssh.")
                Status { on: !!page.s.sshd }
                Button {
                    text: page.s.sshd ? qsTr("Switch off") : qsTr("Set up")
                    onClicked: backend.runInTerminal(page.s.sshd ? "sshd-remove" : "sshd-setup")
                }
            }
        }

        Section {
            title: qsTr("System and disk")
            SettingRow {
                label: qsTr("Firewall (ufw)")
                hint: qsTr("Blocks incoming connections you haven't allowed.")
                Switch { checked: !!page.s.firewall; onToggled: backend.setFirewall(checked) }
                Button { text: qsTr("Rules"); onClicked: backend.runInTerminal("firewall-status") }
            }
            SettingRow {
                label: qsTr("Disk encryption")
                hint: page.s.encrypted ? qsTr("The disk is encrypted (LUKS). The password is asked for at startup.") : qsTr("No encrypted partitions found.")
                Status { on: !!page.s.encrypted; onText: qsTr("Encrypted"); offText: qsTr("None") }
                Button { text: qsTr("Change the disk password"); visible: !!page.s.encrypted; onClicked: backend.runInTerminal("drive-password") }
            }
            SettingRow {
                label: "Secure Boot"
                hint: qsTr("Checks the boot loader's signature at startup.")
                Status { on: page.s.secureBoot === 1; offText: page.s.secureBoot === -1 ? qsTr("Unknown") : qsTr("Off") }
            }
        }

        Section {
            title: qsTr("Privacy")
            SettingRow {
                label: qsTr("Using the microphone now")
                hint: page.mic.length ? page.mic.join(", ") : qsTr("Nobody")
                Status { on: page.mic.length > 0; onText: qsTr("Recording"); offText: qsTr("Not in use") }
            }
            SettingRow {
                label: qsTr("Using the camera now")
                hint: page.camera.length ? page.camera.join(", ") : qsTr("Nobody")
                Status { on: page.camera.length > 0; onText: qsTr("On"); offText: qsTr("Not in use") }
            }
            SettingRow {
                label: "Bluetooth"
                Switch { checked: !!page.s.bluetooth; onToggled: backend.setBluetooth(checked) }
            }
            SettingRow {
                label: qsTr("App crash notifications")
                hint: qsTr("Omarchy shows which app crashed and offers to look into it.")
                Switch { checked: !!page.s.crashReports; onToggled: backend.setCrashReports(checked) }
            }
            SettingRow {
                label: qsTr("Recent files")
                hint: qsTr("The list of recently opened files in the file manager and apps.")
                Button { text: qsTr("Clear"); onClicked: backend.clearRecentFiles() }
            }
        }
        Item { height: 28 }
    }

    Dialog {
        id: passwordDialog
        property bool busy: false
        property bool ok: false
        property string message: ""
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: 460
        title: qsTr("Change password")
        onClosed: { current.text = ""; next1.text = ""; next2.text = ""; message = "" }
        ColumnLayout {
            width: parent.width
            spacing: 10
            TextField { id: current; Layout.fillWidth: true; echoMode: TextInput.Password; placeholderText: qsTr("Current password") }
            TextField { id: next1; Layout.fillWidth: true; echoMode: TextInput.Password; placeholderText: qsTr("New password") }
            TextField { id: next2; Layout.fillWidth: true; echoMode: TextInput.Password; placeholderText: qsTr("New password again") }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                visible: text.length > 0
                color: passwordDialog.ok ? theme.accent : theme.danger
                text: next2.text.length && next1.text !== next2.text ? qsTr("The passwords don't match.") : passwordDialog.message
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                BusyIndicator { running: passwordDialog.busy; visible: running; implicitWidth: 32; implicitHeight: 32 }
                Button { text: passwordDialog.ok ? qsTr("Done") : qsTr("Cancel"); onClicked: passwordDialog.close() }
                Button {
                    text: qsTr("Change")
                    highlighted: true
                    enabled: !passwordDialog.busy && current.text.length > 0 && next1.text.length > 0 && next1.text === next2.text
                    onClicked: {
                        passwordDialog.busy = true
                        passwordDialog.message = ""
                        passwordDialog.ok = false
                        backend.changePassword(current.text, next1.text)
                    }
                }
            }
        }
    }

    Dialog {
        id: enrollDialog
        property string finger: ""
        property string text: ""
        property int passed: 0
        property bool running: false
        property bool ok: false
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        closePolicy: Popup.NoAutoClose
        width: 440
        title: qsTr("Enroll fingerprint: %1").arg(page.fingerName(finger))
        ColumnLayout {
            width: parent.width
            spacing: 16
            Label { text: "\u{F0237}"; font.pixelSize: 64; color: enrollDialog.ok ? theme.accent : theme.foreground; Layout.alignment: Qt.AlignHCenter }
            Label { text: enrollDialog.text; wrapMode: Text.Wrap; horizontalAlignment: Text.AlignHCenter; Layout.fillWidth: true; font.pixelSize: 16 }
            Label {
                text: qsTr("Successful touches: %1").arg(enrollDialog.passed)
                visible: enrollDialog.running
                color: theme.muted
                Layout.alignment: Qt.AlignHCenter
            }
            Button {
                Layout.alignment: Qt.AlignRight
                text: enrollDialog.running ? qsTr("Cancel") : qsTr("Close")
                onClicked: { if (enrollDialog.running) backend.cancelEnroll(); enrollDialog.close() }
            }
        }
    }

    Dialog {
        id: confirmDelete
        property string finger: ""
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        width: 420
        title: qsTr("Delete the fingerprint?")
        standardButtons: Dialog.Yes | Dialog.No
        Label { width: parent.width; wrapMode: Text.Wrap; text: qsTr("“%1” will no longer unlock sudo and the lock screen.").arg(page.fingerName(confirmDelete.finger)) }
        onAccepted: backend.deleteFinger(finger)
    }
}
