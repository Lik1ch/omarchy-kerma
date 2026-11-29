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
            title: qsTr("Appearance")
            subtitle: qsTr("Theme, font, wallpaper and window behavior. Sliders show the change at once and save it when you let go.")
        }

        Section {
            title: qsTr("Theme")
            SettingRow {
                label: qsTr("Omarchy theme")
                hint: qsTr("Colors of the whole desktop, terminals and apps.")
                ComboBox {
                    id: themeBox
                    Layout.preferredWidth: 260
                    model: page.themeList
                    currentIndex: { backend.revision; return Math.max(0, page.themeList.indexOf(backend.currentTheme())) }
                    onActivated: backend.setTheme(currentText)
                }
            }
            SettingRow {
                label: qsTr("Font")
                hint: qsTr("The system monospace font.")
                ComboBox {
                    Layout.preferredWidth: 260
                    model: page.fontList
                    currentIndex: { backend.revision; return Math.max(0, page.fontList.indexOf(backend.currentFont())) }
                    onActivated: backend.setFont(currentText)
                }
            }
            SettingRow {
                label: qsTr("Wallpaper")
                Button { text: qsTr("Next"); onClicked: backend.nextBackground() }
                Button { text: qsTr("Choose…"); onClicked: backend.openBackgroundSwitcher() }
            }
        }

        Section {
            title: qsTr("Windows")
            OptionSlider { label: qsTr("Gap between windows"); option: "general:gaps_in"; to: 30; suffix: " px" }
            OptionSlider { label: qsTr("Gap at the screen edges"); option: "general:gaps_out"; to: 60; suffix: " px" }
            OptionSlider { label: qsTr("Border width"); option: "general:border_size"; to: 10; suffix: " px" }
            OptionSlider { label: qsTr("Corner rounding"); option: "decoration:rounding"; to: 30; suffix: " px" }
        }

        Section {
            title: qsTr("Transparency and effects")
            OptionSlider { label: qsTr("Opacity of the focused window"); option: "decoration:active_opacity"; from: 0.5; to: 1; step: 0.01; decimals: 2 }
            OptionSlider { label: qsTr("Opacity of other windows"); option: "decoration:inactive_opacity"; from: 0.5; to: 1; step: 0.01; decimals: 2 }
            OptionSwitch { label: qsTr("Dim unfocused windows"); option: "decoration:dim_inactive" }
            OptionSlider { label: qsTr("Dimming strength"); option: "decoration:dim_strength"; from: 0; to: 0.6; step: 0.01; decimals: 2 }
            OptionSwitch { label: qsTr("Blur behind transparent windows"); option: "decoration:blur:enabled" }
            OptionSwitch { label: qsTr("Shadows"); option: "decoration:shadow:enabled" }
            OptionSwitch { label: qsTr("Animations"); option: "animations:enabled"; hint: qsTr("Turn off on a slow graphics card.") }
        }

        Section {
            title: qsTr("Behavior")
            OptionSwitch { label: qsTr("Focus follows the mouse"); option: "input:follow_mouse"; onValue: 1; offValue: 0; hint: qsTr("The window under the pointer becomes focused.") }
            OptionSwitch { label: qsTr("Hide the pointer while typing"); option: "cursor:hide_on_key_press" }
            OptionSwitch { label: qsTr("Pressing a workspace key again goes back to the previous workspace"); option: "binds:workspace_back_and_forth" }
        }
        Item { height: 28 }
    }
}
