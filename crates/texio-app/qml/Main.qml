import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

ApplicationWindow {
    id: window

    property bool sidebarVisible: true
    property bool previewVisible: true
    property bool bottomPanelVisible: true
    property string statusText: qsTr("Ready")

    readonly property var engineLabels: ({
        "pdflatex": "pdfLaTeX", "xelatex": "XeLaTeX", "lualatex": "LuaLaTeX", "tectonic": "Tectonic"
    })
    readonly property var engineOrder: ["pdflatex", "xelatex", "lualatex", "tectonic"]
    readonly property string engineLabel: engineLabels[controller.engine] ?? controller.engine

    width: 1360
    height: 860
    minimumWidth: 900
    minimumHeight: 560
    visible: true
    title: "texio"
    color: Theme.windowBackground
    font.family: Theme.fontUi
    font.pixelSize: Theme.sizeBody

    // Colors for the few stock Basic controls we still use (scroll bars, tool tips).
    palette.mid: Theme.dark ? "#4A4A50" : "#C4C4CA"
    palette.dark: Theme.dark ? "#5A5A62" : "#A8A8B0"
    palette.toolTipBase: Theme.elevatedBackground
    palette.toolTipText: Theme.textPrimary
    palette.text: Theme.textPrimary
    palette.windowText: Theme.textPrimary

    AppController {
        id: controller
    }

    Binding { target: Theme; property: "scheme"; value: controller.colorScheme }
    Binding { target: Theme; property: "reduceMotion"; value: controller.reduceMotion }

    Timer {
        running: controller.screenshotPath.length > 0
        interval: 1200
        onTriggered: {
            const started = rootLayout.grabToImage(result => {
                result.saveToFile(controller.screenshotPath)
                Qt.quit()
            })
            if (!started)
                Qt.quit()
        }
    }

    function cycleEngine() {
        const i = engineOrder.indexOf(controller.engine)
        controller.engine = engineOrder[(i + 1) % engineOrder.length]
        controller.saveSettings()
    }

    Component {
        id: splitHandle
        Rectangle {
            id: handleLine
            readonly property bool horizontal: width > height
            implicitWidth: Theme.hairline
            implicitHeight: Theme.hairline
            color: SplitHandle.pressed || SplitHandle.hovered ? Theme.accent : Theme.separator
            // widen the grab area without widening the visible line
            containmentMask: Item {
                x: handleLine.horizontal ? 0 : -3
                y: handleLine.horizontal ? -3 : 0
                width: handleLine.horizontal ? handleLine.width : 7
                height: handleLine.horizontal ? 7 : handleLine.height
            }
        }
    }

    ColumnLayout {
        id: rootLayout
        anchors.fill: parent
        spacing: 0

        Toolbar {
            Layout.fillWidth: true
            projectTitle: qsTr("Untitled project")
            documentTitle: "main.tex"
            engineLabel: window.engineLabel
            live: controller.livePreview
            sidebarVisible: window.sidebarVisible
            previewVisible: window.previewVisible
            bottomPanelVisible: window.bottomPanelVisible
            onToggleSidebar: window.sidebarVisible = !window.sidebarVisible
            onTogglePreview: window.previewVisible = !window.previewVisible
            onToggleBottomPanel: window.bottomPanelVisible = !window.bottomPanelVisible
            onLiveToggled: on => { controller.livePreview = on; controller.saveSettings() }
            onEngineRequested: window.cycleEngine()
            onBuildRequested: window.statusText = qsTr("Building is not implemented yet (milestone M2)")
        }

        SplitView {
            id: mainSplit
            Layout.fillWidth: true
            Layout.fillHeight: true
            orientation: Qt.Horizontal
            handle: splitHandle

            Sidebar {
                visible: window.sidebarVisible
                SplitView.preferredWidth: 240
                SplitView.minimumWidth: 200
                SplitView.maximumWidth: 360
            }

            SplitView {
                SplitView.fillWidth: true
                orientation: Qt.Vertical
                handle: splitHandle

                SplitView {
                    SplitView.fillHeight: true
                    orientation: Qt.Horizontal
                    handle: splitHandle

                    EditorPane {
                        id: editorPane
                        SplitView.fillWidth: true
                        SplitView.minimumWidth: 320
                        fontSize: controller.editorFontSize
                    }
                    PreviewPane {
                        visible: window.previewVisible
                        live: controller.livePreview
                        SplitView.preferredWidth: Math.round(mainSplit.width * 0.42)
                        SplitView.minimumWidth: 280
                    }
                }

                BottomPanel {
                    visible: window.bottomPanelVisible
                    SplitView.preferredHeight: 180
                    SplitView.minimumHeight: 110
                    onCloseRequested: window.bottomPanelVisible = false
                }
            }
        }

        StatusBar {
            Layout.fillWidth: true
            line: editorPane.cursorLine
            column: editorPane.cursorColumn
            engineLabel: window.engineLabel
            statusText: window.statusText
        }
    }

    Shortcut { sequence: "Ctrl+B"; onActivated: window.statusText = qsTr("Building is not implemented yet (milestone M2)") }
    Shortcut { sequence: "Ctrl+Alt+S"; onActivated: window.sidebarVisible = !window.sidebarVisible }
    Shortcut { sequence: "Ctrl+J"; onActivated: window.bottomPanelVisible = !window.bottomPanelVisible }
    Shortcut { sequence: "Ctrl+Alt+P"; onActivated: window.previewVisible = !window.previewVisible }
}
