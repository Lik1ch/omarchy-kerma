import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// One setting: a label and hint on the left, its control on the right, and a
// reset button when Kerma has overridden it.
RowLayout {
    id: row
    property string label
    property string hint
    property bool overridden: false
    signal reset()
    default property alias control: holder.data
    Layout.fillWidth: true
    Layout.minimumHeight: 52
    spacing: 12

    ColumnLayout {
        Layout.fillWidth: true
        Layout.topMargin: 6
        Layout.bottomMargin: 6
        spacing: 2
        Label { text: row.label; color: theme.foreground; Layout.fillWidth: true; wrapMode: Text.Wrap }
        Label {
            text: row.hint
            visible: text.length > 0
            color: theme.muted
            font.pixelSize: 12
            wrapMode: Text.Wrap
            Layout.fillWidth: true
        }
    }
    RowLayout {
        id: holder
        spacing: 8
    }
    ToolButton {
        text: ""
        visible: row.overridden
        ToolTip.visible: hovered
        ToolTip.text: qsTr("Restore the default")
        onClicked: row.reset()
    }
}
