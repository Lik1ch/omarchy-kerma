import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

// A titled card that stacks setting rows.
ColumnLayout {
    id: section
    property string title
    default property alias content: body.data
    spacing: 8
    Layout.fillWidth: true
    Layout.bottomMargin: 12

    Label {
        text: section.title
        visible: text.length > 0
        color: theme.accent
        font.bold: true
        font.pixelSize: 13
        font.capitalization: Font.AllUppercase
        Layout.leftMargin: 4
    }
    Rectangle {
        Layout.fillWidth: true
        implicitHeight: body.implicitHeight + 16
        radius: Math.min(10, theme.radius)
        color: theme.surface
        ColumnLayout {
            id: body
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.top: parent.top
            anchors.margins: 8
            anchors.leftMargin: 16
            anchors.rightMargin: 12
            spacing: 0
        }
    }
}
