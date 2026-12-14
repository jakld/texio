import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Dialogs
import QtQuick.Layouts
import texio
import texio.native

ApplicationWindow {
    id: window

    property bool sidebarVisible: true
    property bool previewVisible: true
    readonly property bool previewDetached: controller.previewDetached
    property bool bottomPanelVisible: true
    property bool forceQuit: false
    property string statusText: qsTr("Ready")
    // Live preview latency: last keystroke → new pages drawn.
    property real lastEditTime: 0
    property int previewLatency: -1
    property bool latencyRealtime: false
    // When the edit that is now being drawn was made.
    property real drawStart: 0
    // The cursor line last looked up in the preview, and which kind of pages it was in.
    property int anchorLine: -1
    property bool anchorRealtime: false
    // Exact builds follow the real-time pages after a longer pause, or not at all.
    readonly property bool exactFollows: controller.exactPass || !workspace.realtimeReady

    readonly property var engineLabels: ({
        "pdflatex": "pdfLaTeX", "xelatex": "XeLaTeX", "lualatex": "LuaLaTeX", "tectonic": "Tectonic"
    })
    readonly property var engineOrder: ["pdflatex", "xelatex", "lualatex", "tectonic"]
    readonly property string engineLabel: engineLabels[controller.engine] ?? controller.engine
    readonly property int currentId: workspace.currentId
    readonly property string currentPath: { workspace.revision; return workspace.tabPath(currentId) }

    width: 1360
    height: 860
    minimumWidth: 900
    minimumHeight: 560
    visible: true
    title: (workspace.rootName.length > 0 ? workspace.rootName + " — " : "") + "texio"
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

    Workspace {
        id: workspace
        onMessage: (text, error) => toast.show(text, error)
    }

    Binding { target: Theme; property: "scheme"; value: controller.colorScheme }
    Binding { target: Theme; property: "reduceMotion"; value: controller.reduceMotion }

    function configureRealtime() {
        workspace.configureRealtime(controller.livePreview && controller.realtime, !controller.exactPass)
    }

    Connections {
        target: controller
        function onLivePreviewChanged() { window.configureRealtime() }
        function onRealtimeChanged() { window.configureRealtime() }
        function onExactPassChanged() { window.configureRealtime() }
        function onCheckRemoteChanged() {
            workspace.dismissRemote()
            window.checkRemote()
        }
        function onCheckUpdatesChanged() {
            controller.refreshUpdate()
            window.checkForUpdate()
        }
    }

    // Asks GitHub for the latest release, at most once a day. Without a network nothing happens.
    function checkForUpdate() {
        const url = controller.updateUrl()
        if (url.length === 0)
            return
        const request = new XMLHttpRequest()
        request.onreadystatechange = () => {
            if (request.readyState === XMLHttpRequest.DONE && request.status > 0)
                controller.updateAnswered(request.status === 200 ? request.responseText : "")
        }
        request.open("GET", url)
        request.setRequestHeader("Accept", "application/vnd.github+json")
        request.setRequestHeader("Accept-Language", "en") // not the language of the system
        request.send()
    }
    // Are there new commits where the project comes from? Asked when it is opened.
    function checkRemote() {
        // (other self-tests and screenshots stay off the network)
        const scripted = controller.selfTest || controller.screenshotPath.length > 0
        if (controller.checkRemote && (!scripted || controller.selfTestSuite.startsWith("remote")))
            workspace.checkRemote()
    }
    Timer {
        id: remoteTimer
        interval: 500
        onTriggered: window.checkRemote()
    }
    // Not while the window is still being set up.
    Timer {
        running: true
        interval: 3000
        onTriggered: window.checkForUpdate()
    }

    Component.onCompleted: {
        styleToolTips()
        window.configureRealtime()
        const start = controller.startupPath
        if (start.length === 0)
            workspace.restoreLastFolder()
        else
            workspace.openPath(start)
    }

    // ── Actions ────────────────────────────────────────────────────────────────
    function saveDoc(id) {
        if (id <= 0)
            return false
        editorPane.flush(id)
        if (!workspace.hasPath(id)) {
            saveAsDialog.ask(id)
            return false
        }
        const ok = workspace.save(id)
        if (ok)
            statusText = qsTr("Saved %1").arg(workspace.tabTitle(id))
        return ok
    }

    function saveDocAs(id) {
        if (id <= 0)
            return
        editorPane.flush(id)
        saveAsDialog.ask(id)
    }

    function requestCloseTab(id) {
        if (id <= 0)
            return
        editorPane.flush(id)
        if (workspace.isDirty(id)) {
            unsavedDialog.docId = id
            unsavedDialog.text = qsTr("Do you want to save the changes to “%1”?").arg(workspace.tabTitle(id))
            unsavedDialog.open()
        } else {
            workspace.closeTab(id)
        }
    }

    // Saves open files and runs a full build (latexmk / tectonic) of the root document.
    function build() {
        editorPane.flushAll()
        workspace.saveAll()
        if (!showConflict())
            workspace.build(controller.engine)
    }

    // Other programs may have changed open files. What was typed has to be known before.
    function followDisk() {
        editorPane.flushAll()
        workspace.followDisk()
    }

    // A file could not be saved because another program changed it: shows the choice.
    function showConflict() {
        const id = workspace.firstConflict()
        if (id > 0)
            workspace.activate(id)
        return id > 0
    }

    function buildStateColor(state) {
        switch (state) {
        case "running": return Theme.accent
        case "warnings": return Theme.warning
        case "errors":
        case "failed": return Theme.error
        default: return Theme.success
        }
    }

    // Remembers where the cursor line is in the preview, so it can stay at the same height
    // when real-time and exact pages replace each other.
    function setAnchor(path, line) {
        const view = previewPane.view
        if (!view)
            return []
        const rects = JSON.parse(workspace.forwardSearch(path, line))
        view.anchor = rects.length > 0 ? { page: rects[0].page, y: rects[0].y } : null
        window.anchorLine = line
        window.anchorRealtime = workspace.realtimeShown
        return rects
    }

    // The PDF view is about to replace the pages: where is the anchor in the new ones?
    function locateAnchor() {
        if (window.anchorRealtime === workspace.realtimeShown)
            return null
        const rects = JSON.parse(workspace.forwardSearch(window.currentPath, window.anchorLine))
        return rects.length > 0 ? { page: rects[0].page, y: rects[0].y } : null
    }

    function previewUpdated() {
        if (!workspace.realtimeShown && !workspace.liveBuild)
            return
        if (window.lastEditTime > 0) {
            window.drawStart = window.lastEditTime
            window.lastEditTime = 0
        }
        // Keep the part being edited in view.
        if (editorPane.currentEditor)
            followTimer.restart()
    }

    function previewDrawn() {
        if (window.drawStart > 0) {
            window.previewLatency = Date.now() - window.drawStart
            window.latencyRealtime = workspace.realtimeShown
            window.drawStart = 0
        }
    }

    // Forward search: show `line` of `path` in the PDF.
    function syncToPdf(path, line, quiet) {
        if (path.length === 0 || !previewPane.hasDocument)
            return false
        const rects = JSON.parse(workspace.forwardSearch(path, line))
        if (rects.length === 0) {
            if (!quiet)
                toast.show(qsTr("No position in the PDF for this line yet. Build first."), false)
            return false
        }
        if (!window.previewVisible)
            window.previewVisible = true
        if (window.previewDetached && !quiet)
            previewWindow.raise()
        previewPane.showRect(rects[0], quiet)
        return true
    }

    // Inverse search: open the source of a point in the PDF.
    function syncFromPdf(page, x, y) {
        const json = workspace.inverseSearch(page, x, y)
        if (json.length === 0) {
            toast.show(qsTr("No source location found here."), false)
            return
        }
        const loc = JSON.parse(json)
        window.openPathAt(loc.path, loc.line)
        if (window.previewDetached) {
            window.raise()
            window.requestActivate()
        }
    }

    // ── Preview in a window of its own ─────────────────────────────────────────
    function setPreviewDetached(on) {
        if (on === controller.previewDetached)
            return
        previewPane.holdPlace()
        window.previewVisible = true
        if (on)
            previewWindow.place()
        controller.previewDetached = on
        controller.saveSettings()
    }

    ApplicationWindow {
        id: previewWindow

        property bool placed: false
        property bool quitting: false

        // On the other screen if there is one. (Under Wayland the desktop decides.)
        function place() {
            if (placed)
                return
            placed = true
            const here = window.screen
            const other = Qt.application.screens.find(s => s.virtualX !== here.virtualX || s.virtualY !== here.virtualY)
            const target = other ?? here
            height = Math.min(1000, Math.round(target.desktopAvailableHeight * 0.85))
            if (other) {
                x = other.virtualX + Math.round((other.width - width) / 2)
                y = other.virtualY + Math.round((other.height - height) / 2)
            }
        }

        transientParent: null // it does not stay above the main window or go away with it
        visible: window.previewDetached && window.previewVisible && !quitting
        width: 800
        height: 900
        minimumWidth: 420
        minimumHeight: 320
        title: (workspace.rootName.length > 0 ? workspace.rootName + " — " : "") + qsTr("Preview")
        color: Theme.windowBackground
        font: window.font
        palette: window.palette
        // closing it puts the preview back
        onClosing: close => {
            if (!quitting)
                window.setPreviewDetached(false)
        }

        Component.onCompleted: if (window.previewDetached) place()
    }

    function openPathAt(path, line) {
        const id = workspace.openFile(path)
        if (id > 0)
            editorPane.goTo(id, line)
    }

    function cycleTab(step) {
        const ids = Object.keys(editorPane.editors).map(Number).sort((a, b) => editorPane.indexOfDoc(a) - editorPane.indexOfDoc(b))
        if (ids.length < 2)
            return
        const i = ids.indexOf(currentId)
        workspace.activate(ids[(i + step + ids.length) % ids.length])
    }

    onClosing: close => {
        editorPane.flushAll()
        if (!forceQuit && workspace.hasUnsaved()) {
            close.accepted = false
            unsavedDialog.docId = -1
            unsavedDialog.text = qsTr("Some documents have unsaved changes. Save them before quitting?")
            unsavedDialog.open()
            return
        }
        // texio ends with its last window; the setting stays, so next time there are two again
        previewWindow.quitting = true
    }

    // ── Dialogs ────────────────────────────────────────────────────────────────
    FolderDialog {
        id: folderDialog
        title: qsTr("Open Folder")
        currentFolder: workspace.rootUrl
        onAccepted: workspace.openFolder(selectedFolder.toString())
    }

    FileDialog {
        id: openFileDialog
        title: qsTr("Open File")
        currentFolder: workspace.rootUrl
        nameFilters: [qsTr("TeX files (*.tex *.sty *.cls *.bib *.bbx *.cbx *.ltx *.dtx)"), qsTr("All files (*)")]
        onAccepted: workspace.openFile(selectedFile.toString())
    }

    FileDialog {
        id: saveAsDialog
        property int docId: 0
        title: qsTr("Save As")
        fileMode: FileDialog.SaveFile
        currentFolder: workspace.rootUrl
        // Other systems add it after they asked whether to replace a file; see onAccepted.
        defaultSuffix: Qt.platform.os === "windows" ? "tex" : ""
        nameFilters: [qsTr("LaTeX (*.tex)"), qsTr("BibTeX (*.bib)"), qsTr("All files (*)")]
        function ask(id) {
            docId = id
            const suggestion = workspace.saveSuggestion(id)
            if (suggestion.length > 0)
                selectedFile = suggestion
            open()
        }
        function save(path) {
            if (workspace.saveAs(docId, path))
                window.statusText = qsTr("Saved %1").arg(workspace.tabTitle(docId))
        }
        onAccepted: {
            const chosen = selectedFile.toString()
            const target = workspace.saveTarget(chosen)
            if (!workspace.replacesUnasked(chosen)) {
                save(target)
                return
            }
            replaceDialog.target = target
            replaceDialog.text = qsTr("%1 already exists. Replace it?").arg(workspace.displayPath(target))
            replaceDialog.open()
        }
    }

    MessageDialog {
        id: replaceDialog
        property string target: ""
        title: qsTr("Replace file")
        informativeText: qsTr("Its contents will be overwritten.")
        buttons: MessageDialog.Yes | MessageDialog.No
        onButtonClicked: (button, role) => {
            if (button === MessageDialog.Yes)
                saveAsDialog.save(target)
        }
    }

    MessageDialog {
        id: unsavedDialog
        // docId > 0: closing that tab; -1: quitting
        property int docId: 0
        title: qsTr("Unsaved changes")
        informativeText: qsTr("Your changes will be lost if you don't save them.")
        buttons: MessageDialog.Save | MessageDialog.Discard | MessageDialog.Cancel
        onButtonClicked: (button, role) => {
            if (button === MessageDialog.Save) {
                if (docId > 0) {
                    if (window.saveDoc(docId))
                        workspace.closeTab(docId)
                    else
                        window.showConflict()
                } else if (workspace.saveAll() && !workspace.hasUnsaved()) {
                    window.forceQuit = true
                    window.close()
                } else if (!window.showConflict()) {
                    toast.show(qsTr("Some documents could not be saved (untitled files need “Save As”)."), true)
                }
            } else if (button === MessageDialog.Discard) {
                if (docId > 0) {
                    workspace.closeTab(docId)
                } else {
                    window.forceQuit = true
                    window.close()
                }
            }
        }
    }

    Component {
        id: splitHandle
        // The gap between two panes; a short grip shows up below the pointer.
        Item {
            id: gap
            readonly property bool horizontal: width > height
            implicitWidth: Theme.paneGap
            implicitHeight: Theme.paneGap
            Rectangle {
                anchors.centerIn: parent
                width: gap.horizontal ? 40 : 4
                height: gap.horizontal ? 4 : 40
                radius: 2
                color: gap.SplitHandle.pressed ? Theme.accent : Theme.textTertiary
                opacity: gap.SplitHandle.pressed || gap.SplitHandle.hovered ? 1 : 0
                Behavior on opacity { NumberAnimation { duration: Theme.durationFast } }
            }
        }
    }

    // Dev aid: TEXIO_SCREENSHOT=path renders the window, saves it and quits
    // (with TEXIO_SELFTEST: after the self-test, showing its final state).
    function saveScreenshot(exitCode) {
        if (!grabber.grab(window, controller.screenshotPath))
            console.warn("texio: could not save screenshot to " + controller.screenshotPath)
        Qt.exit(exitCode)
    }

    WindowGrabber { id: grabber }

    Timer {
        running: controller.screenshotPath.length > 0 && !controller.selfTest
        interval: 1500
        onTriggered: window.saveScreenshot(0)
    }

    Loader {
        active: controller.selfTest
        source: "SelfTest.qml"
        onLoaded: item.run()
    }

    // All tool tips share one popup; give it the look of the other floating surfaces.
    Component {
        id: toolTipBackground
        Rectangle {
            radius: Theme.radiusItem
            color: Theme.elevatedBackground
            Shadow { level: "small" }
        }
    }
    Component {
        id: toolTipLabel
        UiText {
            text: rootLayout.ToolTip.toolTip.text
            font.pixelSize: Theme.sizeCallout
            wrapMode: Text.WordWrap
        }
    }
    function styleToolTips() {
        const tip = rootLayout.ToolTip.toolTip
        tip.padding = Theme.space2
        tip.leftPadding = tip.rightPadding = Theme.space3
        const background = toolTipBackground.createObject(window.contentItem)
        const label = toolTipLabel.createObject(window.contentItem)
        // the tool tip only takes in items that are not placed anywhere yet
        background.parent = label.parent = null
        tip.background = background
        tip.contentItem = label
    }

    // ── Layout ─────────────────────────────────────────────────────────────────
    ColumnLayout {
        id: rootLayout
        anchors.fill: parent
        spacing: 0

        Toolbar {
            Layout.fillWidth: true
            projectTitle: workspace.rootName.length > 0 ? workspace.rootName : "texio"
            documentTitle: window.currentPath.length > 0 ? workspace.displayPath(window.currentPath)
                         : (window.currentId > 0 ? workspace.tabTitle(window.currentId) : qsTr("No document"))
            engineLabel: window.engineLabel
            live: controller.livePreview
            sidebarVisible: window.sidebarVisible
            previewVisible: window.previewVisible
            bottomPanelVisible: window.bottomPanelVisible
            onToggleSidebar: window.sidebarVisible = !window.sidebarVisible
            onTogglePreview: window.previewVisible = !window.previewVisible
            onToggleBottomPanel: window.bottomPanelVisible = !window.bottomPanelVisible
            onLiveToggled: on => {
                controller.livePreview = on
                controller.saveSettings()
                if (on)
                    liveTimer.restart()
            }
            engine: controller.engine
            engines: window.engineOrder.map(id => ({
                id: id,
                label: window.engineLabels[id],
                available: controller.programAvailable(id === "tectonic" ? "tectonic" : "latexmk")
            }))
            onEngineChosen: engine => {
                controller.engine = engine
                controller.saveSettings()
                if (controller.livePreview)
                    liveTimer.restart()
            }
            onSettingsRequested: settingsDialog.open()
            building: workspace.building
            onBuildRequested: window.build()
            onCancelRequested: workspace.cancelBuild()
            onSearchSubmitted: text => editorPane.openFind(false, text)
        }

        SplitView {
            id: mainSplit
            Layout.fillWidth: true
            Layout.leftMargin: Theme.paneGap
            Layout.rightMargin: Theme.paneGap
            Layout.fillHeight: true
            orientation: Qt.Horizontal
            handle: splitHandle

            Sidebar {
                visible: window.sidebarVisible
                workspace: workspace
                currentPath: window.currentPath
                SplitView.preferredWidth: 250
                SplitView.minimumWidth: 200
                SplitView.maximumWidth: 380
                onOpenFileRequested: path => workspace.openFile(path)
                onOutlineActivated: (path, line) => window.openPathAt(path, line)
                onOpenFolderRequested: folderDialog.open()
                onNewFileRequested: workspace.newFile()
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
                        workspace: workspace
                        SplitView.fillWidth: true
                        SplitView.minimumWidth: 320
                        fontSize: controller.editorFontSize
                        onCloseRequested: id => window.requestCloseTab(id)
                        onOpenFolderRequested: folderDialog.open()
                        onNewFileRequested: workspace.newFile()
                        onSyncRequested: (docId, line) => window.syncToPdf(workspace.tabPath(docId), line, false)
                        onConflictResolved: (docId, useDisk) => {
                            editorPane.flush(docId)
                            workspace.resolveConflict(docId, useDisk)
                        }
                        onEdited: {
                            outlineTimer.restart()
                            window.lastEditTime = Date.now()
                            const line = editorPane.currentEditor ? editorPane.currentEditor.cursorLine : -1
                            if (line > 0 && workspace.realtimeReady
                                && (!workspace.realtimeShown || line !== window.anchorLine)) {
                                window.setAnchor(window.currentPath, line)
                                if (!workspace.realtimeShown)
                                    workspace.expectEdit(window.currentPath, line)
                            }
                            if (controller.livePreview)
                                liveTimer.restart()
                        }
                    }
                    // Where the preview is, unless it has a window of its own.
                    Item {
                        id: previewDock
                        visible: window.previewVisible && !window.previewDetached
                        SplitView.preferredWidth: Math.round(mainSplit.width * 0.42)
                        SplitView.minimumWidth: 280

                        PreviewPane {
                            id: previewPane
                            parent: window.previewDetached ? previewWindow.contentItem : previewDock
                            anchors.fill: parent
                            anchors.margins: window.previewDetached ? Theme.paneGap : 0
                            anchors.topMargin: 0
                            detached: window.previewDetached
                            onDetachToggled: window.setPreviewDetached(!window.previewDetached)
                            live: controller.livePreview
                            busy: workspace.building || workspace.previewing
                            latency: window.latencyRealtime === workspace.realtimeShown ? window.previewLatency : -1
                            pages: workspace.pagesJson
                            realtime: workspace.realtimeShown
                            engineLabel: window.engineLabel
                            locateAnchor: () => window.locateAnchor()
                            onUpdated: window.previewUpdated()
                            onDrawn: window.previewDrawn()
                            onVisiblePagesChanged: (first, last) => workspace.setVisiblePages(first, last)
                            onPageClicked: (page, x, y) => window.syncFromPdf(page, x, y)
                        }
                    }
                }

                BottomPanel {
                    id: bottomPanel
                    visible: window.bottomPanelVisible
                    diagnosticsJson: workspace.diagnosticsJson
                    log: workspace.buildLog
                    onProblemActivated: (path, line) => window.openPathAt(path, Math.max(1, line))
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
            statusColor: window.buildStateColor(workspace.buildState)
            availableUpdate: controller.availableUpdate
            remoteNews: workspace.remoteNews
            onRemoteDismissed: workspace.dismissRemote()
            onUpdateOpened: Qt.openUrlExternally(controller.releasePage())
            onUpdateDismissed: controller.dismissUpdate()
        }
    }

    SettingsDialog {
        id: settingsDialog
        controller: controller
    }

    Toast {
        id: toast
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Theme.statusBarHeight + Theme.space4
    }

    Connections {
        target: workspace
        function onTextReplaced(id) { if (controller.livePreview) liveTimer.restart() }
        // a commit, checkout or pull, also of files that are not open
        function onHeadMoved() { if (controller.livePreview) liveTimer.restart() }
        function onBuildSummaryChanged() {
            if (workspace.buildSummary.length > 0)
                window.statusText = workspace.buildSummary
        }
        function onRootPathChanged() {
            remoteTimer.restart()
            // Without a PDF that the live preview can build on, set the document once in the
            // background, so the first edit is fast (checked after openFolder() has looked for
            // an existing PDF).
            Qt.callLater(() => {
                if (controller.livePreview && !workspace.previewReady)
                    liveTimer.restart()
            })
        }
        function onBuildStateChanged() {
            // Surface problems after a failed full build, like other LaTeX editors do.
            if (!workspace.liveBuild && (workspace.buildState === "errors" || workspace.buildState === "failed")) {
                window.bottomPanelVisible = true
                bottomPanel.currentIndex = workspace.errorCount > 0 || workspace.buildLog.length === 0 ? 0 : 1
            }
        }
    }

    Timer {
        id: followTimer
        interval: 50
        onTriggered: {
            if (!editorPane.currentEditor)
                return
            const rects = window.setAnchor(window.currentPath, editorPane.currentEditor.cursorLine)
            if (rects.length > 0)
                previewPane.showRect(rects[0], true)
        }
    }

    Timer {
        id: liveTimer
        interval: Math.max(0, workspace.realtimeReady ? controller.exactDelayMs : controller.liveDebounceMs)
        onTriggered: {
            if (!controller.livePreview || !window.exactFollows)
                return
            editorPane.flushAll()
            workspace.liveUpdate(controller.engine)
        }
    }

    // Contents lists and page references follow once nobody has typed for a while.
    Timer {
        id: settleTimer
        interval: 4000
        running: workspace.previewStale && controller.livePreview && window.exactFollows && !workspace.building
                 && !workspace.previewing && !liveTimer.running
        onTriggered: workspace.settle(controller.engine)
    }

    // Commits, checkouts and pulls happen elsewhere, in a terminal for example.
    Timer {
        interval: 2000
        repeat: true
        running: workspace.rootPath.length > 0 || workspace.currentId > 0
        onTriggered: {
            window.followDisk()
            workspace.pollGit()
        }
    }
    onActiveChanged: {
        if (active) {
            window.followDisk()
            workspace.refreshGit()
        }
    }

    Timer {
        id: outlineTimer
        interval: 600
        onTriggered: {
            editorPane.flushAll()
            workspace.refreshOutline()
        }
    }

    // ── Shortcuts ──────────────────────────────────────────────────────────────
    Shortcut { sequence: "Ctrl+O"; onActivated: openFileDialog.open() }
    Shortcut { sequence: "Ctrl+Shift+O"; onActivated: folderDialog.open() }
    Shortcut { sequence: "Ctrl+N"; onActivated: workspace.newFile() }
    Shortcut { sequence: "Ctrl+S"; onActivated: window.saveDoc(window.currentId) }
    Shortcut { sequence: "Ctrl+Shift+S"; onActivated: window.saveDocAs(window.currentId) }
    Shortcut { sequence: "Ctrl+W"; onActivated: window.requestCloseTab(window.currentId) }
    Shortcut { sequence: "Ctrl+F"; onActivated: editorPane.openFind(false) }
    Shortcut { sequence: "Ctrl+H"; onActivated: editorPane.openFind(true) }
    Shortcut { sequence: "Ctrl+Tab"; onActivated: window.cycleTab(1) }
    Shortcut { sequence: "Ctrl+Shift+Tab"; onActivated: window.cycleTab(-1) }
    // (these work in the window of the preview too)
    Shortcut { sequence: "Ctrl+B"; context: Qt.ApplicationShortcut; onActivated: window.build() }
    Shortcut {
        sequence: "Ctrl+Shift+P"
        context: Qt.ApplicationShortcut
        onActivated: window.setPreviewDetached(!window.previewDetached)
    }
    Shortcut { sequences: ["Ctrl+,", StandardKey.Preferences]; onActivated: settingsDialog.open() }
    Shortcut { sequence: "Ctrl+Shift+B"; enabled: workspace.building; onActivated: workspace.cancelBuild() }
    Shortcut { sequence: "Ctrl+Alt+S"; onActivated: window.sidebarVisible = !window.sidebarVisible }
    Shortcut { sequence: "Ctrl+J"; onActivated: window.bottomPanelVisible = !window.bottomPanelVisible }
    Shortcut { sequence: "Ctrl+Alt+P"; context: Qt.ApplicationShortcut; onActivated: window.previewVisible = !window.previewVisible }
    Shortcut {
        sequence: "Ctrl+Alt+J"
        enabled: editorPane.currentEditor !== null
        onActivated: window.syncToPdf(window.currentPath, editorPane.currentEditor.cursorLine, false)
    }
}
