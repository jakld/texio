import QtQuick
import QtQuick.Templates as T
import texio

// Compact switch with an optional label on the right.
T.Switch {
    id: control

    implicitHeight: Theme.controlRegular
    implicitWidth: leftPadding + rightPadding + contentItem.implicitWidth
    padding: 0
    spacing: Theme.space2
    hoverEnabled: true
    focusPolicy: Qt.TabFocus
    font.family: Theme.fontUi
    font.pixelSize: Theme.sizeBody
    font.weight: Font.Medium

    indicator: Rectangle {
        x: control.leftPadding
        anchors.verticalCenter: parent.verticalCenter
        width: 34
        height: 20
        radius: height / 2
        color: control.checked ? (control.hovered ? Theme.accentHover : Theme.accent)
                               : (control.hovered ? Theme.controlPressed : Theme.dark ? Theme.controlPressed : "#CFCFD6")
        Behavior on color { ColorAnimation { duration: Theme.durationFast } }

        Rectangle {
            y: 2
            x: control.checked ? parent.width - width - 2 : 2
            width: 16
            height: 16
            radius: 8
            color: "#FFFFFF"
            Behavior on x { NumberAnimation { duration: Theme.durationNormal; easing.type: Theme.easing } }
        }

        FocusRing { visible: control.visualFocus }
    }

    contentItem: Text {
        leftPadding: control.indicator.width + (control.text.length > 0 ? control.spacing : 0)
        text: control.text
        font: control.font
        color: control.enabled ? Theme.textPrimary : Theme.textTertiary
        verticalAlignment: Text.AlignVCenter
    }
}
