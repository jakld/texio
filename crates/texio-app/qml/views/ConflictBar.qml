import QtQuick
import QtQuick.Layouts
import texio

// Above the text when another program changed the file and there are unsaved changes here.
Rectangle {
    id: root

    property string fileName: ""

    signal diskChosen()
    signal mineChosen()

    implicitHeight: row.implicitHeight + Theme.space2 * 2
    radius: Theme.radiusCard - Theme.space1 - 2
    color: Theme.windowBackground

    RowLayout {
        id: row
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: Theme.space3
        anchors.rightMargin: Theme.space2
        spacing: Theme.space2

        Icon {
            glyph: "alert-triangle"
            size: 16
            color: Theme.warning
        }
        UiText {
            Layout.fillWidth: true
            wrapMode: Text.Wrap
            maximumLineCount: 4
            text: qsTr("%1 changed on disk, and you have unsaved changes. Which version do you want?").arg(root.fileName)
            font.pixelSize: Theme.sizeCallout
        }
        PushButton {
            text: qsTr("From Disk")
            onClicked: root.diskChosen()
        }
        PushButton {
            text: qsTr("Mine")
            onClicked: root.mineChosen()
        }
    }
}
