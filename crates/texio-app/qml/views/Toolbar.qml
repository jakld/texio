import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// Toolbar below the native title bar: navigation on the left, document actions on the right.
Rectangle {
    id: root

    property string projectTitle: ""
    property string documentTitle: ""
    property string engineLabel: ""
    property bool live: true
    property bool sidebarVisible: true
    property bool previewVisible: true
    property bool bottomPanelVisible: true

    signal toggleSidebar()
    signal togglePreview()
    signal toggleBottomPanel()
    signal liveToggled(bool on)
    property bool building: false

    signal buildRequested()
    signal cancelRequested()
    signal engineChosen(string engine)
    signal settingsRequested()

    // [{ id, label, available }]
    property var engines: []
    property string engine: ""
    signal searchSubmitted(string text)

    implicitHeight: Theme.toolbarHeight
    color: Theme.windowBackground

    RowLayout {
        anchors.fill: parent
        anchors.leftMargin: Theme.space3
        anchors.rightMargin: Theme.space3
        spacing: Theme.space2

        IconButton {
            iconName: "sidebar-left"
            checked: root.sidebarVisible
            toolTipText: qsTr("Show or hide the sidebar")
            onClicked: root.toggleSidebar()
        }

        Column {
            Layout.leftMargin: Theme.space2
            Layout.alignment: Qt.AlignVCenter
            spacing: 0
            UiText {
                text: root.projectTitle
                font.pixelSize: Theme.sizeHeadline
                font.weight: Font.DemiBold
            }
            UiText {
                text: root.documentTitle
                font.pixelSize: Theme.sizeSubheadline
                color: Theme.textSecondary
            }
        }

        Item { Layout.fillWidth: true }

        PushButton {
            id: engineButton
            text: root.engineLabel
            showsMenuIndicator: true
            onClicked: engineMenu.popup(engineButton, 0, engineButton.height + Theme.space1)
            ToolTip.visible: hovered
            ToolTip.text: qsTr("TeX engine")
            ToolTip.delay: 700
        }

        ToggleSwitch {
            Layout.leftMargin: Theme.space2
            text: qsTr("Live")
            checked: root.live
            onToggled: root.liveToggled(checked)
            ToolTip.visible: hovered
            ToolTip.text: qsTr("Update the preview while you type")
            ToolTip.delay: 700
        }

        PushButton {
            Layout.leftMargin: Theme.space2
            prominent: true
            iconName: root.building ? "x" : "play"
            text: root.building ? qsTr("Stop") : qsTr("Build")
            onClicked: root.building ? root.cancelRequested() : root.buildRequested()
            ToolTip.visible: hovered
            ToolTip.text: root.building ? qsTr("Stop the build (Ctrl+Shift+B)") : qsTr("Save and build (Ctrl+B)")
            ToolTip.delay: 700
        }

        Hairline {
            vertical: true
            Layout.preferredHeight: 20
            Layout.leftMargin: Theme.space2
            Layout.rightMargin: Theme.space2
        }

        IconButton {
            iconName: "panel-bottom"
            checked: root.bottomPanelVisible
            toolTipText: qsTr("Show or hide problems and log")
            onClicked: root.toggleBottomPanel()
        }
        IconButton {
            iconName: "sliders"
            toolTipText: qsTr("Settings (Ctrl+,)")
            onClicked: root.settingsRequested()
        }
        IconButton {
            iconName: "panel-right"
            checked: root.previewVisible
            toolTipText: qsTr("Show or hide the preview")
            onClicked: root.togglePreview()
        }

        SearchField {
            id: search
            Layout.leftMargin: Theme.space2
            Layout.preferredWidth: 200
            placeholderText: qsTr("Find in document")
            onAccepted: {
                root.searchSubmitted(text)
                text = ""
            }
        }
    }

    Hairline {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
    }

    ContextMenu {
        id: engineMenu
    }
    Instantiator {
        model: root.engines
        delegate: Action {
            required property var modelData
            text: modelData.available ? modelData.label : qsTr("%1 (not installed)").arg(modelData.label)
            checkable: true
            checked: modelData.id === root.engine
            enabled: modelData.available
            onTriggered: root.engineChosen(modelData.id)
        }
        onObjectAdded: (index, object) => engineMenu.insertAction(index, object)
        onObjectRemoved: (index, object) => engineMenu.removeAction(object)
    }
}
