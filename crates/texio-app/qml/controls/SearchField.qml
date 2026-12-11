import QtQuick
import QtQuick.Templates as T
import texio

// Rounded search field with a leading magnifier.
T.TextField {
    id: control

    property bool showIcon: true

    implicitHeight: Theme.controlRegular
    implicitWidth: 200
    leftPadding: showIcon ? Theme.space2 + 16 + Theme.space2 : Theme.space2 + 2
    rightPadding: Theme.space2
    verticalAlignment: TextInput.AlignVCenter
    font.family: Theme.fontUi
    font.pixelSize: Theme.sizeBody
    color: Theme.textPrimary
    selectionColor: Theme.editorSelection
    selectedTextColor: Theme.textPrimary
    placeholderTextColor: Theme.textTertiary
    placeholderText: qsTr("Search")

    Text {
        x: control.leftPadding
        height: control.height
        verticalAlignment: Text.AlignVCenter
        visible: control.length === 0 && !control.preeditText
        text: control.placeholderText
        font: control.font
        color: control.placeholderTextColor
    }

    background: Rectangle {
        radius: Theme.radiusControl
        color: Theme.controlBackground
        border.width: Theme.hairline
        border.color: control.activeFocus ? Theme.accent : Theme.controlBorder

        Icon {
            visible: control.showIcon
            x: Theme.space2
            anchors.verticalCenter: parent.verticalCenter
            glyph: "search"
            size: 14
            color: Theme.textTertiary
        }

        FocusRing { visible: control.activeFocus }
    }
}
