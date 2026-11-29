import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ScrollView {
    id: page
    contentWidth: availableWidth
    clip: true

    property var sinks: []
    property var sources: []
    function reload() { sinks = backend.audioDevices("sink"); sources = backend.audioDevices("source") }
    Component.onCompleted: reload()
    Connections { target: backend; function onChanged() { page.reload() } }

    component DeviceList: Section {
        id: list
        property string kind
        property var devices: []
        Repeater {
            model: list.devices
            delegate: SettingRow {
                required property var modelData
                label: modelData.title
                hint: modelData.default ? "Використовується зараз" : ""
                RadioButton {
                    checked: modelData.default
                    onClicked: backend.setDefaultAudio(list.kind, modelData.name)
                    ToolTip.visible: hovered; ToolTip.text: "Використовувати"
                }
                ToolButton {
                    text: modelData.mute ? "" : ""
                    ToolTip.visible: hovered; ToolTip.text: modelData.mute ? "Увімкнути звук" : "Вимкнути звук"
                    onClicked: backend.setAudioMute(list.kind, modelData.name, !modelData.mute)
                }
                Slider {
                    Layout.preferredWidth: 200
                    from: 0; to: 100; stepSize: 1
                    value: modelData.volume
                    enabled: !modelData.mute
                    onMoved: backend.setAudioVolume(list.kind, modelData.name, Math.round(value))
                }
                Label { text: Math.round(modelData.volume) + "%"; Layout.preferredWidth: 44; color: theme.foreground }
            }
        }
        Label {
            visible: list.devices.length === 0
            text: "Пристроїв не знайдено"
            color: theme.muted
            Layout.margins: 12
        }
    }

    ColumnLayout {
        width: page.availableWidth - 56
        x: 28
        spacing: 4
        Item { height: 28 }
        PageHeader { title: "Звук" }
        DeviceList { title: "Виведення"; kind: "sink"; devices: page.sinks }
        DeviceList { title: "Введення (мікрофони)"; kind: "source"; devices: page.sources }
        Item { height: 28 }
    }
}
