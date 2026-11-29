import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

SettingRow {
    id: row
    property string option
    // Some options are integers rather than booleans (input:follow_mouse).
    property var onValue: true
    property var offValue: false
    readonly property bool current: { backend.revision; const v = backend.option(option); return typeof onValue === "boolean" ? !!v : v == onValue }
    overridden: { backend.revision; return backend.isOverridden(option) }
    onReset: backend.resetOption(option)

    Switch {
        checked: row.current
        onToggled: backend.setOption(row.option, checked ? row.onValue : row.offValue)
    }
}
