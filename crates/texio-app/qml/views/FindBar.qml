import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// Find (and optionally replace) in the current editor.
Rectangle {
    id: root

    property var editor: null
    property bool replaceMode: false
    readonly property string term: findField.text
    property int matchCount: 0

    signal closed()

    function open(withReplace, initial) {
        replaceMode = withReplace
        visible = true
        if (initial && initial.length > 0 && initial.indexOf("\n") < 0)
            findField.text = initial
        findField.forceActiveFocus()
        findField.selectAll()
        updateCount()
    }

    function close() {
        visible = false
        closed()
    }

    function updateCount() {
        matchCount = editor ? editor.countMatches(term, caseToggle.checked) : 0
    }

    function next(backwards) {
        if (editor)
            editor.findNext(term, caseToggle.checked, backwards)
    }

    visible: false
    implicitHeight: column.implicitHeight + 2 * Theme.space2
    color: Theme.windowBackground

    onEditorChanged: updateCount()

    Connections {
        target: root.editor
        function onEdited() { countTimer.restart() }
    }
    Timer {
        id: countTimer
        interval: 250
        onTriggered: root.updateCount()
    }

    ColumnLayout {
        id: column
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: Theme.space3
        anchors.rightMargin: Theme.space2
        spacing: Theme.space2

        RowLayout {
            spacing: Theme.space1 + 2
            SearchField {
                id: findField
                Layout.fillWidth: true
                Layout.maximumWidth: 420
                placeholderText: qsTr("Find")
                onTextChanged: {
                    root.updateCount()
                    if (root.editor && text.length > 0) {
                        root.editor.textEdit.cursorPosition = root.editor.textEdit.selectionStart
                        root.next(false)
                    }
                }
                Keys.onReturnPressed: event => root.next(event.modifiers & Qt.ShiftModifier)
                Keys.onEnterPressed: event => root.next(event.modifiers & Qt.ShiftModifier)
                Keys.onEscapePressed: root.close()
            }
            TextToggle {
                id: caseToggle
                text: "Aa"
                toolTipText: qsTr("Match case")
                onToggled: root.updateCount()
            }
            UiText {
                Layout.preferredWidth: 90
                text: root.term.length === 0 ? "" : root.matchCount === 1 ? qsTr("1 match") : qsTr("%1 matches").arg(root.matchCount)
                font.pixelSize: Theme.sizeCallout
                color: root.matchCount === 0 && root.term.length > 0 ? Theme.error : Theme.textSecondary
            }
            IconButton {
                iconName: "chevron-up"
                size: Theme.controlSmall + 2
                toolTipText: qsTr("Previous match (Shift+Enter)")
                onClicked: root.next(true)
            }
            IconButton {
                iconName: "chevron-down"
                size: Theme.controlSmall + 2
                toolTipText: qsTr("Next match (Enter)")
                onClicked: root.next(false)
            }
            Item { Layout.fillWidth: true }
            IconButton {
                iconName: "x"
                size: Theme.controlSmall + 2
                toolTipText: qsTr("Close (Esc)")
                onClicked: root.close()
            }
        }

        RowLayout {
            visible: root.replaceMode
            spacing: Theme.space1 + 2
            SearchField {
                id: replaceField
                Layout.fillWidth: true
                Layout.maximumWidth: 420
                showIcon: false
                placeholderText: qsTr("Replace with")
                Keys.onReturnPressed: replaceButton.clicked()
                Keys.onEscapePressed: root.close()
            }
            PushButton {
                id: replaceButton
                text: qsTr("Replace")
                onClicked: {
                    if (root.editor)
                        root.editor.replaceCurrent(root.term, replaceField.text, caseToggle.checked)
                    root.updateCount()
                }
            }
            PushButton {
                text: qsTr("Replace All")
                onClicked: {
                    if (root.editor)
                        root.editor.replaceAll(root.term, replaceField.text, caseToggle.checked)
                    root.updateCount()
                }
            }
            Item { Layout.fillWidth: true }
        }
    }

    Hairline {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
    }
}
