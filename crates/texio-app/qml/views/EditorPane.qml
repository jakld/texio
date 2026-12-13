import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// Tab strip on the window; below it a card with the find bar and one EditorView per document.
Item {
    id: root

    required property var workspace
    property int fontSize: 13

    property var editors: ({})
    property var currentEditor: null
    readonly property int cursorLine: currentEditor ? currentEditor.cursorLine : 1
    readonly property int cursorColumn: currentEditor ? currentEditor.cursorColumn : 1

    signal closeRequested(int docId)
    signal openFolderRequested()
    signal newFileRequested()
    signal edited(int docId)
    signal syncRequested(int docId, int line)
    signal conflictResolved(int docId, bool useDisk)

    function updateCurrentEditor() {
        currentEditor = editors[workspace.currentId] ?? null
        if (currentEditor)
            currentEditor.focusEditor()
    }

    function indexOfDoc(id) {
        for (let i = 0; i < tabsModel.count; i++)
            if (tabsModel.get(i).docId === id)
                return i
        return -1
    }

    function editorFor(id) {
        return editors[id] ?? null
    }

    function flush(id) {
        const e = editors[id]
        if (e)
            e.flush()
    }

    function flushAll() {
        for (const id in editors)
            editors[id].flush()
    }

    function openFind(withReplace, initial) {
        const sel = currentEditor ? currentEditor.textEdit.selectedText : ""
        findBar.open(withReplace, initial !== undefined ? initial : sel)
    }

    function goTo(id, line) {
        workspace.activate(id)
        Qt.callLater(() => { const e = editors[id]; if (e) e.goToLine(line, 1) })
    }

    ListModel { id: tabsModel }

    Connections {
        target: root.workspace
        function onTabOpened(id) { tabsModel.append({ docId: id }) }
        function onTabClosed(id) {
            const i = root.indexOfDoc(id)
            if (i >= 0)
                tabsModel.remove(i)
            if (tabsModel.count === 0)
                findBar.visible = false
        }
        function onCurrentIdChanged() { root.updateCurrentEditor() }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // ── Tab strip ──────────────────────────────────────────────────────────
        Item {
            Layout.fillWidth: true
            implicitHeight: Theme.paneHeaderHeight
            visible: tabsModel.count > 0

            ListView {
                id: tabStrip
                anchors.fill: parent
                // room for the shadow of the first tab, which starts flush with the card
                anchors.leftMargin: -Theme.space2
                leftMargin: Theme.space2
                rightMargin: Theme.space2
                orientation: ListView.Horizontal
                spacing: Theme.space1
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: tabsModel

                delegate: Item {
                    id: tab
                    required property int docId
                    readonly property bool current: docId === root.workspace.currentId
                    readonly property bool dirty: { root.workspace.revision; return root.workspace.isDirty(docId) }
                    readonly property string title: { root.workspace.revision; return root.workspace.tabTitle(docId) }

                    readonly property string gitState: {
                        root.workspace.gitRevision
                        root.workspace.revision
                        return root.workspace.gitState(docId)
                    }

                    width: Math.min(220, tabRow.implicitWidth + Theme.space4 + Theme.space2)
                    height: tabStrip.height

                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width
                        height: Theme.controlRegular
                        radius: height / 2
                        color: tab.current ? Theme.thumbBackground : tabArea.containsMouse ? Theme.fillHover : "transparent"
                        Shadow { level: "small"; visible: tab.current }
                    }

                    MouseArea {
                        id: tabArea
                        anchors.fill: parent
                        hoverEnabled: true
                        acceptedButtons: Qt.LeftButton | Qt.MiddleButton
                        onClicked: mouse => {
                            if (mouse.button === Qt.MiddleButton)
                                root.closeRequested(tab.docId)
                            else
                                root.workspace.activate(tab.docId)
                        }
                    }

                    Row {
                        id: tabRow
                        anchors.verticalCenter: parent.verticalCenter
                        x: Theme.space4
                        spacing: Theme.space1 + 2
                        UiText {
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.min(implicitWidth, 170)
                            text: tab.title
                            font.pixelSize: Theme.sizeCallout
                            font.weight: tab.current ? Font.Medium : Font.Normal
                            color: Theme.gitColor(tab.gitState, tab.current ? Theme.textPrimary : Theme.textSecondary)
                        }
                        Item {
                            anchors.verticalCenter: parent.verticalCenter
                            width: 16
                            height: 16
                            Rectangle { // unsaved indicator
                                anchors.centerIn: parent
                                visible: tab.dirty && !closeArea.containsMouse
                                width: 7
                                height: 7
                                radius: 3.5
                                color: Theme.textSecondary
                            }
                            Rectangle {
                                anchors.fill: parent
                                radius: height / 2
                                visible: closeArea.containsMouse
                                color: Theme.fillPressed
                            }
                            Icon {
                                anchors.centerIn: parent
                                visible: closeArea.containsMouse || (!tab.dirty && (tab.current || tabArea.containsMouse))
                                glyph: "x"
                                size: 12
                                color: Theme.textSecondary
                            }
                            MouseArea {
                                id: closeArea
                                anchors.fill: parent
                                hoverEnabled: true
                                onClicked: root.closeRequested(tab.docId)
                            }
                        }
                    }
                }
            }
        }
        // ── Card ───────────────────────────────────────────────────────────────
        Rectangle {
            Layout.fillWidth: true
            Layout.fillHeight: true
            radius: Theme.radiusCard
            color: Theme.contentBackground

            Shadow {}

            ColumnLayout {
                anchors.fill: parent
                // keeps text and the current line clear of the rounded corners
                anchors.margins: Theme.space1 + 2
                spacing: Theme.space1

                FindBar {
                    id: findBar
                    Layout.fillWidth: true
                    editor: root.currentEditor
                    onClosed: if (root.currentEditor) root.currentEditor.focusEditor()
                }

                ConflictBar {
                    readonly property int docId: root.workspace.currentId
                    Layout.fillWidth: true
                    visible: { root.workspace.revision; return root.workspace.hasConflict(docId) }
                    fileName: { root.workspace.revision; return root.workspace.tabTitle(docId) }
                    onDiskChosen: root.conflictResolved(docId, true)
                    onMineChosen: root.conflictResolved(docId, false)
                }

                // ── Editors ────────────────────────────────────────────────────────────
                StackLayout {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: tabsModel.count > 0
                    currentIndex: { root.workspace.currentId; tabsModel.count; return root.indexOfDoc(root.workspace.currentId) }

                    Repeater {
                        model: tabsModel
                        delegate: EditorView {
                            id: view
                            workspace: root.workspace
                            fontSize: root.fontSize
                            onEdited: root.edited(docId)
                            onSyncRequested: line => root.syncRequested(docId, line)
                            Component.onCompleted: {
                                root.editors[docId] = view
                                if (docId === root.workspace.currentId)
                                    root.updateCurrentEditor()
                            }
                            Component.onDestruction: {
                                delete root.editors[docId]
                                if (root.currentEditor === view)
                                    root.currentEditor = null
                            }
                        }
                    }
                }

                // ── Welcome ────────────────────────────────────────────────────────────
                Item {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: tabsModel.count === 0

                    Column {
                        anchors.centerIn: parent
                        spacing: Theme.space5

                        Image {
                            anchors.horizontalCenter: parent.horizontalCenter
                            source: "qrc:/texio/logo/texio-icon-light.svg"
                            sourceSize: Qt.size(96, 96)
                        }
                        EmptyState {
                            anchors.horizontalCenter: parent.horizontalCenter
                            title: root.workspace.rootPath.length > 0 ? qsTr("No document open") : qsTr("Welcome to texio")
                            message: root.workspace.rootPath.length > 0
                                ? qsTr("Pick a file in the sidebar or create a new one.")
                                : qsTr("Open a folder with your LaTeX project to get started.")
                        }
                        Row {
                            anchors.horizontalCenter: parent.horizontalCenter
                            spacing: Theme.space2
                            PushButton {
                                prominent: root.workspace.rootPath.length === 0
                                iconName: "folder"
                                text: qsTr("Open Folder…")
                                onClicked: root.openFolderRequested()
                            }
                            PushButton {
                                iconName: "plus"
                                text: qsTr("New File")
                                onClicked: root.newFileRequested()
                            }
                        }
                    }
                }
            }
        }
    }
}
