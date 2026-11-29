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
        property string onText: "Увімкнено"
        property string offText: "Вимкнено"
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
            title: "Безпека і конфіденційність"
            subtitle: "Дії, що потребують прав адміністратора, відкриваються в терміналі Omarchy, де можна ввести пароль або прикласти палець."
        }

        Section {
            title: "Пароль"
            SettingRow {
                label: "Пароль користувача"
                hint: "Використовується для входу, sudo і розблокування екрана."
                Button { text: "Змінити…"; onClicked: { passwordDialog.message = ""; passwordDialog.open() } }
            }
            SettingRow {
                label: "Заблокувати екран зараз"
                Button { text: "Заблокувати"; onClicked: backend.lockNow() }
            }
        }

        Section {
            title: "Відбитки пальців"
            Label {
                visible: !page.s.fingerprintDevice
                text: "Сканер відбитків не знайдено. Якщо він під'єднаний через хаб монітора, перевірте, чи увімкнено монітор."
                color: theme.muted
                wrapMode: Text.Wrap
                Layout.fillWidth: true
                Layout.margins: 8
            }
            SettingRow {
                visible: !!page.s.fingerprintDevice
                label: "Сканер"
                hint: page.s.fingerprintDeviceName || ""
                Status { on: true; onText: "Під'єднано" }
            }
            Repeater {
                model: page.s.enrolled || []
                delegate: SettingRow {
                    required property string modelData
                    label: page.fingerName(modelData)
                    hint: "Записаний відбиток"
                    Button { text: "Видалити"; onClicked: { confirmDelete.finger = modelData; confirmDelete.open() } }
                }
            }
            SettingRow {
                visible: !!page.s.fingerprintDevice
                label: "Записати новий відбиток"
                ComboBox {
                    id: fingerBox
                    Layout.preferredWidth: 220
                    model: page.fingerList.map(f => f.name)
                }
                Button {
                    text: "Записати"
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
                label: "Відбиток для sudo і запитів пароля"
                hint: "Палець замість пароля в терміналі та системних вікнах" + (page.s.fingerprintLock ? " і на екрані блокування." : ".")
                Status { on: !!page.s.fingerprintSudo }
                Button {
                    text: page.s.fingerprintSudo ? "Вимкнути" : "Налаштувати"
                    onClicked: backend.runInTerminal(page.s.fingerprintSudo ? "fingerprint-remove" : "fingerprint-setup")
                }
            }
        }

        Section {
            title: "Вхід і доступ"
            SettingRow {
                label: "Ключ безпеки (FIDO2)"
                hint: "YubiKey чи інший ключ замість пароля для sudo."
                Status { on: !!page.s.fido2 }
                Button {
                    text: page.s.fido2 ? "Вимкнути" : "Налаштувати"
                    onClicked: backend.runInTerminal(page.s.fido2 ? "fido2-remove" : "fido2-setup")
                }
            }
            SettingRow {
                label: "sudo без пароля"
                hint: "Тимчасово не питати пароль для sudo. Безпечніше тримати вимкненим."
                Status { on: !!page.s.passwordlessSudo; onText: "Активно" }
                Button { text: "На 15 хв"; visible: !page.s.passwordlessSudo; onClicked: backend.runInTerminal("sudo-15") }
                Button { text: "Вимкнути"; visible: !!page.s.passwordlessSudo; onClicked: backend.runInTerminal("sudo-off") }
            }
            SettingRow {
                label: "Віддалений доступ (SSH-сервер)"
                hint: "Дозволяє під'єднуватися до цього комп'ютера через ssh."
                Status { on: !!page.s.sshd }
                Button {
                    text: page.s.sshd ? "Вимкнути" : "Налаштувати"
                    onClicked: backend.runInTerminal(page.s.sshd ? "sshd-remove" : "sshd-setup")
                }
            }
        }

        Section {
            title: "Система і диск"
            SettingRow {
                label: "Фаєрвол (ufw)"
                hint: "Блокує вхідні з'єднання, які ви не дозволили."
                Switch { checked: !!page.s.firewall; onToggled: backend.setFirewall(checked) }
                Button { text: "Правила"; onClicked: backend.runInTerminal("firewall-status") }
            }
            SettingRow {
                label: "Шифрування диска"
                hint: page.s.encrypted ? "Диск зашифровано (LUKS). Пароль питається під час запуску." : "Зашифрованих розділів не знайдено."
                Status { on: !!page.s.encrypted; onText: "Зашифровано"; offText: "Немає" }
                Button { text: "Змінити пароль диска"; visible: !!page.s.encrypted; onClicked: backend.runInTerminal("drive-password") }
            }
            SettingRow {
                label: "Secure Boot"
                hint: "Перевірка підпису завантажувача під час запуску."
                Status { on: page.s.secureBoot === 1; offText: page.s.secureBoot === -1 ? "Невідомо" : "Вимкнено" }
            }
        }

        Section {
            title: "Конфіденційність"
            SettingRow {
                label: "Мікрофон зараз використовують"
                hint: page.mic.length ? page.mic.join(", ") : "Ніхто"
                Status { on: page.mic.length > 0; onText: "Записує"; offText: "Не використовується" }
            }
            SettingRow {
                label: "Камеру зараз використовують"
                hint: page.camera.length ? page.camera.join(", ") : "Ніхто"
                Status { on: page.camera.length > 0; onText: "Увімкнена"; offText: "Не використовується" }
            }
            SettingRow {
                label: "Bluetooth"
                Switch { checked: !!page.s.bluetooth; onToggled: backend.setBluetooth(checked) }
            }
            SettingRow {
                label: "Сповіщення про збої програм"
                hint: "Omarchy показує, яка програма впала, і пропонує розібратися."
                Switch { checked: !!page.s.crashReports; onToggled: backend.setCrashReports(checked) }
            }
            SettingRow {
                label: "Недавні файли"
                hint: "Список нещодавно відкритих файлів у файловому менеджері та програмах."
                Button { text: "Очистити"; onClicked: backend.clearRecentFiles() }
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
        title: "Зміна пароля"
        onClosed: { current.text = ""; next1.text = ""; next2.text = ""; message = "" }
        ColumnLayout {
            width: parent.width
            spacing: 10
            TextField { id: current; Layout.fillWidth: true; echoMode: TextInput.Password; placeholderText: "Поточний пароль" }
            TextField { id: next1; Layout.fillWidth: true; echoMode: TextInput.Password; placeholderText: "Новий пароль" }
            TextField { id: next2; Layout.fillWidth: true; echoMode: TextInput.Password; placeholderText: "Новий пароль ще раз" }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                visible: text.length > 0
                color: passwordDialog.ok ? theme.accent : theme.danger
                text: next2.text.length && next1.text !== next2.text ? "Паролі не збігаються." : passwordDialog.message
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                BusyIndicator { running: passwordDialog.busy; visible: running; implicitWidth: 32; implicitHeight: 32 }
                Button { text: passwordDialog.ok ? "Готово" : "Скасувати"; onClicked: passwordDialog.close() }
                Button {
                    text: "Змінити"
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
        title: "Запис відбитка: " + page.fingerName(finger)
        ColumnLayout {
            width: parent.width
            spacing: 16
            Label { text: "\u{F0237}"; font.pixelSize: 64; color: enrollDialog.ok ? theme.accent : theme.foreground; Layout.alignment: Qt.AlignHCenter }
            Label { text: enrollDialog.text; wrapMode: Text.Wrap; horizontalAlignment: Text.AlignHCenter; Layout.fillWidth: true; font.pixelSize: 16 }
            Label {
                text: "Успішних дотиків: " + enrollDialog.passed
                visible: enrollDialog.running
                color: theme.muted
                Layout.alignment: Qt.AlignHCenter
            }
            Button {
                Layout.alignment: Qt.AlignRight
                text: enrollDialog.running ? "Скасувати" : "Закрити"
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
        title: "Видалити відбиток?"
        standardButtons: Dialog.Yes | Dialog.No
        Label { width: parent.width; wrapMode: Text.Wrap; text: "«" + page.fingerName(confirmDelete.finger) + "» більше не відкриватиме sudo і екран блокування." }
        onAccepted: backend.deleteFinger(finger)
    }
}
