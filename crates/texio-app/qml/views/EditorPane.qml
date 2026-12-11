import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// Tab strip, find bar and one EditorView per open document.
Rectangle {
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

    color: Theme.contentBackground

    ListModel { id: tabsModel }

    Connections {
        target: root.workspace
        function onTabOpened(id) { tabsModel.append({ docId: id }) }
        function onTabClosed(id) {
            const i = root.indexOfDoc(id)
            if (i >= 0)
                tabsModel.remove(i)
        }
        function onCurrentIdChanged() { root.updateCurrentEditor() }
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // ── Tab strip ──────────────────────────────────────────────────────────
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 34
            color: Theme.windowBackground
            visible: tabsModel.count > 0

            ListView {
                id: tabStrip
                anchors.fill: parent
                anchors.leftMargin: Theme.space2
                anchors.topMargin: Theme.space1
                orientation: ListView.Horizontal
                spacing: 2
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                model: tabsModel

                delegate: Rectangle {
                    id: tab
                    required property int docId
                    readonly property bool current: docId === root.workspace.currentId
                    readonly property bool dirty: { root.workspace.revision; return root.workspace.isDirty(docId) }
                    readonly property string title: { root.workspace.revision; return root.workspace.tabTitle(docId) }

                    width: Math.min(220, tabRow.implicitWidth + 2 * Theme.space3)
                    height: tabStrip.height
                    radius: Theme.radiusControl
                    color: current ? Theme.contentBackground : tabArea.containsMouse ? Theme.fillHover : "transparent"

                    Rectangle { // square bottom corners so the active tab joins the editor
                        visible: tab.current
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        height: parent.radius
                        color: parent.color
                    }
                    Rectangle {
                        visible: tab.current
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.leftMargin: Theme.space2
                        anchors.rightMargin: Theme.space2
                        height: 2
                        radius: 1
                        color: Theme.accent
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
                        anchors.centerIn: parent
                        spacing: Theme.space2
                        UiText {
                            anchors.verticalCenter: parent.verticalCenter
                            width: Math.min(implicitWidth, 170)
                            text: tab.title
                            font.pixelSize: Theme.sizeCallout
                            font.weight: tab.current ? Font.Medium : Font.Normal
                            color: tab.current ? Theme.textPrimary : Theme.textSecondary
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
                                radius: 4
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
        Hairline {
            Layout.fillWidth: true
            visible: tabsModel.count > 0
        }

        FindBar {
            id: findBar
            Layout.fillWidth: true
            editor: root.currentEditor
            onClosed: if (root.currentEditor) root.currentEditor.focusEditor()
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
