import QtQuick
import QtQuick.Layouts
import texio

// Thin status bar: cursor position on the left, build state on the right.
Rectangle {
    id: root

    property int line: 1
    property int column: 1
    property string engineLabel: ""
    property string statusText: ""
    property color statusColor: Theme.success

    implicitHeight: Theme.statusBarHeight
    color: Theme.windowBackground

    Hairline {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.top: parent.top
    }

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.space3
        anchors.rightMargin: Theme.space3
        spacing: Theme.space4

        UiText {
            text: qsTr("Ln %1, Col %2").arg(root.line).arg(root.column)
            font.pixelSize: Theme.sizeSubheadline
            font.features: { "tnum": 1 }
            color: Theme.textSecondary
        }
        Item { Layout.fillWidth: true }
        UiText {
            text: root.engineLabel
            font.pixelSize: Theme.sizeSubheadline
            color: Theme.textSecondary
        }
        Row {
            spacing: Theme.space1 + 2
            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                width: 7
                height: 7
                radius: 3.5
                color: root.statusColor
            }
            UiText {
                anchors.verticalCenter: parent.verticalCenter
                text: root.statusText
                font.pixelSize: Theme.sizeSubheadline
                color: Theme.textSecondary
            }
        }
    }
}
