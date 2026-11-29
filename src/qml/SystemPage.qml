import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ScrollView {
    id: page
    contentWidth: availableWidth
    clip: true

    readonly property var langs: backend.languages()
    readonly property var idleChoices: [
        [60, qsTr("1 min")], [120, qsTr("2 min")], [300, qsTr("5 min")], [600, qsTr("10 min")], [900, qsTr("15 min")],
        [1800, qsTr("30 min")], [3600, qsTr("1 hour")], [0, qsTr("Never")]
    ]
    function idleIndex(seconds) {
        for (let i = 0; i < idleChoices.length; ++i) if (idleChoices[i][0] === seconds) return i
        return -1
    }

    ColumnLayout {
        width: page.availableWidth - 56
        x: 28
        spacing: 4

        Item { height: 28 }
        PageHeader { title: qsTr("System"); subtitle: backend.systemInfo() }

        Section {
            title: qsTr("Power")
            SettingRow {
                label: qsTr("Power profile")
                ComboBox {
                    id: profileBox
                    Layout.preferredWidth: 220
                    readonly property var profiles: { backend.revision; return backend.powerProfiles() }
                    model: profiles.map(p => p.title)
                    currentIndex: profiles.findIndex(p => p.active)
                    onActivated: backend.setPowerProfile(profiles[currentIndex].name)
                }
            }
            SettingRow {
                label: qsTr("Screensaver after")
                ComboBox {
                    Layout.preferredWidth: 160
                    model: page.idleChoices.map(c => c[1])
                    currentIndex: { backend.revision; return page.idleIndex(backend.idleSetting("screensaver")) }
                    onActivated: backend.setIdleSetting("screensaver", page.idleChoices[currentIndex][0])
                }
            }
            SettingRow {
                label: qsTr("Lock after")
                ComboBox {
                    Layout.preferredWidth: 160
                    model: page.idleChoices.map(c => c[1])
                    currentIndex: { backend.revision; return page.idleIndex(backend.idleSetting("lock")) }
                    onActivated: backend.setIdleSetting("lock", page.idleChoices[currentIndex][0])
                }
            }
            SettingRow {
                label: qsTr("Stay awake")
                hint: qsTr("Keep the screen on for now.")
                Button { text: qsTr("Toggle"); onClicked: backend.omarchyToggle("idle") }
            }
        }

        Section {
            title: qsTr("Screen")
            SettingRow {
                label: qsTr("Night light")
                hint: qsTr("Warmer colors, less blue.")
                Switch {
                    checked: { backend.revision; return backend.nightlight() }
                    onToggled: backend.setNightlight(checked)
                }
            }
            SettingRow {
                label: qsTr("Do not disturb")
                hint: qsTr("Hide notifications.")
                Button { text: qsTr("Toggle"); onClicked: backend.omarchyToggle("dnd") }
            }
            SettingRow {
                label: qsTr("Bar")
                Button { text: qsTr("Show / hide"); onClicked: backend.omarchyToggle("bar") }
            }
        }

        Section {
            title: qsTr("Language")
            SettingRow {
                label: qsTr("Language of this app")
                hint: qsTr("Follows the Omarchy language unless you pick another one here.")
                ComboBox {
                    Layout.preferredWidth: 260
                    model: [qsTr("Same as Omarchy")].concat(page.langs.map(l => l.name))
                    currentIndex: {
                        const code = translator.override
                        if (!code) return 0
                        for (let i = 0; i < page.langs.length; ++i) if (page.langs[i].code === code) return i + 1
                        return 0
                    }
                    onActivated: translator.setOverride(currentIndex === 0 ? "" : page.langs[currentIndex - 1].code)
                }
            }
            SettingRow {
                label: qsTr("Omarchy language")
                hint: qsTr("The language of menus, the bar and notifications.")
                ComboBox {
                    Layout.preferredWidth: 260
                    model: page.langs.map(l => l.name)
                    currentIndex: {
                        backend.revision
                        const code = backend.currentLanguage()
                        for (let i = 0; i < page.langs.length; ++i) if (page.langs[i].code === code) return i
                        return -1
                    }
                    onActivated: backend.setLanguage(page.langs[currentIndex].code)
                }
            }
        }

        Section {
            title: qsTr("Updates and files")
            SettingRow {
                label: qsTr("Update Omarchy")
                hint: qsTr("Opens a terminal that updates the system.")
                Button { text: qsTr("Update"); onClicked: backend.runUpdate() }
            }
            SettingRow {
                label: qsTr("Kerma's settings file")
                hint: backend.luaPath
                Button { text: qsTr("Open"); onClicked: backend.openFile(backend.luaPath) }
            }
        }
        Item { height: 28 }
    }
}
