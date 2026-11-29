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
        PageHeader { title: "Клавіатура і миша" }

        Section {
            title: "Розкладки"
            Repeater {
                model: page.layouts
                delegate: SettingRow {
                    required property var modelData
                    required property int index
                    label: (index + 1) + ". " + page.nameOf(modelData.code)
                    hint: modelData.code + (modelData.variant ? " · " + modelData.variant : "") + (index === 0 ? " · основна" : "")
                    ToolButton {
                        text: ""
                        enabled: index > 0
                        ToolTip.visible: hovered; ToolTip.text: "Вище"
                        onClicked: {
                            const l = page.layouts.slice(); const t = l[index - 1]; l[index - 1] = l[index]; l[index] = t
                            backend.setLayouts(l); page.reload()
                        }
                    }
                    ToolButton {
                        text: ""
                        enabled: page.layouts.length > 1
                        ToolTip.visible: hovered; ToolTip.text: "Прибрати"
                        onClicked: { const l = page.layouts.slice(); l.splice(index, 1); backend.setLayouts(l); page.reload() }
                    }
                }
            }
            SettingRow {
                label: "Додати розкладку"
                ComboBox {
                    id: addBox
                    Layout.preferredWidth: 260
                    model: page.known.map(k => k.name + " (" + k.code + ")")
                }
                Button {
                    text: "Додати"
                    onClicked: {
                        const l = page.layouts.slice()
                        l.push({ code: page.known[addBox.currentIndex].code, variant: "" })
                        backend.setLayouts(l); page.reload()
                    }
                }
            }
            SettingRow {
                label: "Перемикання розкладки"
                ComboBox {
                    Layout.preferredWidth: 260
                    readonly property var values: ["grp:alts_toggle", "grp:alt_shift_toggle", "grp:ctrl_shift_toggle", "grp:win_space_toggle", "grp:caps_toggle", "grp:rctrl_toggle", ""]
                    model: ["Лівий Alt + правий Alt", "Alt + Shift", "Ctrl + Shift", "Super + Пробіл", "Caps Lock", "Правий Ctrl", "Немає"]
                    currentIndex: { backend.revision; return Math.max(0, values.indexOf(backend.layoutSwitch())) }
                    onActivated: backend.setLayoutSwitch(values[currentIndex])
                }
            }
        }

        Section {
            title: "Клавіатура"
            OptionSlider { label: "Затримка перед повтором"; option: "input:repeat_delay"; from: 150; to: 1000; step: 10; suffix: " мс" }
            OptionSlider { label: "Швидкість повтору"; option: "input:repeat_rate"; from: 10; to: 100; suffix: " /с" }
            OptionSwitch { label: "Num Lock увімкнено під час запуску"; option: "input:numlock_by_default" }
        }

        Section {
            title: "Миша"
            OptionSlider { label: "Чутливість"; option: "input:sensitivity"; from: -1; to: 1; step: 0.05; decimals: 2 }
            SettingRow {
                label: "Прискорення"
                readonly property bool overriddenValue: { backend.revision; return backend.isOverridden("input:accel_profile") }
                overridden: overriddenValue
                onReset: backend.resetOption("input:accel_profile")
                ComboBox {
                    Layout.preferredWidth: 220
                    readonly property var values: ["adaptive", "flat"]
                    model: ["Адаптивне", "Без прискорення"]
                    currentIndex: { backend.revision; return backend.option("input:accel_profile") === "flat" ? 1 : 0 }
                    onActivated: backend.setOption("input:accel_profile", values[currentIndex])
                }
            }
            OptionSwitch { label: "Природна прокрутка"; option: "input:natural_scroll"; hint: "Вміст рухається за пальцями, як на телефоні." }
            OptionSwitch { label: "Ліворука миша"; option: "input:left_handed" }
        }

        Section {
            title: "Сенсорна панель"
            OptionSwitch { label: "Природна прокрутка"; option: "input:touchpad:natural_scroll" }
            OptionSwitch { label: "Дотик — це клік"; option: "input:touchpad:tap_to_click" }
            OptionSwitch { label: "Правий клік двома пальцями"; option: "input:touchpad:clickfinger_behavior" }
            OptionSwitch { label: "Вимикати під час набору"; option: "input:touchpad:disable_while_typing" }
            OptionSlider { label: "Швидкість прокрутки"; option: "input:touchpad:scroll_factor"; from: 0.1; to: 2; step: 0.05; decimals: 2 }
            SettingRow {
                label: "Сенсорна панель"
                Button { text: "Увімкнути / вимкнути"; onClicked: backend.omarchyToggle("touchpad") }
            }
        }
        Item { height: 28 }
    }
}
