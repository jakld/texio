import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// Problems and raw build log, on a card.
Rectangle {
    id: root

    property string diagnosticsJson: "[]"
    property string log: ""
    property alias currentIndex: tabs.currentIndex
    readonly property var problems: {
        try {
            return JSON.parse(diagnosticsJson)
        } catch (e) {
            return []
        }
    }

    signal closeRequested()
    signal problemActivated(string path, int line)

    radius: Theme.radiusCard
    color: Theme.contentBackground

    Shadow {}

    function severityIcon(s) {
        return s === "error" ? "x-circle" : "alert-triangle"
    }
    function severityColor(s) {
        return s === "error" ? Theme.error : s === "warning" ? Theme.warning : Theme.textTertiary
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        Item {
            Layout.fillWidth: true
            implicitHeight: 44

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: Theme.space2
                anchors.rightMargin: Theme.space2
                spacing: Theme.space2

                SegmentedControl {
                    id: tabs
                    Layout.preferredWidth: 230
                    implicitHeight: Theme.controlRegular - 2
                    model: [
                        { icon: "alert-triangle", text: root.problems.length > 0 ? qsTr("Problems %1").arg(root.problems.length) : qsTr("Problems") },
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

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.leftMargin: Theme.space2
            Layout.rightMargin: Theme.space2
            Layout.bottomMargin: Theme.space2
            currentIndex: tabs.currentIndex

            Item {
                ListView {
                    id: problemList
                    anchors.fill: parent
                    clip: true
                    model: root.problems
                    boundsBehavior: Flickable.StopAtBounds
                    ScrollBar.vertical: ScrollBar {}

                    delegate: Rectangle {
                        id: row
                        required property var modelData
                        required property int index
                        width: problemList.width
                        height: 30
                        radius: height / 2
                        color: hover.hovered ? Theme.fillHover : "transparent"

                        HoverHandler { id: hover }
                        TapHandler {
                            onTapped: if (row.modelData.path.length > 0)
                                root.problemActivated(row.modelData.path, row.modelData.line)
                        }

                        RowLayout {
                            anchors.fill: parent
                            anchors.leftMargin: Theme.space3
                            anchors.rightMargin: Theme.space3
                            spacing: Theme.space2

                            Icon {
                                glyph: root.severityIcon(row.modelData.severity)
                                color: root.severityColor(row.modelData.severity)
                                size: 14
                            }
                            UiText {
                                Layout.fillWidth: true
                                text: row.modelData.message
                                elide: Text.ElideRight
                                font.pixelSize: Theme.sizeCallout
                            }
                            UiText {
                                visible: row.modelData.display.length > 0
                                text: row.modelData.display + (row.modelData.line > 0 ? ":" + row.modelData.line : "")
                                font.pixelSize: Theme.sizeSubheadline
                                font.features: { "tnum": 1 }
                                color: Theme.textSecondary
                            }
                        }
                    }
                }
                EmptyState {
                    visible: root.problems.length === 0
                    anchors.centerIn: parent
                    iconName: "check-circle"
                    iconColor: Theme.success
                    title: qsTr("No problems")
                    message: qsTr("Errors and warnings from the last build show up here.")
                }
            }
            Item {
                ScrollView {
                    anchors.fill: parent
                    visible: root.log.length > 0
                    TextArea {
                        readOnly: true
                        text: root.log
                        selectByMouse: true
                        wrapMode: TextEdit.NoWrap
                        font.family: Theme.fontMono
                        font.pixelSize: Theme.sizeCallout
                        color: Theme.textSecondary
                        selectionColor: Theme.editorSelection
                        background: null
                        leftPadding: Theme.space3
                        topPadding: Theme.space2
                    }
                }
                EmptyState {
                    visible: root.log.length === 0
                    anchors.centerIn: parent
                    iconName: "terminal"
                    title: qsTr("No build log")
                    message: qsTr("Run a build to see the engine output.")
                }
            }
        }
    }
}
