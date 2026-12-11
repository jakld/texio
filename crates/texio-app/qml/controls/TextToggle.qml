import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
import texio

// Small borderless toggle showing a short text label (e.g. "Aa" for case sensitivity).
T.AbstractButton {
    id: control

    property string toolTipText: ""

    checkable: true
    implicitWidth: Math.max(Theme.controlSmall + 2, label.implicitWidth + Theme.space3)
    implicitHeight: Theme.controlSmall + 2
    hoverEnabled: true
    focusPolicy: Qt.TabFocus

    contentItem: UiText {
        id: label
        text: control.text
        horizontalAlignment: Text.AlignHCenter
        font.pixelSize: Theme.sizeCallout
        font.weight: Font.DemiBold
        color: control.checked ? Theme.accent : Theme.textSecondary
    }

    background: Rectangle {
        radius: Theme.radiusControl
        color: control.down ? Theme.fillPressed
             : control.checked ? Theme.accentSubtle
             : control.hovered ? Theme.fillHover : "transparent"
        FocusRing { visible: control.visualFocus }
    }

    ToolTip.visible: hovered && toolTipText.length > 0
    ToolTip.text: toolTipText
    ToolTip.delay: 700
}
