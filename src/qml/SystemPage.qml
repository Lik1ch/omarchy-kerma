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
        [60, "1 хв"], [120, "2 хв"], [300, "5 хв"], [600, "10 хв"], [900, "15 хв"],
        [1800, "30 хв"], [3600, "1 год"], [0, "Ніколи"]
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
        PageHeader { title: "Система"; subtitle: backend.systemInfo() }

        Section {
            title: "Живлення"
            SettingRow {
                label: "Профіль живлення"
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
                label: "Заставка після"
                ComboBox {
                    Layout.preferredWidth: 160
                    model: page.idleChoices.map(c => c[1])
                    currentIndex: { backend.revision; return page.idleIndex(backend.idleSetting("screensaver")) }
                    onActivated: backend.setIdleSetting("screensaver", page.idleChoices[currentIndex][0])
                }
            }
            SettingRow {
                label: "Блокування після"
                ComboBox {
                    Layout.preferredWidth: 160
                    model: page.idleChoices.map(c => c[1])
                    currentIndex: { backend.revision; return page.idleIndex(backend.idleSetting("lock")) }
                    onActivated: backend.setIdleSetting("lock", page.idleChoices[currentIndex][0])
                }
            }
            SettingRow {
                label: "Не засинати"
                hint: "Тимчасово тримати екран увімкненим."
                Button { text: "Перемкнути"; onClicked: backend.omarchyToggle("idle") }
            }
        }

        Section {
            title: "Екран"
            SettingRow {
                label: "Нічне світло"
                hint: "Тепліші кольори, менше синього."
                Switch {
                    checked: { backend.revision; return backend.nightlight() }
                    onToggled: backend.setNightlight(checked)
                }
            }
            SettingRow {
                label: "Не турбувати"
                hint: "Приховати сповіщення."
                Button { text: "Перемкнути"; onClicked: backend.omarchyToggle("dnd") }
            }
            SettingRow {
                label: "Панель (бар)"
                Button { text: "Показати / сховати"; onClicked: backend.omarchyToggle("bar") }
            }
        }

        Section {
            title: "Мова"
            SettingRow {
                label: "Мова Omarchy"
                hint: "Мова меню, панелі та сповіщень."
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
            title: "Оновлення і файли"
            SettingRow {
                label: "Оновити Omarchy"
                hint: "Відкриє термінал з оновленням системи."
                Button { text: "Оновити"; onClicked: backend.runUpdate() }
            }
            SettingRow {
                label: "Файл налаштувань «Керми»"
                hint: backend.luaPath
                Button { text: "Відкрити"; onClicked: backend.openFile(backend.luaPath) }
            }
        }
        Item { height: 28 }
    }
}
