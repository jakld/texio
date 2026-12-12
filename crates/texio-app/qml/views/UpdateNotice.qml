import QtQuick
import texio

// “texio 1.2.3 is available” in the status bar: a click opens the release page, the cross hides
// the notice for this version.
Rectangle {
    id: root

    property string version: ""

    signal opened()
    signal dismissed()

    visible: version.length > 0
    implicitWidth: row.implicitWidth + Theme.space3 + Theme.space1
    implicitHeight: Theme.controlSmall
    radius: height / 2
    color: area.pressed ? Theme.fillPressed : area.containsMouse ? Theme.fillHover : Theme.accentSubtle
    Accessible.role: Accessible.Button
    Accessible.name: label.text
    Accessible.onPressAction: opened()

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: root.opened()
    }

    Row {
        id: row
        anchors.verticalCenter: parent.verticalCenter
        x: Theme.space3
        spacing: Theme.space1
        UiText {
            id: label
            anchors.verticalCenter: parent.verticalCenter
            text: qsTr("texio %1 is available").arg(root.version)
            font.pixelSize: Theme.sizeSubheadline
            font.weight: Font.Medium
            color: Theme.accent
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            size: Theme.controlSmall - 4
            iconName: "x"
            toolTipText: qsTr("Hide for this version")
            onClicked: root.dismissed()
        }
    }
}
