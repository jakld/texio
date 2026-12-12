import QtQuick
import texio

// Keyboard focus indicator drawn just outside its parent's shape.
Rectangle {
    property real baseRadius: parent ? parent.radius : 0
    anchors.fill: parent
    anchors.margins: -3
    radius: baseRadius + 3
    color: "transparent"
    border.width: 2
    border.color: Theme.focusRing
}
