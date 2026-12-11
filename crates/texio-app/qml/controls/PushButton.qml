import QtQuick
import QtQuick.Templates as T
import texio

// Push button. `prominent` fills it with the accent color (one per area at most).
T.Button {
    id: control

    property bool prominent: false
    property string iconName: ""
    /// Shows a trailing chevron: the button opens a menu or cycles through choices.
    property bool showsMenuIndicator: false
    readonly property color foreground: !enabled ? Theme.textTertiary
        : prominent ? Theme.textOnAccent : Theme.textPrimary

    implicitHeight: Theme.controlRegular
    implicitWidth: Math.max(implicitHeight, implicitContentWidth + leftPadding + rightPadding)
    leftPadding: iconName.length > 0 ? Theme.space2 + 2 : Theme.space3
    rightPadding: showsMenuIndicator ? Theme.space2 : Theme.space3
    hoverEnabled: true
    focusPolicy: Qt.TabFocus
    font.family: Theme.fontUi
    font.pixelSize: Theme.sizeBody
    font.weight: Font.Medium

    contentItem: Row {
        spacing: Theme.space1 + 2
        Icon {
            anchors.verticalCenter: parent.verticalCenter
            visible: control.iconName.length > 0
            glyph: control.iconName
            size: 14
            color: control.foreground
        }
        Text {
            anchors.verticalCenter: parent.verticalCenter
            text: control.text
            font: control.font
            color: control.foreground
        }
        Icon {
            anchors.verticalCenter: parent.verticalCenter
            visible: control.showsMenuIndicator
            glyph: "chevron-down"
            size: 12
            color: control.prominent ? control.foreground : Theme.textSecondary
        }
    }

    background: Rectangle {
        radius: Theme.radiusControl
        color: control.prominent
            ? (control.down ? Theme.accentPressed : control.hovered ? Theme.accentHover : Theme.accent)
            : (control.down ? Theme.controlPressed : control.hovered ? Theme.controlHover : Theme.controlBackground)
        border.width: control.prominent ? 0 : Theme.hairline
        border.color: Theme.controlBorder
        Behavior on color { ColorAnimation { duration: Theme.durationFast } }
        FocusRing { visible: control.visualFocus }
    }
}
