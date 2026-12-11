import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// Source-list sidebar: project files, document outline and (later) symbols.
Rectangle {
    id: root

    required property var workspace
    property string currentPath: ""

    signal openFileRequested(string path)
    signal outlineActivated(string path, int line)
    signal openFolderRequested()
    signal newFileRequested()

    color: Theme.sidebarBackground

    readonly property var treeItems: JSON.parse(workspace.treeJson)
    readonly property var outlineItems: JSON.parse(workspace.outlineJson)
    readonly property int outlineMinLevel: outlineItems.reduce((m, e) => Math.min(m, e.level), 99)

    component SectionHeader: RowLayout {
        property alias text: label.text
        default property alias actions: actionRow.data
        Layout.fillWidth: true
        Layout.leftMargin: Theme.space4
        Layout.rightMargin: Theme.space2
        Layout.topMargin: Theme.space1
        Layout.bottomMargin: Theme.space1
        implicitHeight: Theme.controlRegular
        UiText {
            id: label
            Layout.fillWidth: true
            font.pixelSize: Theme.sizeSubheadline
            font.weight: Font.DemiBold
            color: Theme.textTertiary
        }
        Row {
            id: actionRow
            spacing: 0
        }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.rightMargin: Theme.hairline
        spacing: 0

        SegmentedControl {
            id: tabs
            Layout.fillWidth: true
            Layout.margins: Theme.space3
            Layout.bottomMargin: Theme.space1
            iconOnly: true
            model: [
                { icon: "folder", text: qsTr("Files") },
                { icon: "list-tree", text: qsTr("Structure") },
                { icon: "sigma", text: qsTr("Symbols") }
            ]
        }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: tabs.currentIndex

            // ── Files ──────────────────────────────────────────────────────────
            ColumnLayout {
                spacing: 0

                SectionHeader {
                    visible: root.workspace.rootPath.length > 0
                    text: root.workspace.rootName
                    IconButton {
                        iconName: "plus"
                        size: Theme.controlSmall + 2
                        toolTipText: qsTr("New file")
                        onClicked: root.newFileRequested()
                    }
                    IconButton {
                        iconName: "refresh"
                        size: Theme.controlSmall + 2
                        toolTipText: qsTr("Refresh")
                        onClicked: root.workspace.refreshTree()
                    }
                    IconButton {
                        iconName: "folder"
                        size: Theme.controlSmall + 2
                        toolTipText: qsTr("Open another folder")
                        onClicked: root.openFolderRequested()
                    }
                }

                ListView {
                    id: fileList
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: root.workspace.rootPath.length > 0
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    model: root.treeItems
                    ScrollBar.vertical: ScrollBar {}

                    delegate: SidebarItem {
                        required property var modelData
                        width: fileList.width
                        text: modelData.name
                        iconName: modelData.dir ? "folder" : "file-text"
                        depth: modelData.depth
                        expandable: modelData.dir
                        expanded: modelData.expanded
                        selected: !modelData.dir && modelData.path === root.currentPath
                        emphasized: modelData.path === root.workspace.mainFile
                        detail: modelData.path === root.workspace.mainFile ? qsTr("main") : ""
                        onClicked: modelData.dir ? root.workspace.toggleFolder(modelData.path)
                                                 : root.openFileRequested(modelData.path)
                        onContextMenuRequested: (x, y) => {
                            if (modelData.dir || !modelData.name.endsWith(".tex"))
                                return
                            fileMenu.path = modelData.path
                            fileMenu.popup()
                        }
                    }
                }

                Item {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: root.workspace.rootPath.length === 0
                    Column {
                        anchors.centerIn: parent
                        spacing: Theme.space3
                        EmptyState {
                            anchors.horizontalCenter: parent.horizontalCenter
                            width: 200
                            iconName: "folder"
                            title: qsTr("No folder open")
                        }
                        PushButton {
                            anchors.horizontalCenter: parent.horizontalCenter
                            text: qsTr("Open Folder…")
                            onClicked: root.openFolderRequested()
                        }
                    }
                }
            }

            // ── Structure ──────────────────────────────────────────────────────
            ColumnLayout {
                spacing: 0
                SectionHeader {
                    text: qsTr("Outline")
                    visible: root.outlineItems.length > 0
                }
                ListView {
                    id: outlineList
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: root.outlineItems.length > 0
                    clip: true
                    boundsBehavior: Flickable.StopAtBounds
                    model: root.outlineItems
                    ScrollBar.vertical: ScrollBar {}
                    delegate: SidebarItem {
                        required property var modelData
                        width: outlineList.width
                        text: modelData.title
                        depth: modelData.level - root.outlineMinLevel
                        emphasized: modelData.level - root.outlineMinLevel === 0
                        detail: String(modelData.line)
                        onClicked: root.outlineActivated(modelData.path, modelData.line)
                    }
                }
                Item {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    visible: root.outlineItems.length === 0
                    EmptyState {
                        anchors.centerIn: parent
                        iconName: "list-tree"
                        title: qsTr("No sections")
                        message: qsTr("Sections, chapters and parts of the main document show up here.")
                    }
                }
            }

            // ── Symbols ────────────────────────────────────────────────────────
            Item {
                EmptyState {
                    anchors.centerIn: parent
                    iconName: "sigma"
                    title: qsTr("Symbols")
                    message: qsTr("The math symbol palette arrives in a later version.")
                }
            }
        }
    }

    ContextMenu {
        id: fileMenu
        property string path: ""
        MenuItem {
            text: qsTr("Use as Main File")
            onTriggered: root.workspace.useAsMainFile(fileMenu.path)
        }
        MenuItem {
            text: qsTr("Open")
            onTriggered: root.openFileRequested(fileMenu.path)
        }
    }

    Hairline {
        vertical: true
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.right: parent.right
    }
}
