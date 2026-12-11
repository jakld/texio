import QtQuick
import texio

// One row in a source-list sidebar.
Item {
    id: root

    property string iconName: ""
    property string text: ""
    property string detail: ""
    property bool selected: false
    property int depth: 0

    signal clicked()

    implicitHeight: Theme.sidebarRowHeight
    implicitWidth: 200

    Rectangle {
        anchors.fill: parent
        anchors.leftMargin: Theme.space2
        anchors.rightMargin: Theme.space2
        radius: Theme.radiusControl
        color: root.selected ? Theme.accentSubtle
             : area.pressed ? Theme.fillPressed
             : area.containsMouse ? Theme.fillHover : "transparent"
    }

    Row {
        anchors.verticalCenter: parent.verticalCenter
        x: Theme.space4 + root.depth * Theme.space4
        width: parent.width - x - Theme.space4
        spacing: Theme.space2

        Icon {
            anchors.verticalCenter: parent.verticalCenter
            visible: root.iconName.length > 0
            glyph: root.iconName
            color: root.selected ? Theme.accent : Theme.textSecondary
        }
        UiText {
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width - (root.iconName.length > 0 ? Theme.iconSize + parent.spacing : 0)
                   - (detailText.visible ? detailText.implicitWidth + parent.spacing : 0)
            text: root.text
            font.weight: root.selected ? Font.Medium : Font.Normal
        }
        UiText {
            id: detailText
            anchors.verticalCenter: parent.verticalCenter
            visible: root.detail.length > 0
            text: root.detail
            font.pixelSize: Theme.sizeSubheadline
            color: Theme.textTertiary
        }
    }

    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        onClicked: root.clicked()
    }
}
