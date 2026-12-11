import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// PDF preview. Rendering via pdfium arrives in M2, live updates in M3.
Rectangle {
    id: root

    property real zoom: 1.0
    property bool fitToWidth: true
    property bool live: true
    // No PDF rendering yet (M2); until then only the empty state is shown.
    property bool hasDocument: false
    readonly property real pageWidthPt: 595
    readonly property real pageHeightPt: 842
    readonly property real effectiveZoom: fitToWidth
        ? Math.max(0.1, (pageArea.width - 2 * Theme.space6) / pageWidthPt)
        : zoom

    function setZoom(z) {
        zoom = Math.min(4, Math.max(0.25, z))
        fitToWidth = false
    }

    color: Theme.canvasBackground

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 34
            color: Theme.windowBackground

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: Theme.space2
                anchors.rightMargin: Theme.space3
                spacing: 2

                IconButton {
                    iconName: "zoom-out"
                    size: Theme.controlSmall + 2
                    toolTipText: qsTr("Zoom out")
                    onClicked: root.setZoom(root.effectiveZoom - 0.1)
                }
                UiText {
                    Layout.preferredWidth: 44
                    horizontalAlignment: Text.AlignHCenter
                    text: Math.round(root.effectiveZoom * 100) + " %"
                    font.pixelSize: Theme.sizeCallout
                    font.features: { "tnum": 1 }
                    color: Theme.textSecondary
                }
                IconButton {
                    iconName: "zoom-in"
                    size: Theme.controlSmall + 2
                    toolTipText: qsTr("Zoom in")
                    onClicked: root.setZoom(root.effectiveZoom + 0.1)
                }
                IconButton {
                    iconName: "fit-width"
                    size: Theme.controlSmall + 2
                    checked: root.fitToWidth
                    toolTipText: qsTr("Fit width")
                    onClicked: root.fitToWidth = true
                }

                Item { Layout.fillWidth: true }

                Rectangle {
                    visible: root.live
                    implicitHeight: 20
                    implicitWidth: liveRow.implicitWidth + 2 * Theme.space2
                    radius: height / 2
                    color: Theme.accentSubtle
                    Row {
                        id: liveRow
                        anchors.centerIn: parent
                        spacing: Theme.space1 + 2
                        Rectangle {
                            anchors.verticalCenter: parent.verticalCenter
                            width: 6
                            height: 6
                            radius: 3
                            color: Theme.accent
                        }
                        UiText {
                            text: qsTr("Live")
                            font.pixelSize: Theme.sizeSubheadline
                            font.weight: Font.DemiBold
                            color: Theme.accent
                        }
                    }
                }
            }
        }
        Hairline { Layout.fillWidth: true }

        Flickable {
            id: pageArea
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: root.hasDocument ? Math.max(width, page.width + 2 * Theme.space6) : width
            contentHeight: root.hasDocument ? page.height + 2 * Theme.space6 : height
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar {}
            ScrollBar.horizontal: ScrollBar {}

            EmptyState {
                visible: !root.hasDocument
                anchors.centerIn: parent
                iconName: "file-text"
                title: qsTr("No preview yet")
                message: qsTr("The PDF appears here after the first build.")
            }

            // Page frame for the PDF (M2). Paper stays white in dark mode, like the PDF itself.
            Rectangle {
                id: page
                visible: root.hasDocument
                x: Math.max(Theme.space6, (pageArea.width - width) / 2)
                y: Theme.space6
                width: root.pageWidthPt * root.effectiveZoom
                height: root.pageHeightPt * root.effectiveZoom
                color: "#FFFFFF"
                border.width: Theme.hairline
                border.color: Theme.separator
            }
        }
    }
}
