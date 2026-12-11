import QtQuick
import texio

// Transient message banner (floating, so it may carry a hairline border on an elevated surface).
Rectangle {
    id: toast

    property bool error: false

    function show(message, isError) {
        label.text = message
        error = isError
        opacity = 1
        hideTimer.restart()
    }

    implicitWidth: Math.min(560, row.implicitWidth + 2 * Theme.space4)
    implicitHeight: 36
    radius: Theme.radiusCard
    color: Theme.elevatedBackground
    border.width: Theme.hairline
    border.color: Theme.controlBorder
    opacity: 0
    visible: opacity > 0
    Behavior on opacity { NumberAnimation { duration: Theme.durationNormal } }

    Row {
        id: row
        anchors.centerIn: parent
        spacing: Theme.space2
        Icon {
            anchors.verticalCenter: parent.verticalCenter
            glyph: toast.error ? "alert-triangle" : "check-circle"
            color: toast.error ? Theme.error : Theme.success
        }
        UiText {
            id: label
            anchors.verticalCenter: parent.verticalCenter
            width: Math.min(implicitWidth, 500)
        }
    }

    Timer {
        id: hideTimer
        interval: toast.error ? 6000 : 2500
        onTriggered: toast.opacity = 0
    }

    MouseArea {
        anchors.fill: parent
        onClicked: toast.opacity = 0
    }
}
