import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// PDF preview: toolbar (zoom, page, live badge) above the continuous page view.
// The pages lie on the window itself, each with its own shadow.
Item {
    id: root

    // Pages to show (see PdfView.pages).
    property string pages: "[]"
    property bool live: true
    property bool busy: false
    // The pages come from the real-time engine (and will be replaced by exact ones).
    property bool realtime: false
    // Name of the engine behind the exact pages.
    property string engineLabel: ""
    // Keystroke-to-preview time of the last live update in ms, -1 if unknown.
    property int latency: -1
    property real zoom: 1.0
    property bool fitToWidth: true
    // The pane is in a window of its own.
    property bool detached: false
    readonly property bool hasDocument: pages.length > 2
    readonly property var view: viewLoader.item
    readonly property real effectiveZoom: view ? view.renderScale : zoom

    signal detachToggled()
    signal pageClicked(int page, real x, real y)
    // New pages are on screen.
    signal updated()
    // … and drawn.
    signal drawn()
    signal visiblePagesChanged(int first, int last)
    // See PdfView.locateAnchor.
    property var locateAnchor: null

    // Keeps the place in the document while the pane moves to another window.
    function holdPlace() {
        if (view)
            view.holdPlace()
    }

    function setZoom(z) {
        zoom = Math.min(4, Math.max(0.25, z))
        fitToWidth = false
    }

    // Shows a forward-search result; `quiet` only scrolls when needed and does not mark.
    function showRect(r, quiet) {
        if (!view)
            return
        if (quiet) {
            view.revealPoint(r.page, r.y)
        } else {
            view.scrollToPoint(r.page, r.y)
            view.mark(r.page, r.x, r.y, r.width, r.height)
        }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        Item {
            Layout.fillWidth: true
            implicitHeight: Theme.paneHeaderHeight

            RowLayout {
                anchors.fill: parent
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

                UiText {
                    Layout.leftMargin: Theme.space3
                    visible: root.view !== null && root.view.pageCount > 0
                    text: root.view ? qsTr("Page %1 of %2").arg(Math.max(1, root.view.currentPage + 1)).arg(root.view.pageCount) : ""
                    font.pixelSize: Theme.sizeCallout
                    font.features: { "tnum": 1 }
                    color: Theme.textSecondary
                }

                Item { Layout.fillWidth: true }

                Rectangle {
                    visible: root.live
                    implicitHeight: 24
                    implicitWidth: liveRow.implicitWidth + 2 * Theme.space3 - 2
                    HoverHandler { id: liveHover }
                    ToolTip.visible: liveHover.hovered
                    ToolTip.delay: 600
                    ToolTip.text: root.realtime
                        ? qsTr("Follows every keystroke. Line and page breaks may differ until the exact pages arrive.")
                        : qsTr("These pages are what a full build produces.")
                    radius: height / 2
                    color: Theme.accentSubtle
                    Row {
                        id: liveRow
                        anchors.centerIn: parent
                        spacing: Theme.space1 + 2
                        Rectangle {
                            id: liveDot
                            anchors.verticalCenter: parent.verticalCenter
                            width: 6
                            height: 6
                            radius: 3
                            color: Theme.accent
                            SequentialAnimation on opacity {
                                running: root.busy && !Theme.reduceMotion
                                loops: Animation.Infinite
                                onRunningChanged: if (!running) liveDot.opacity = 1
                                NumberAnimation { to: 0.25; duration: 450; easing.type: Easing.InOutQuad }
                                NumberAnimation { to: 1; duration: 450; easing.type: Easing.InOutQuad }
                            }
                        }
                        UiText {
                            text: {
                                const name = root.realtime ? qsTr("Real time · XeTeX")
                                           : root.engineLabel.length > 0 ? qsTr("Exact · %1").arg(root.engineLabel)
                                           : qsTr("Live")
                                return root.latency < 0 ? name
                                     : name + (root.latency < 1000 ? qsTr(" · %1 ms").arg(root.latency)
                                                                   : qsTr(" · %1 s").arg((root.latency / 1000).toFixed(1)))
                            }
                            font.pixelSize: Theme.sizeSubheadline
                            font.weight: Font.DemiBold
                            font.features: { "tnum": 1 }
                            color: Theme.accent
                        }
                    }
                }
                IconButton {
                    Layout.leftMargin: Theme.space1
                    iconName: root.detached ? "panel-right" : "open-window"
                    size: Theme.controlSmall + 2
                    toolTipText: root.detached ? qsTr("Back into the main window (Ctrl+Shift+P)")
                                               : qsTr("Open in a window of its own (Ctrl+Shift+P)")
                    onClicked: root.detachToggled()
                }
            }
        }

        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true

            Loader {
                id: viewLoader
                anchors.fill: parent
                active: root.hasDocument
                source: "PdfView.qml"
                onLoaded: {
                    item.pages = Qt.binding(() => root.pages)
                    item.updated.connect(root.updated)
                    item.drawn.connect(root.drawn)
                    item.locateAnchor = Qt.binding(() => root.locateAnchor)
                    const report = () => root.visiblePagesChanged(item.firstVisible, item.lastVisible)
                    item.firstVisibleChanged.connect(report)
                    item.lastVisibleChanged.connect(report)
                    item.zoom = Qt.binding(() => root.zoom)
                    item.fitToWidth = Qt.binding(() => root.fitToWidth)
                    item.pageClicked.connect(root.pageClicked)
                }
            }

            ScrollFade {
                visible: root.hasDocument
                anchors { left: parent.left; right: parent.right; top: parent.top }
            }
            ScrollFade {
                visible: root.hasDocument
                atBottom: true
                anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
            }

            EmptyState {
                visible: !root.hasDocument || viewLoader.status === Loader.Error
                anchors.centerIn: parent
                iconName: "file-text"
                title: viewLoader.status === Loader.Error ? qsTr("PDF viewer unavailable") : qsTr("No preview yet")
                message: viewLoader.status === Loader.Error
                    ? qsTr("The QtQuick.Pdf module is missing. On Debian/Ubuntu install qml6-module-qtquick-pdf.")
                    : qsTr("The PDF appears here after the first build.")
            }
        }
    }
}
