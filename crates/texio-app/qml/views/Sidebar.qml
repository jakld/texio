import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// Source-list sidebar: files, document structure and symbols.
Rectangle {
    id: root

    color: Theme.sidebarBackground

    component SectionHeader: UiText {
        Layout.fillWidth: true
        Layout.leftMargin: Theme.space4
        Layout.topMargin: Theme.space3
        Layout.bottomMargin: Theme.space1
        font.pixelSize: Theme.sizeSubheadline
        font.weight: Font.DemiBold
        color: Theme.textTertiary
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.rightMargin: Theme.hairline
        spacing: 0

        SegmentedControl {
            id: tabs
            Layout.fillWidth: true
            Layout.margins: Theme.space3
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

            // Files (placeholder content until projects can be opened in M1)
            ColumnLayout {
                spacing: 0
                SectionHeader { text: qsTr("Project") }
                Repeater {
                    model: [
                        { name: "main.tex", icon: "file-text", depth: 0 },
                        { name: "chapters", icon: "folder", depth: 0 },
                        { name: "introduction.tex", icon: "file-text", depth: 1 },
                        { name: "method.tex", icon: "file-text", depth: 1 },
                        { name: "references.bib", icon: "file-text", depth: 0 }
                    ]
                    delegate: SidebarItem {
                        required property var modelData
                        required property int index
                        Layout.fillWidth: true
                        text: modelData.name
                        iconName: modelData.icon
                        depth: modelData.depth
                        selected: index === 0
                    }
                }
                Item { Layout.fillHeight: true }
            }

            // Structure
            ColumnLayout {
                spacing: 0
                SectionHeader { text: qsTr("Outline") }
                Repeater {
                    model: [
                        { title: "Introduction", depth: 0, line: "12" },
                        { title: "Motivation", depth: 1, line: "18" },
                        { title: "Method", depth: 0, line: "40" },
                        { title: "Results", depth: 0, line: "77" }
                    ]
                    delegate: SidebarItem {
                        required property var modelData
                        Layout.fillWidth: true
                        text: modelData.title
                        detail: modelData.line
                        depth: modelData.depth
                    }
                }
                Item { Layout.fillHeight: true }
            }

            // Symbols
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

    Hairline {
        vertical: true
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.right: parent.right
    }
}
