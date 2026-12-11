import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
import texio

// Borderless square button for toolbars and panel headers.
// `checked` shows a persistent "on" state (e.g. a visible panel).
T.AbstractButton {
    id: control

    property string iconName: ""
    property string toolTipText: ""
    property int size: Theme.controlRegular

    implicitWidth: size
    implicitHeight: size
    hoverEnabled: true
    focusPolicy: Qt.TabFocus

    contentItem: Item {
        Icon {
            anchors.centerIn: parent
            glyph: control.iconName
            color: !control.enabled ? Theme.textTertiary
                 : control.checked ? Theme.accent : Theme.textSecondary
        }
    }

    background: Rectangle {
        radius: Theme.radiusControl
        color: control.down ? Theme.fillPressed
             : control.checked ? Theme.accentSubtle
             : control.hovered ? Theme.fillHover : "transparent"
        Behavior on color { ColorAnimation { duration: Theme.durationFast } }
        FocusRing { visible: control.visualFocus }
    }

    ToolTip.visible: hovered && toolTipText.length > 0
    ToolTip.text: toolTipText
    ToolTip.delay: 700
}
