import QtQuick
import QtQuick.Controls
import QtQuick.Layouts

ColumnLayout {
    property string title
    property string subtitle
    spacing: 4
    Layout.fillWidth: true
    Layout.bottomMargin: 8
    Label { text: title; font.pixelSize: 24; font.bold: true; color: theme.foreground }
    Label {
        text: subtitle
        visible: subtitle.length > 0
        color: theme.muted
        wrapMode: Text.Wrap
        Layout.fillWidth: true
    }
}
