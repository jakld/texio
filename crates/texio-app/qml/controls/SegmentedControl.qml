import QtQuick
import QtQuick.Controls.Basic
import texio

// macOS-style segmented control. model: [{ text: "…", icon: "…" }, …]
Item {
    id: root

    property var model: []
    property int currentIndex: 0
    property bool iconOnly: false
    property int segmentMinWidth: iconOnly ? 36 : 72
    readonly property int count: model.length
    readonly property real segmentWidth: (width - 4) / Math.max(1, count)

    signal activated(int index)

    implicitHeight: Theme.controlRegular - 2
    implicitWidth: count * segmentMinWidth + 4

    Rectangle {
        anchors.fill: parent
        radius: Theme.radiusControl + 1
        color: Theme.segmentTrack
    }

    Rectangle {
        id: thumb
        visible: root.count > 0
        y: 2
        x: 2 + root.currentIndex * root.segmentWidth
        width: root.segmentWidth
        height: root.height - 4
        radius: Theme.radiusControl - 1
        color: Theme.dark ? Theme.controlPressed : Theme.controlBackground
        border.width: Theme.hairline
        border.color: Theme.controlBorder
        Behavior on x { NumberAnimation { duration: Theme.durationNormal; easing.type: Theme.easing } }
    }

    Row {
        x: 2
        y: 2
        height: root.height - 4

        Repeater {
            model: root.model

            delegate: Item {
                id: segment
                required property var modelData
                required property int index
                readonly property bool selected: index === root.currentIndex

                width: root.segmentWidth
                height: parent.height

                Row {
                    anchors.centerIn: parent
                    spacing: Theme.space1 + 2
                    Icon {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: (segment.modelData.icon ?? "").length > 0
                        glyph: segment.modelData.icon ?? ""
                        size: 15
                        color: segment.selected ? Theme.textPrimary : Theme.textSecondary
                    }
                    UiText {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: !root.iconOnly
                        text: segment.modelData.text ?? ""
                        font.pixelSize: Theme.sizeCallout
                        font.weight: segment.selected ? Font.DemiBold : Font.Medium
                        color: segment.selected ? Theme.textPrimary : Theme.textSecondary
                    }
                }

                MouseArea {
                    id: area
                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: {
                        root.currentIndex = segment.index
                        root.activated(segment.index)
                    }
                }

                ToolTip.visible: root.iconOnly && area.containsMouse
                ToolTip.text: segment.modelData.text ?? ""
                ToolTip.delay: 700
            }
        }
    }
}
