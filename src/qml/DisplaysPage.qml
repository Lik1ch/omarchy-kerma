import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

Item {
    id: page
    property var cfgs: []
    property int selected: 0
    property bool dirty: false
    readonly property var cur: cfgs[selected] || ({})

    function reload() {
        cfgs = backend.monitors()
        if (selected >= cfgs.length) selected = 0
        dirty = false
    }
    function update(i, changes) {
        const copy = cfgs.slice()
        copy[i] = Object.assign({}, copy[i], changes)
        cfgs = copy
        dirty = true
    }
    function logical(c) {
        const rotated = c.transform % 2 === 1
        const mode = c.mode.split("@")[0].split("x")
        const w = Number(mode[0]) / c.scale, h = Number(mode[1]) / c.scale
        return rotated ? { w: h, h: w } : { w: w, h: h }
    }
    // Pull a dragged display onto the nearest edge of another, then shift the
    // whole layout so it starts at 0,0 like Hyprland expects.
    function snap(i, x, y) {
        const me = logical(cfgs[i])
        const threshold = 80
        let bx = x, by = y, bestX = threshold, bestY = threshold
        for (let j = 0; j < cfgs.length; ++j) {
            if (j === i || cfgs[j].disabled) continue
            const o = cfgs[j], ol = logical(o)
            const xs = [o.x + ol.w, o.x - me.w, o.x, o.x + ol.w - me.w]
            const ys = [o.y + ol.h, o.y - me.h, o.y, o.y + ol.h - me.h]
            for (const cx of xs) if (Math.abs(cx - x) < bestX) { bestX = Math.abs(cx - x); bx = cx }
            for (const cy of ys) if (Math.abs(cy - y) < bestY) { bestY = Math.abs(cy - y); by = cy }
        }
        const copy = cfgs.slice()
        copy[i] = Object.assign({}, copy[i], { x: Math.round(bx), y: Math.round(by) })
        let minX = Infinity, minY = Infinity
        for (const c of copy) if (!c.disabled) { minX = Math.min(minX, c.x); minY = Math.min(minY, c.y) }
        for (let k = 0; k < copy.length; ++k)
            copy[k] = Object.assign({}, copy[k], { x: copy[k].x - minX, y: copy[k].y - minY })
        cfgs = copy
        dirty = true
    }
    function apply() {
        if (backend.previewMonitors(cfgs)) {
            confirm.seconds = 15
            confirm.open()
        }
    }

    Component.onCompleted: reload()

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 28
        spacing: 12

        PageHeader {
            title: qsTr("Displays")
            subtitle: qsTr("Drag the displays to arrange them. Settings are remembered for each display, whichever port it is plugged into.")
        }

        // The arrangement.
        Rectangle {
            id: canvas
            Layout.fillWidth: true
            Layout.preferredHeight: 260
            radius: Math.min(10, theme.radius)
            color: theme.sidebar

            readonly property var bounds: {
                let maxX = 1, maxY = 1
                for (const c of page.cfgs) {
                    if (c.disabled) continue
                    const l = page.logical(c)
                    maxX = Math.max(maxX, c.x + l.w); maxY = Math.max(maxY, c.y + l.h)
                }
                return { w: maxX, h: maxY }
            }
            readonly property real factor: Math.min((width - 80) / bounds.w, (height - 60) / bounds.h) * 0.85
            readonly property real offsetX: (width - bounds.w * factor) / 2
            readonly property real offsetY: (height - bounds.h * factor) / 2

            Repeater {
                model: page.cfgs
                delegate: Rectangle {
                    id: mon
                    required property var modelData
                    required property int index
                    readonly property var size: page.logical(modelData)
                    visible: !modelData.disabled
                    width: size.w * canvas.factor
                    height: size.h * canvas.factor
                    x: drag.active ? x : canvas.offsetX + modelData.x * canvas.factor
                    y: drag.active ? y : canvas.offsetY + modelData.y * canvas.factor
                    radius: Math.min(6, theme.radius)
                    color: page.selected === index ? Qt.alpha(theme.accent, 0.25) : theme.surface
                    border.width: 2
                    border.color: page.selected === index ? theme.accent : Qt.rgba(1, 1, 1, 0.15)
                    z: drag.active ? 10 : 1

                    ColumnLayout {
                        anchors.centerIn: parent
                        spacing: 2
                        Label { text: mon.modelData.name; font.bold: true; Layout.alignment: Qt.AlignHCenter; color: theme.foreground }
                        Label {
                            text: mon.modelData.model || mon.modelData.description
                            font.pixelSize: 11
                            color: theme.muted
                            Layout.alignment: Qt.AlignHCenter
                            Layout.maximumWidth: mon.width - 12
                            elide: Text.ElideRight
                        }
                    }

                    TapHandler { onTapped: page.selected = mon.index }
                    DragHandler {
                        id: drag
                        onActiveChanged: {
                            page.selected = mon.index
                            if (!active)
                                page.snap(mon.index, (mon.x - canvas.offsetX) / canvas.factor, (mon.y - canvas.offsetY) / canvas.factor)
                        }
                    }
                }
            }
        }

        // Settings for the selected display.
        ScrollView {
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: availableWidth
            clip: true

            ColumnLayout {
                width: parent.width
                spacing: 0
                visible: page.cfgs.length > 0

                RowLayout {
                    Layout.fillWidth: true
                    Layout.bottomMargin: 10
                    Repeater {
                        model: page.cfgs
                        delegate: Button {
                            required property var modelData
                            required property int index
                            text: modelData.disabled ? qsTr("%1 (off)").arg(modelData.name) : modelData.name
                            checkable: true
                            checked: page.selected === index
                            highlighted: checked
                            onClicked: page.selected = index
                        }
                    }
                }

                Section {
                    title: (page.cur.make ? page.cur.make + " " : "") + (page.cur.model || page.cur.name || "")

                    SettingRow {
                        label: qsTr("On")
                        Switch {
                            checked: !page.cur.disabled
                            onToggled: page.update(page.selected, { disabled: !checked })
                        }
                    }
                    SettingRow {
                        label: qsTr("Resolution and refresh rate")
                        ComboBox {
                            Layout.preferredWidth: 260
                            model: page.cur.modes || []
                            displayText: qsTr("%1 Hz").arg(currentText.replace("@", " · "))
                            delegate: ItemDelegate {
                                required property string modelData
                                width: ListView.view.width
                                text: qsTr("%1 Hz").arg(modelData.replace("@", " · "))
                            }
                            currentIndex: Math.max(0, (page.cur.modes || []).indexOf(page.cur.mode))
                            onActivated: page.update(page.selected, { mode: currentText })
                        }
                    }
                    SettingRow {
                        label: qsTr("Scale")
                        hint: qsTr("Interface size. Fractional values are supported.")
                        ComboBox {
                            id: scaleBox
                            Layout.preferredWidth: 160
                            readonly property var values: [1, 1.25, 1.333333, 1.5, 1.6, 1.666667, 1.75, 2, 2.5, 3]
                            model: values.map(v => Math.round(v * 100) + "%")
                            currentIndex: {
                                const s = page.cur.scale || 1
                                let best = 0
                                for (let i = 0; i < values.length; ++i)
                                    if (Math.abs(values[i] - s) < Math.abs(values[best] - s)) best = i
                                return best
                            }
                            onActivated: page.update(page.selected, { scale: values[currentIndex] })
                        }
                    }
                    SettingRow {
                        label: qsTr("Rotation")
                        ComboBox {
                            Layout.preferredWidth: 220
                            model: [qsTr("Normal"), "90°", "180°", "270°", qsTr("Flipped"), qsTr("Flipped 90°"), qsTr("Flipped 180°"), qsTr("Flipped 270°")]
                            currentIndex: page.cur.transform || 0
                            onActivated: page.update(page.selected, { transform: currentIndex })
                        }
                    }
                    SettingRow {
                        label: qsTr("Position")
                        hint: qsTr("In logical pixels, from the top left corner.")
                        Label {
                            text: (page.cur.x || 0) + " × " + (page.cur.y || 0)
                            color: theme.foreground
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    Layout.topMargin: 6
                    spacing: 10
                    Button {
                        text: qsTr("Apply")
                        highlighted: true
                        enabled: page.dirty
                        onClicked: page.apply()
                    }
                    Button {
                        text: qsTr("Discard changes")
                        enabled: page.dirty
                        onClicked: page.reload()
                    }
                    Item { Layout.fillWidth: true }
                    Button {
                        text: qsTr("Use my files")
                        visible: { backend.revision; return backend.hasMonitorOverrides() }
                        onClicked: { backend.resetMonitors(); page.reload() }
                    }
                }
            }
        }
    }

    Dialog {
        id: confirm
        property int seconds: 15
        parent: Overlay.overlay
        anchors.centerIn: parent
        modal: true
        closePolicy: Popup.NoAutoClose
        title: qsTr("Keep these settings?")
        width: 440
        onOpened: countdown.start()
        onClosed: countdown.stop()

        Timer {
            id: countdown
            interval: 1000
            repeat: true
            onTriggered: {
                confirm.seconds -= 1
                if (confirm.seconds <= 0) {
                    confirm.close()
                    backend.revertMonitors()
                    page.reload()
                }
            }
        }
        ColumnLayout {
            width: parent.width
            spacing: 16
            Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                text: qsTr("If the picture is broken, do nothing: the previous settings come back in %1 s.").arg(confirm.seconds)
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                Button {
                    text: qsTr("Revert")
                    onClicked: { confirm.close(); backend.revertMonitors(); page.reload() }
                }
                Button {
                    text: qsTr("Keep")
                    highlighted: true
                    onClicked: { confirm.close(); backend.keepMonitors(page.cfgs); page.reload() }
                }
            }
        }
    }
}
