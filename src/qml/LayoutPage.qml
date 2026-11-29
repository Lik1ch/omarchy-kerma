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
        { id: "dwindle", title: qsTr("Tiling"), icon: "\u{F0570}",
          text: qsTr("Classic tiling: each new window splits the space of the active one in half. Windows never overlap.") },
        { id: "scrolling", title: qsTr("Scrolling"), icon: "\uf07e",
          text: qsTr("Each new window opens as a new column on the right, and the strip of windows scrolls, like in niri. Windows never shrink.") },
        { id: "floating", title: qsTr("Free windows, like Windows"), icon: "\uf2d2",
          text: qsTr("Windows with title bars open in the middle of the screen and can be dragged and resized freely.") }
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
            title: qsTr("Window layout")
            subtitle: qsTr("How Hyprland arranges windows. Pick one style for every workspace.")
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
            title: qsTr("Workspaces with their own layout")
            visible: page.overrides.length > 0
            Label {
                Layout.fillWidth: true
                Layout.topMargin: 8
                wrapMode: Text.Wrap
                color: theme.muted
                text: qsTr("These workspaces don't follow the common choice (their layout was changed with Super + L).")
            }
            Repeater {
                model: page.overrides
                delegate: SettingRow {
                    required property var modelData
                    label: qsTr("Workspace %1").arg(modelData.workspace)
                    hint: page.titleOf(modelData.mode)
                    Button { text: qsTr("Like the rest"); onClicked: backend.clearWorkspaceOverride(modelData.workspace) }
                }
            }
            SettingRow {
                label: qsTr("Common layout for all")
                Button {
                    text: qsTr("Apply")
                    highlighted: true
                    onClicked: backend.setWindowLayout(page.current, true)
                }
            }
        }

        Section {
            title: qsTr("Switching")
            Label {
                Layout.fillWidth: true
                Layout.topMargin: 10
                wrapMode: Text.Wrap
                color: theme.foreground
                text: qsTr("Super + L switches the current workspace between the checked layouts (Super + Alt + L goes the other way).")
            }
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                color: theme.muted
                font.pixelSize: 12
                text: page.cycle.length < 2 ? qsTr("Fewer than two checked — switching is off.") : qsTr("Now: %1").arg(page.cycle.map(m => page.titleOf(m)).join(" ↔ "))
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
            title: qsTr("Tiling")
            visible: page.current === "dwindle"
            OptionSwitch { label: qsTr("Keep the split direction"); option: "dwindle:preserve_split"; hint: qsTr("The split stays the same when a window is resized.") }
            SettingRow {
                label: qsTr("Where new windows go")
                overridden: { backend.revision; return backend.isOverridden("dwindle:force_split") }
                onReset: backend.resetOption("dwindle:force_split")
                ComboBox {
                    Layout.preferredWidth: 240
                    model: [qsTr("Follow the mouse"), qsTr("Left / top"), qsTr("Right / bottom")]
                    currentIndex: { backend.revision; return backend.option("dwindle:force_split") }
                    onActivated: backend.setOption("dwindle:force_split", currentIndex)
                }
            }
            OptionSwitch { label: qsTr("Smart split"); option: "dwindle:smart_split"; hint: qsTr("The split direction depends on which part of the window the pointer is over.") }
            OptionSlider { label: qsTr("Split ratio"); option: "dwindle:default_split_ratio"; from: 0.3; to: 1.7; step: 0.05; decimals: 2; hint: qsTr("1 is half and half.") }
        }

        Section {
            title: qsTr("Scrolling")
            visible: page.current === "scrolling"
            OptionSlider { label: qsTr("Column width"); option: "scrolling:column_width"; from: 0.2; to: 1; step: 0.01; decimals: 2; hint: qsTr("Share of the screen width for a new window.") }
            OptionSwitch { label: qsTr("A single window fills the screen"); option: "scrolling:fullscreen_on_one_column" }
            OptionSwitch { label: qsTr("Scroll to the focused window"); option: "scrolling:follow_focus" }
        }
        Item { height: 28 }
    }

    function choose(id) {
        if (id === current) return
        backend.setWindowLayout(id, true)
        current = id
    }
}
