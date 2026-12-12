import QtQuick
import QtQuick.Templates as T
import texio

// Rounded search field with a leading magnifier.
T.TextField {
    id: control

    property bool showIcon: true

    implicitHeight: Theme.controlRegular
    implicitWidth: 200
    leftPadding: showIcon ? Theme.space3 + 14 + Theme.space2 : Theme.space3 + 2
    rightPadding: Theme.space3
    hoverEnabled: true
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
        radius: height / 2
        color: control.activeFocus ? Theme.contentBackground
             : control.hovered ? Theme.controlHover : Theme.controlBackground
        Behavior on color { ColorAnimation { duration: Theme.durationFast } }

        Icon {
            visible: control.showIcon
            x: Theme.space3
            anchors.verticalCenter: parent.verticalCenter
            glyph: "search"
            size: 14
            color: Theme.textTertiary
        }

        // inside the field, so neighbours and clipping panes leave it whole
        FocusRing {
            anchors.margins: 0
            radius: parent.radius
            visible: control.activeFocus
        }
    }
}
