import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// A Hyprland option on a slider: previewed live while dragging, saved on
// release.
SettingRow {
    id: row
    property string option
    property real from: 0
    property real to: 10
    property real step: 1
    property int decimals: 0
    property string suffix: ""
    readonly property var current: { backend.revision; return backend.option(option) }

    overridden: { backend.revision; return backend.isOverridden(option) }
    onReset: backend.resetOption(option)

    Label {
        text: Number(slider.value).toLocaleString(Qt.locale(), 'f', row.decimals) + row.suffix
        color: theme.foreground
        Layout.preferredWidth: 64
        horizontalAlignment: Text.AlignRight
    }
    Slider {
        id: slider
        Layout.preferredWidth: 240
        from: row.from
        to: row.to
        stepSize: row.step
        snapMode: Slider.SnapAlways
        value: Number(row.current)
        function typed() { return row.decimals > 0 ? Number(value.toFixed(row.decimals)) : Math.round(value) }
        onMoved: backend.previewOption(row.option, typed())
        onPressedChanged: if (!pressed) backend.setOption(row.option, typed())
    }
}
