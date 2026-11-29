import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ScrollView {
    id: page
    contentWidth: availableWidth
    clip: true

    property string current: ""
    property var overrides: []
    property var cycle: []
    function reload() {
        current = backend.workspaceLayout()
        overrides = backend.workspaceOverrides()
        cycle = backend.layoutCycleModes()
    }
    Component.onCompleted: reload()
    Connections { target: backend; function onChanged() { page.reload() } }

    readonly property var layouts: [
        { id: "dwindle", title: "Плитка", icon: "\u{F0570}",
          text: "Класичний тайлінг: кожне нове вікно ділить місце з активним навпіл. Вікна ніколи не перекриваються." },
        { id: "scrolling", title: "Прокрутка", icon: "\uf07e",
          text: "Кожне нове вікно відкривається новою колонкою праворуч, а стрічка вікон прокручується, як у niri. Розмір вікон не зменшується." },
        { id: "floating", title: "Вільні вікна, як у Windows", icon: "\uf2d2",
          text: "Вікна з заголовками відкриваються посередині екрана, їх можна вільно перетягувати й змінювати розмір." }
    ]
    function titleOf(id) {
        for (const l of layouts) if (l.id === id) return l.title
        return id
    }

    ColumnLayout {
        width: page.availableWidth - 56
        x: 28
        spacing: 4

        Item { height: 28 }
        PageHeader {
            title: "Макет вікон"
            subtitle: "Як Hyprland розставляє вікна. Оберіть один стиль для всіх робочих просторів."
        }

        Repeater {
            model: page.layouts
            delegate: Rectangle {
                id: card
                required property var modelData
                readonly property bool active: page.current === modelData.id
                Layout.fillWidth: true
                Layout.bottomMargin: 8
                implicitHeight: cardRow.implicitHeight + 32
                radius: Math.min(10, theme.radius)
                color: active ? Qt.alpha(theme.accent, 0.16) : (cardHover.hovered ? Qt.rgba(1, 1, 1, 0.05) : theme.surface)
                border.width: active ? 2 : 0
                border.color: theme.accent
                HoverHandler { id: cardHover; cursorShape: Qt.PointingHandCursor }
                TapHandler { onTapped: page.choose(card.modelData.id) }

                RowLayout {
                    id: cardRow
                    anchors.fill: parent
                    anchors.margins: 16
                    spacing: 16
                    Label { text: card.modelData.icon; font.pixelSize: 30; color: theme.accent; Layout.preferredWidth: 40 }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 4
                        Label { text: card.modelData.title; font.bold: true; font.pixelSize: 16; color: theme.foreground }
                        Label { text: card.modelData.text; color: theme.muted; wrapMode: Text.Wrap; Layout.fillWidth: true }
                    }
                    RadioButton { checked: card.active; onClicked: page.choose(card.modelData.id) }
                }
            }
        }

        Section {
            title: "Робочі простори з власним макетом"
            visible: page.overrides.length > 0
            Label {
                Layout.fillWidth: true
                Layout.topMargin: 8
                wrapMode: Text.Wrap
                color: theme.muted
                text: "Ці робочі простори не слідують загальному вибору (їм змінили макет клавішею Super + L)."
            }
            Repeater {
                model: page.overrides
                delegate: SettingRow {
                    required property var modelData
                    label: "Робочий простір " + modelData.workspace
                    hint: page.titleOf(modelData.mode)
                    Button { text: "Як усі"; onClicked: backend.clearWorkspaceOverride(modelData.workspace) }
                }
            }
            SettingRow {
                label: "Усім — загальний макет"
                Button {
                    text: "Застосувати"
                    highlighted: true
                    onClicked: backend.setWindowLayout(page.current, true)
                }
            }
        }

        Section {
            title: "Перемикання"
            Label {
                Layout.fillWidth: true
                Layout.topMargin: 10
                wrapMode: Text.Wrap
                color: theme.foreground
                text: "Super + L перемикає поточний робочий простір між позначеними макетами (Super + Alt + L — у зворотному порядку)."
            }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                color: theme.muted
                font.pixelSize: 12
                text: page.cycle.length < 2 ? "Позначено менше двох — перемикання вимкнено." : "Зараз: " + page.cycle.map(m => page.titleOf(m)).join(" ↔ ")
            }
            Flow {
                Layout.fillWidth: true
                Layout.topMargin: 4
                Layout.bottomMargin: 8
                spacing: 8
                Repeater {
                    model: page.layouts
                    delegate: CheckBox {
                        required property var modelData
                        text: modelData.title
                        checked: page.cycle.indexOf(modelData.id) >= 0
                        onToggled: {
                            const set = page.cycle.filter(m => m !== modelData.id)
                            if (checked) set.push(modelData.id)
                            backend.setLayoutCycleModes(set)
                        }
                    }
                }
            }
        }

        Section {
            title: "Плитка"
            visible: page.current === "dwindle"
            OptionSwitch { label: "Зберігати напрям поділу"; option: "dwindle:preserve_split"; hint: "Поділ не змінюється, коли вікно змінює розмір." }
            SettingRow {
                label: "Куди ставити нове вікно"
                overridden: { backend.revision; return backend.isOverridden("dwindle:force_split") }
                onReset: backend.resetOption("dwindle:force_split")
                ComboBox {
                    Layout.preferredWidth: 240
                    model: ["За курсором миші", "Ліворуч / згори", "Праворуч / знизу"]
                    currentIndex: { backend.revision; return backend.option("dwindle:force_split") }
                    onActivated: backend.setOption("dwindle:force_split", currentIndex)
                }
            }
            OptionSwitch { label: "Розумний поділ"; option: "dwindle:smart_split"; hint: "Напрям поділу залежить від того, в яку частину вікна вказує курсор." }
            OptionSlider { label: "Пропорція поділу"; option: "dwindle:default_split_ratio"; from: 0.3; to: 1.7; step: 0.05; decimals: 2; hint: "1 — навпіл." }
        }

        Section {
            title: "Прокрутка"
            visible: page.current === "scrolling"
            OptionSlider { label: "Ширина колонки"; option: "scrolling:column_width"; from: 0.2; to: 1; step: 0.01; decimals: 2; hint: "Частка ширини екрана для нового вікна." }
            OptionSwitch { label: "Одне вікно — на весь екран"; option: "scrolling:fullscreen_on_one_column" }
            OptionSwitch { label: "Прокручувати до активного вікна"; option: "scrolling:follow_focus" }
        }
        Item { height: 28 }
    }

    function choose(id) {
        if (id === current) return
        backend.setWindowLayout(id, true)
        current = id
    }
}
