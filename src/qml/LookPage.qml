import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ScrollView {
    id: page
    contentWidth: availableWidth
    clip: true

    property var themeList: backend.themes()
    property var fontList: backend.fonts()

    ColumnLayout {
        width: page.availableWidth - 56
        x: 28
        spacing: 4

        Item { height: 28 }
        PageHeader {
            title: "Вигляд"
            subtitle: "Тема, шрифт, шпалери і поведінка вікон. Повзунки показують зміну одразу, а зберігають, коли ви їх відпускаєте."
        }

        Section {
            title: "Тема"
            SettingRow {
                label: "Тема Omarchy"
                hint: "Кольори всього робочого столу, терміналів і програм."
                ComboBox {
                    id: themeBox
                    Layout.preferredWidth: 260
                    model: page.themeList
                    currentIndex: { backend.revision; return Math.max(0, page.themeList.indexOf(backend.currentTheme())) }
                    onActivated: backend.setTheme(currentText)
                }
            }
            SettingRow {
                label: "Шрифт"
                hint: "Моноширинний шрифт системи."
                ComboBox {
                    Layout.preferredWidth: 260
                    model: page.fontList
                    currentIndex: { backend.revision; return Math.max(0, page.fontList.indexOf(backend.currentFont())) }
                    onActivated: backend.setFont(currentText)
                }
            }
            SettingRow {
                label: "Шпалери"
                Button { text: "Наступні"; onClicked: backend.nextBackground() }
                Button { text: "Вибрати…"; onClicked: backend.openBackgroundSwitcher() }
            }
        }

        Section {
            title: "Вікна"
            OptionSlider { label: "Відступ між вікнами"; option: "general:gaps_in"; to: 30; suffix: " px" }
            OptionSlider { label: "Відступ від країв екрана"; option: "general:gaps_out"; to: 60; suffix: " px" }
            OptionSlider { label: "Товщина рамки"; option: "general:border_size"; to: 10; suffix: " px" }
            OptionSlider { label: "Заокруглення кутів"; option: "decoration:rounding"; to: 30; suffix: " px" }
            SettingRow {
                label: "Типовий макет"
                hint: "Як розкладаються нові вікна на робочих просторах."
                ComboBox {
                    Layout.preferredWidth: 220
                    readonly property var values: ["dwindle", "scrolling", "floating"]
                    model: ["Плитка (dwindle)", "Прокрутка (scrolling)", "Плаваючі"]
                    currentIndex: { backend.revision; return Math.max(0, values.indexOf(backend.workspaceLayout())) }
                    onActivated: backend.setWorkspaceLayout(values[currentIndex])
                }
            }
        }

        Section {
            title: "Прозорість і ефекти"
            OptionSlider { label: "Непрозорість активного вікна"; option: "decoration:active_opacity"; from: 0.5; to: 1; step: 0.01; decimals: 2 }
            OptionSlider { label: "Непрозорість неактивних вікон"; option: "decoration:inactive_opacity"; from: 0.5; to: 1; step: 0.01; decimals: 2 }
            OptionSwitch { label: "Затемнювати неактивні вікна"; option: "decoration:dim_inactive" }
            OptionSlider { label: "Сила затемнення"; option: "decoration:dim_strength"; from: 0; to: 0.6; step: 0.01; decimals: 2 }
            OptionSwitch { label: "Розмиття за прозорими вікнами"; option: "decoration:blur:enabled" }
            OptionSwitch { label: "Тіні"; option: "decoration:shadow:enabled" }
            OptionSwitch { label: "Анімації"; option: "animations:enabled"; hint: "Вимкніть на слабкій відеокарті." }
        }

        Section {
            title: "Поведінка"
            OptionSwitch { label: "Фокус слідує за мишею"; option: "input:follow_mouse"; onValue: 1; offValue: 0; hint: "Вікно під курсором стає активним." }
            OptionSwitch { label: "Ховати курсор під час набору"; option: "cursor:hide_on_key_press" }
            OptionSwitch { label: "Перехід на попередній робочий простір повторним натисканням"; option: "binds:workspace_back_and_forth" }
        }
        Item { height: 28 }
    }
}
