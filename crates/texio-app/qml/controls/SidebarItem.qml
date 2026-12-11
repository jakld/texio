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
    property bool expandable: false
    property bool expanded: false
    property bool emphasized: false

    signal clicked()
    signal doubleClicked()
    signal contextMenuRequested(real x, real y)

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
        x: Theme.space3 + root.depth * Theme.space4
        width: parent.width - x - Theme.space4
        spacing: Theme.space1 + 2

        Icon {
            anchors.verticalCenter: parent.verticalCenter
            glyph: root.expanded ? "chevron-down" : "chevron-right"
            size: 12
            color: Theme.textTertiary
            opacity: root.expandable ? 1 : 0
        }
        Icon {
            anchors.verticalCenter: parent.verticalCenter
            visible: root.iconName.length > 0
            glyph: root.iconName
            color: root.selected ? Theme.accent : Theme.textSecondary
        }
        UiText {
            anchors.verticalCenter: parent.verticalCenter
            width: parent.width - 12 - parent.spacing
                   - (root.iconName.length > 0 ? Theme.iconSize + parent.spacing : 0)
                   - (detailText.visible ? detailText.implicitWidth + parent.spacing : 0)
            text: root.text
            font.weight: root.selected || root.emphasized ? Font.Medium : Font.Normal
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
        acceptedButtons: Qt.LeftButton | Qt.RightButton
        onClicked: mouse => {
            if (mouse.button === Qt.RightButton)
                root.contextMenuRequested(mouse.x, mouse.y)
            else
                root.clicked()
        }
        onDoubleClicked: mouse => {
            if (mouse.button === Qt.LeftButton)
                root.doubleClicked()
        }
    }
}
