import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// Problems and raw build log.
Rectangle {
    id: root

    signal closeRequested()

    color: Theme.contentBackground

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        Hairline { Layout.fillWidth: true }

        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 36
            color: Theme.windowBackground

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: Theme.space3
                anchors.rightMargin: Theme.space2
                spacing: Theme.space2

                SegmentedControl {
                    id: tabs
                    Layout.preferredWidth: 200
                    implicitHeight: Theme.controlSmall + 2
                    model: [
                        { icon: "alert-triangle", text: qsTr("Problems") },
                        { icon: "terminal", text: qsTr("Log") }
                    ]
                }
                Item { Layout.fillWidth: true }
                IconButton {
                    iconName: "x"
                    size: Theme.controlSmall + 2
                    toolTipText: qsTr("Close panel")
                    onClicked: root.closeRequested()
                }
            }
        }
        Hairline { Layout.fillWidth: true }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: tabs.currentIndex

            Item {
                EmptyState {
                    anchors.centerIn: parent
                    iconName: "check-circle"
                    iconColor: Theme.success
                    title: qsTr("No problems")
                    message: qsTr("Errors and warnings from the last build show up here.")
                }
            }
            Item {
                EmptyState {
                    anchors.centerIn: parent
                    iconName: "terminal"
                    title: qsTr("No build log")
                    message: qsTr("Run a build to see the engine output.")
                }
            }
        }
    }
}
