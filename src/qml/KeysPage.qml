import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

Item {
    id: page
    property var all: []
    property string query: ""

    function reload() {
        const list = backend.bindings()
        const order = ["Змінено в «Кермі»", "Ваш bindings.lua"]
        const rank = g => {
            if (g === "Вимкнені") return 1000
            const i = order.indexOf(g)
            return i >= 0 ? i : (g.startsWith("~") || g.startsWith("/") ? 900 : 10)
        }
        list.forEach((b, i) => b.order = i)
        list.sort((a, b) => rank(a.group) - rank(b.group) || (rank(a.group) === 10 ? a.group.localeCompare(b.group) : 0) || a.order - b.order)
        all = list
    }
    readonly property var shown: {
        const q = query.trim().toLowerCase()
        if (!q) return all
        return all.filter(b => (b.title + " " + b.english + " " + b.pretty + " " + b.keys + " " + (b.arg || "")).toLowerCase().indexOf(q) >= 0)
    }

    Component.onCompleted: reload()
    Connections { target: backend; function onChanged() { page.reload() } }

    Shortcut { sequence: "Ctrl+F"; onActivated: search.forceActiveFocus() }
    Shortcut { sequence: "Ctrl+N"; onActivated: capture.startAdd() }

    KeyCaptureDialog {
        id: capture
        parent: Overlay.overlay
        onAccepted2: (keys, description, command) => {
            if (addMode) backend.addBinding(keys, description, command)
            else backend.moveBinding(binding, keys)
        }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 28
        spacing: 12

        PageHeader {
            title: "Комбінації клавіш"
            subtitle: "Усі гарячі клавіші Hyprland і Omarchy. Зміни записуються в ~/.config/hypr/kerma.lua і діють одразу; ваші власні файли не змінюються."
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: 10
            TextField {
                id: search
                Layout.fillWidth: true
                placeholderText: "Пошук за назвою, клавішами чи командою"
                onTextChanged: page.query = text
                Keys.onEscapePressed: text = ""
            }
            Button {
                text: "  Додати"
                highlighted: true
                onClicked: capture.startAdd()
            }
            Button {
                text: "Скинути все"
                visible: { backend.revision; return backend.overrideCount() > 0 }
                onClicked: confirmReset.open()
            }
        }

        Label {
            text: page.shown.length + " з " + page.all.length
            color: theme.muted
            font.pixelSize: 12
        }

        ListView {
            id: list
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            model: page.shown
            spacing: 2
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
            section.property: "group"
            section.delegate: Label {
                required property string section
                text: section
                color: theme.accent
                font.bold: true
                font.pixelSize: 13
                font.capitalization: Font.AllUppercase
                topPadding: 18
                bottomPadding: 6
                leftPadding: 4
            }

            delegate: Rectangle {
                id: row
                required property var modelData
                width: list.width - 14
                height: 48
                radius: Math.min(6, theme.radius)
                color: hover.hovered ? theme.surface : "transparent"
                opacity: modelData.disabled ? 0.55 : 1
                HoverHandler { id: hover }

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 6
                    spacing: 12

                    // The keys, drawn as key caps.
                    Row {
                        Layout.preferredWidth: 300
                        spacing: 4
                        clip: true
                        Repeater {
                            model: row.modelData.pretty.split(" + ")
                            delegate: Rectangle {
                                required property string modelData
                                height: 26
                                width: Math.max(26, capLabel.implicitWidth + 14)
                                radius: Math.min(5, theme.radius)
                                color: theme.background
                                border.color: Qt.rgba(1, 1, 1, 0.12)
                                Label {
                                    id: capLabel
                                    anchors.centerIn: parent
                                    text: parent.modelData
                                    font.pixelSize: 12
                                    color: theme.foreground
                                }
                            }
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 0
                        Label {
                            text: row.modelData.title || row.modelData.arg || "(без назви)"
                            elide: Text.ElideRight
                            Layout.fillWidth: true
                            color: theme.foreground
                            font.strikeout: row.modelData.disabled
                        }
                        Label {
                            text: row.modelData.kind === "exec" ? row.modelData.arg
                                : row.modelData.kind === "func" ? "функція Lua" : ""
                            visible: text.length > 0 && hover.hovered
                            elide: Text.ElideMiddle
                            Layout.fillWidth: true
                            color: theme.muted
                            font.pixelSize: 11
                        }
                    }

                    ToolButton {
                        text: ""
                        visible: !row.modelData.disabled
                        enabled: row.modelData.editable
                        ToolTip.visible: hovered
                        ToolTip.text: row.modelData.editable ? "Змінити клавіші" : "Дія задана функцією Lua — її можна лише вимкнути"
                        onClicked: capture.startEdit(row.modelData)
                    }
                    ToolButton {
                        text: row.modelData.disabled ? "" : ""
                        ToolTip.visible: hovered
                        ToolTip.text: row.modelData.disabled ? "Увімкнути знову" : "Вимкнути"
                        onClicked: row.modelData.disabled ? backend.resetBinding(row.modelData) : backend.disableBinding(row.modelData)
                    }
                    ToolButton {
                        text: ""
                        visible: row.modelData.ours && !row.modelData.disabled
                        ToolTip.visible: hovered
                        ToolTip.text: "Повернути як було"
                        onClicked: backend.resetBinding(row.modelData)
                    }
                }
            }
        }
    }

    Dialog {
        id: confirmReset
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        title: "Скинути всі зміни?"
        width: 480
        standardButtons: Dialog.Yes | Dialog.No
        Label { text: "Усі комбінації, змінені тут, повернуться до ваших файлів і типових значень Omarchy." ; wrapMode: Text.Wrap; width: parent.width }
        onAccepted: backend.resetAllBindings()
    }
}
