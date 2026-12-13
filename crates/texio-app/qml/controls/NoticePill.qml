import QtQuick
import QtQuick.Controls.Basic
import texio

// Short piece of news in the status bar, with a cross to hide it. `clickable` if there is
// something to open.
Rectangle {
    id: root

    property string text: ""
    property string toolTipText: ""
    property string hideText: ""
    property bool clickable: false

    signal opened()
    signal dismissed()

    visible: text.length > 0
    implicitWidth: row.implicitWidth + Theme.space3 + Theme.space1
    implicitHeight: Theme.controlSmall
    radius: height / 2
    color: !clickable ? Theme.accentSubtle
        : area.pressed ? Theme.fillPressed : area.containsMouse ? Theme.fillHover : Theme.accentSubtle
    Accessible.role: clickable ? Accessible.Button : Accessible.StaticText
    Accessible.name: text
    Accessible.description: toolTipText
    Accessible.onPressAction: if (clickable) opened()

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        cursorShape: root.clickable ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: if (root.clickable) root.opened()
        ToolTip.visible: containsMouse && root.toolTipText.length > 0
        ToolTip.text: root.toolTipText
        ToolTip.delay: 600
    }

    Row {
        id: row
        anchors.verticalCenter: parent.verticalCenter
        x: Theme.space3
        spacing: Theme.space1
        UiText {
            anchors.verticalCenter: parent.verticalCenter
            text: root.text
            font.pixelSize: Theme.sizeSubheadline
            font.weight: Font.Medium
            color: Theme.accent
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            size: Theme.controlSmall - 4
            iconName: "x"
            toolTipText: root.hideText
            onClicked: root.dismissed()
        }
    }
}
