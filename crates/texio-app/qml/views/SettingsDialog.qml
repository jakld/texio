import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// Settings sheet: rows grouped on cards.
Popup {
    id: root

    required property var controller

    readonly property var engines: [
        { id: "pdflatex", label: "pdfLaTeX", program: "latexmk" },
        { id: "xelatex", label: "XeLaTeX", program: "latexmk" },
        { id: "lualatex", label: "LuaLaTeX", program: "latexmk" },
        { id: "tectonic", label: "Tectonic", program: "tectonic" }
    ]
    readonly property var schemes: ["system", "light", "dark"]

    function save() {
        controller.saveSettings()
    }

    modal: true
    focus: true
    anchors.centerIn: Overlay.overlay
    width: 520
    height: Math.min(implicitHeight, parent ? parent.height - 2 * Theme.space4 : implicitHeight)
    padding: 0
    closePolicy: Popup.CloseOnEscape | Popup.CloseOnPressOutside

    Overlay.modal: Rectangle { color: Theme.dark ? "#99000000" : "#59000000" }

    enter: Transition {
        NumberAnimation { property: "scale"; from: 0.97; to: 1; duration: Theme.durationNormal; easing.type: Easing.OutCubic }
    }

    background: Rectangle {
        radius: Theme.radiusSheet
        color: Theme.windowBackground
        Shadow { level: "floating" }
    }

    component Group: Rectangle {
        default property alias rows: column.data
        Layout.fillWidth: true
        implicitHeight: column.implicitHeight + 2 * column.y
        radius: Theme.radiusCard
        color: Theme.contentBackground
        Shadow {}
        Column {
            id: column
            y: Theme.space1 + 2
            width: parent.width
        }
    }

    component Row: Item {
        property string title
        property string detail: ""
        default property alias control: slot.data
        width: parent ? parent.width : 0
        implicitHeight: Math.max(44, labels.implicitHeight + 2 * Theme.space2)

        Column {
            id: labels
            anchors.left: parent.left
            anchors.leftMargin: Theme.space4
            anchors.right: slot.left
            anchors.rightMargin: Theme.space3
            anchors.verticalCenter: parent.verticalCenter
            spacing: 2
            UiText {
                width: parent.width
                text: title
                elide: Text.ElideRight
            }
            UiText {
                visible: detail.length > 0
                width: parent.width
                text: detail
                wrapMode: Text.WordWrap
                font.pixelSize: Theme.sizeSubheadline
                color: Theme.textSecondary
            }
        }
        Item {
            id: slot
            anchors.right: parent.right
            anchors.rightMargin: Theme.space4
            anchors.verticalCenter: parent.verticalCenter
            width: childrenRect.width
            height: childrenRect.height
        }
    }

    component SectionTitle: UiText {
        Layout.topMargin: Theme.space2
        Layout.leftMargin: Theme.space4
        font.pixelSize: Theme.sizeSubheadline
        font.weight: Font.DemiBold
        color: Theme.textSecondary
    }

    contentItem: ColumnLayout {
        spacing: Theme.space2

        RowLayout {
            Layout.fillWidth: true
            Layout.margins: Theme.space4
            Layout.leftMargin: Theme.space8
            Layout.bottomMargin: 0
            UiText {
                Layout.fillWidth: true
                text: qsTr("Settings")
                font.pixelSize: Theme.sizeTitle3
                font.weight: Font.DemiBold
            }
            IconButton {
                iconName: "x"
                size: Theme.controlSmall + 2
                toolTipText: qsTr("Close")
                onClicked: root.close()
            }
        }

        Flickable {
            id: scroller
            Layout.fillWidth: true
            Layout.fillHeight: true
            implicitHeight: content.implicitHeight + Theme.space4
            contentHeight: implicitHeight
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            interactive: contentHeight > height
            ScrollBar.vertical: ScrollBar {}

            ColumnLayout {
                id: content
                x: Theme.space4
                width: scroller.width - 2 * Theme.space4
                spacing: Theme.space2

                SectionTitle { text: qsTr("General") }
                Group {
                    Row {
                        title: qsTr("Appearance")
                        SegmentedControl {
                            width: 240
                            model: [{ text: qsTr("System") }, { text: qsTr("Light") }, { text: qsTr("Dark") }]
                            currentIndex: Math.max(0, root.schemes.indexOf(root.controller.colorScheme))
                            onActivated: index => {
                                root.controller.colorScheme = root.schemes[index]
                                root.save()
                            }
                        }
                    }
                    Row {
                        title: qsTr("Reduce motion")
                        detail: qsTr("Turn off animations.")
                        ToggleSwitch {
                            checked: root.controller.reduceMotion
                            onToggled: {
                                root.controller.reduceMotion = checked
                                root.save()
                            }
                        }
                    }
                    Row {
                        title: qsTr("Check for updates")
                        detail: qsTr("Ask GitHub once a day whether a new version is out.")
                        ToggleSwitch {
                            checked: root.controller.checkUpdates
                            onToggled: {
                                root.controller.checkUpdates = checked
                                root.save()
                            }
                        }
                    }
                    Row {
                        title: qsTr("Check the git remote")
                        detail: qsTr("Ask for new commits when a project is opened. Nothing is pulled.")
                        ToggleSwitch {
                            checked: root.controller.checkRemote
                            onToggled: {
                                root.controller.checkRemote = checked
                                root.save()
                            }
                        }
                    }
                }

                SectionTitle { text: qsTr("Editor") }
                Group {
                    Row {
                        title: qsTr("Font size")
                        Stepper {
                            from: 9
                            to: 28
                            value: root.controller.editorFontSize
                            suffix: "pt"
                            onModified: v => {
                                root.controller.editorFontSize = v
                                root.save()
                            }
                        }
                    }
                }

                SectionTitle { text: qsTr("Building") }
                Group {
                    Repeater {
                        model: root.engines
                        Row {
                            id: engineRow
                            required property var modelData
                            required property int index
                            readonly property bool available: root.controller.programAvailable(modelData.program)
                            title: modelData.label
                            detail: available ? (modelData.id === "tectonic" ? qsTr("Self-contained, downloads packages on demand")
                                                                             : qsTr("Uses latexmk and your TeX distribution"))
                                              : qsTr("%1 not found on PATH").arg(modelData.program)
                            opacity: available ? 1 : 0.55
                            TapHandler {
                                enabled: engineRow.available
                                onTapped: {
                                    root.controller.engine = engineRow.modelData.id
                                    root.save()
                                }
                            }
                            Icon {
                                glyph: "check"
                                color: Theme.accent
                                opacity: root.controller.engine === engineRow.modelData.id ? 1 : 0
                            }
                        }
                    }
                    Row {
                        title: qsTr("Live preview")
                        detail: qsTr("Rebuild the preview while you type, without saving.")
                        ToggleSwitch {
                            checked: root.controller.livePreview
                            onToggled: {
                                root.controller.livePreview = checked
                                root.save()
                            }
                        }
                    }
                    Row {
                        id: realtimeRow
                        readonly property bool available: root.controller.realtimeAvailable()
                        visible: Qt.platform.os !== "windows"
                        title: qsTr("Real-time typing")
                        detail: available ? qsTr("Show every keystroke at once, typeset by XeTeX.")
                                          : qsTr("texpresso-xetex or xdvipdfmx not found")
                        opacity: available ? 1 : 0.55
                        ToggleSwitch {
                            enabled: realtimeRow.available && root.controller.livePreview
                            checked: root.controller.realtime && realtimeRow.available
                            onToggled: {
                                root.controller.realtime = checked
                                root.save()
                            }
                        }
                    }
                    Row {
                        visible: realtimeRow.visible && realtimeRow.available && root.controller.realtime
                        title: qsTr("Exact pages after typing")
                        detail: qsTr("Replace real-time pages with those of the project's engine.")
                        ToggleSwitch {
                            checked: root.controller.exactPass
                            onToggled: {
                                root.controller.exactPass = checked
                                root.save()
                            }
                        }
                    }
                    Row {
                        visible: realtimeRow.visible && realtimeRow.available && root.controller.realtime && root.controller.exactPass
                        title: qsTr("Typing pause before exact pages")
                        Stepper {
                            from: 500
                            to: 5000
                            stepSize: 250
                            value: root.controller.exactDelayMs
                            suffix: "ms"
                            onModified: v => {
                                root.controller.exactDelayMs = v
                                root.save()
                            }
                        }
                    }
                    Row {
                        title: qsTr("Typing pause before update")
                        detail: realtimeRow.visible ? qsTr("Without the real-time engine.") : ""
                        Stepper {
                            from: 100
                            to: 2000
                            stepSize: 50
                            value: root.controller.liveDebounceMs
                            suffix: "ms"
                            onModified: v => {
                                root.controller.liveDebounceMs = v
                                root.save()
                            }
                        }
                    }
                }

                UiText {
                    Layout.fillWidth: true
                    Layout.topMargin: Theme.space2
                    horizontalAlignment: Text.AlignHCenter
                    text: "texio " + root.controller.appVersion + " · GPL-3.0"
                    font.pixelSize: Theme.sizeSubheadline
                    color: Theme.textTertiary
                }
            }
        }
    }
}
