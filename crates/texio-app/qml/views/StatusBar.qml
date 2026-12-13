import QtQuick
import QtQuick.Layouts
import texio

// Thin status bar: cursor position on the left, build state on the right.
Item {
    id: root

    property int line: 1
    property int column: 1
    property string engineLabel: ""
    property string statusText: ""
    property color statusColor: Theme.success
    // A newer version of texio, or ""
    property string availableUpdate: ""

    // The branch of the git remote that has commits that are missing here, or ""
    property string remoteNews: ""

    signal remoteDismissed()
    signal updateOpened()
    signal updateDismissed()

    implicitHeight: Theme.statusBarHeight

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.space5
        anchors.rightMargin: Theme.space5
        spacing: Theme.space4

        UiText {
            text: qsTr("Ln %1, Col %2").arg(root.line).arg(root.column)
            font.pixelSize: Theme.sizeSubheadline
            font.features: { "tnum": 1 }
            color: Theme.textSecondary
        }
        Item { Layout.fillWidth: true }
        NoticePill {
            text: root.remoteNews.length > 0 ? qsTr("New changes on %1").arg(root.remoteNews) : ""
            toolTipText: qsTr("“git pull” brings them here. texio itself never changes the repository.")
            hideText: qsTr("Hide")
            onDismissed: root.remoteDismissed()
        }
        NoticePill {
            text: root.availableUpdate.length > 0 ? qsTr("texio %1 is available").arg(root.availableUpdate) : ""
            hideText: qsTr("Hide for this version")
            clickable: true
            onOpened: root.updateOpened()
            onDismissed: root.updateDismissed()
        }
        UiText {
            text: root.engineLabel
            font.pixelSize: Theme.sizeSubheadline
            color: Theme.textSecondary
        }
        Row {
            spacing: Theme.space1 + 2
            Rectangle {
                anchors.verticalCenter: parent.verticalCenter
                width: 7
                height: 7
                radius: 3.5
                color: root.statusColor
            }
            UiText {
                anchors.verticalCenter: parent.verticalCenter
                text: root.statusText
                font.pixelSize: Theme.sizeSubheadline
                color: Theme.textSecondary
            }
        }
    }
}
