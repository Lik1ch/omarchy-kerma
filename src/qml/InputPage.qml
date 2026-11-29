import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ScrollView {
    id: page
    contentWidth: availableWidth
    clip: true

    property var layouts: []
    readonly property var known: backend.knownLayouts()
    function nameOf(code) {
        for (const k of known) if (k.code === code) return k.name
        return code
    }
    function reload() { layouts = backend.layouts() }
    Component.onCompleted: reload()

    ColumnLayout {
        width: page.availableWidth - 56
        x: 28
        spacing: 4

        Item { height: 28 }
        PageHeader { title: qsTr("Keyboard and mouse") }

        Section {
            title: qsTr("Layouts")
            Repeater {
                model: page.layouts
                delegate: SettingRow {
                    required property var modelData
                    required property int index
                    label: (index + 1) + ". " + page.nameOf(modelData.code)
                    hint: (modelData.code + (modelData.variant ? " · " + modelData.variant : "")) + (index === 0 ? " · " + qsTr("main") : "")
                    ToolButton {
                        text: ""
                        enabled: index > 0
                        ToolTip.visible: hovered; ToolTip.text: qsTr("Move up")
                        onClicked: {
                            const l = page.layouts.slice(); const t = l[index - 1]; l[index - 1] = l[index]; l[index] = t
                            backend.setLayouts(l); page.reload()
                        }
                    }
                    ToolButton {
                        text: ""
                        enabled: page.layouts.length > 1
                        ToolTip.visible: hovered; ToolTip.text: qsTr("Remove")
                        onClicked: { const l = page.layouts.slice(); l.splice(index, 1); backend.setLayouts(l); page.reload() }
                    }
                }
            }
            SettingRow {
                label: qsTr("Add a layout")
                ComboBox {
                    id: addBox
                    Layout.preferredWidth: 260
                    model: page.known.map(k => k.name + " (" + k.code + ")")
                }
                Button {
                    text: qsTr("Add")
                    onClicked: {
                        const l = page.layouts.slice()
                        l.push({ code: page.known[addBox.currentIndex].code, variant: "" })
                        backend.setLayouts(l); page.reload()
                    }
                }
            }
            SettingRow {
                label: qsTr("Switch layouts with")
                ComboBox {
                    Layout.preferredWidth: 260
                    readonly property var values: ["grp:alts_toggle", "grp:alt_shift_toggle", "grp:ctrl_shift_toggle", "grp:win_space_toggle", "grp:caps_toggle", "grp:rctrl_toggle", ""]
                    model: [qsTr("Left Alt + Right Alt"), "Alt + Shift", "Ctrl + Shift", qsTr("Super + Space"), "Caps Lock", qsTr("Right Ctrl"), qsTr("None")]
                    currentIndex: { backend.revision; return Math.max(0, values.indexOf(backend.layoutSwitch())) }
                    onActivated: backend.setLayoutSwitch(values[currentIndex])
                }
            }
        }

        Section {
            title: qsTr("Keyboard")
            OptionSlider { label: qsTr("Delay before repeat"); option: "input:repeat_delay"; from: 150; to: 1000; step: 10; suffix: " " + qsTr("ms") }
            OptionSlider { label: qsTr("Repeat rate"); option: "input:repeat_rate"; from: 10; to: 100; suffix: " " + qsTr("/s") }
            OptionSwitch { label: qsTr("Num Lock on at startup"); option: "input:numlock_by_default" }
        }

        Section {
            title: qsTr("Mouse")
            OptionSlider { label: qsTr("Sensitivity"); option: "input:sensitivity"; from: -1; to: 1; step: 0.05; decimals: 2 }
            SettingRow {
                label: qsTr("Acceleration")
                readonly property bool overriddenValue: { backend.revision; return backend.isOverridden("input:accel_profile") }
                overridden: overriddenValue
                onReset: backend.resetOption("input:accel_profile")
                ComboBox {
                    Layout.preferredWidth: 220
                    readonly property var values: ["adaptive", "flat"]
                    model: [qsTr("Adaptive"), qsTr("None (flat)")]
                    currentIndex: { backend.revision; return backend.option("input:accel_profile") === "flat" ? 1 : 0 }
                    onActivated: backend.setOption("input:accel_profile", values[currentIndex])
                }
            }
            OptionSwitch { label: qsTr("Natural scrolling"); option: "input:natural_scroll"; hint: qsTr("Content follows your fingers, like on a phone.") }
            OptionSwitch { label: qsTr("Left-handed mouse"); option: "input:left_handed" }
        }

        Section {
            title: qsTr("Touchpad")
            OptionSwitch { label: qsTr("Natural scrolling"); option: "input:touchpad:natural_scroll" }
            OptionSwitch { label: qsTr("Tap to click"); option: "input:touchpad:tap_to_click" }
            OptionSwitch { label: qsTr("Two-finger right click"); option: "input:touchpad:clickfinger_behavior" }
            OptionSwitch { label: qsTr("Disable while typing"); option: "input:touchpad:disable_while_typing" }
            OptionSlider { label: qsTr("Scroll speed"); option: "input:touchpad:scroll_factor"; from: 0.1; to: 2; step: 0.05; decimals: 2 }
            SettingRow {
                label: qsTr("Touchpad")
                Button { text: qsTr("Turn on / off"); onClicked: backend.omarchyToggle("touchpad") }
            }
        }
        Item { height: 28 }
    }
}
