import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Layouts
import texio

// Editor area: tab strip and a plain-text editor with a line-number gutter.
// The real editor (highlighting, documents from texio-core) follows in milestone M1.
Rectangle {
    id: root

    property int fontSize: 13
    readonly property int cursorLine: editor.text.substring(0, editor.cursorPosition).split("\n").length
    readonly property int cursorColumn: editor.cursorPosition - editor.text.lastIndexOf("\n", editor.cursorPosition - 1)

    color: Theme.contentBackground

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Tab strip
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: 34
            color: Theme.windowBackground

            Row {
                anchors.left: parent.left
                anchors.leftMargin: Theme.space2
                anchors.bottom: parent.bottom
                height: parent.height - Theme.space1
                spacing: 2

                Rectangle {
                    width: tabLabel.implicitWidth + 2 * Theme.space3 + 20
                    height: parent.height
                    color: Theme.contentBackground
                    radius: Theme.radiusControl
                    // square off the bottom corners so the tab joins the editor surface
                    Rectangle {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.bottom: parent.bottom
                        height: parent.radius
                        color: parent.color
                    }
                    Rectangle {
                        anchors.left: parent.left
                        anchors.right: parent.right
                        anchors.top: parent.top
                        anchors.leftMargin: Theme.space2
                        anchors.rightMargin: Theme.space2
                        height: 2
                        radius: 1
                        color: Theme.accent
                    }
                    Row {
                        anchors.centerIn: parent
                        spacing: Theme.space2
                        UiText {
                            id: tabLabel
                            anchors.verticalCenter: parent.verticalCenter
                            text: "main.tex"
                            font.pixelSize: Theme.sizeCallout
                            font.weight: Font.Medium
                        }
                        Icon {
                            anchors.verticalCenter: parent.verticalCenter
                            glyph: "x"
                            size: 12
                            color: Theme.textTertiary
                        }
                    }
                }
            }
        }
        Hairline { Layout.fillWidth: true }

        Flickable {
            id: flick
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            contentWidth: Math.max(width, gutter.width + editor.implicitWidth)
            contentHeight: Math.max(height, editor.implicitHeight)
            boundsBehavior: Flickable.StopAtBounds
            ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
            ScrollBar.horizontal: ScrollBar { policy: ScrollBar.AsNeeded }

            function ensureVisible(r) {
                if (contentY >= r.y)
                    contentY = r.y
                else if (contentY + height <= r.y + r.height)
                    contentY = r.y + r.height - height
            }

            // current line
            Rectangle {
                x: 0
                y: editor.cursorRectangle.y + editor.y
                width: flick.contentWidth
                height: editor.cursorRectangle.height
                color: Theme.editorCurrentLine
                visible: editor.activeFocus && editor.selectedText.length === 0
            }

            Column {
                id: gutter
                width: Math.max(44, digits.implicitWidth + 2 * Theme.space3)
                y: editor.topPadding
                Repeater {
                    model: editor.lineCount
                    Text {
                        required property int index
                        width: gutter.width - Theme.space2
                        height: editor.lineCount > 0 ? (editor.contentHeight / editor.lineCount) : 0
                        horizontalAlignment: Text.AlignRight
                        verticalAlignment: Text.AlignVCenter
                        text: index + 1
                        font.family: Theme.fontMono
                        font.pixelSize: root.fontSize - 1
                        color: index + 1 === root.cursorLine ? Theme.textSecondary : Theme.editorGutterText
                    }
                }
            }
            FontMetrics {
                id: metrics
                font: editor.font
            }
            Text {
                id: digits
                visible: false
                text: String(editor.lineCount) + "0"
                font.family: Theme.fontMono
                font.pixelSize: root.fontSize - 1
            }

            TextEdit {
                id: editor
                x: gutter.width
                width: Math.max(implicitWidth, flick.width - gutter.width)
                topPadding: Theme.space2
                bottomPadding: Theme.space8
                leftPadding: Theme.space2
                rightPadding: Theme.space6
                focus: true
                selectByMouse: true
                persistentSelection: true
                wrapMode: TextEdit.NoWrap
                textFormat: TextEdit.PlainText
                tabStopDistance: metrics.averageCharacterWidth * 4
                font.family: Theme.fontMono
                font.pixelSize: root.fontSize
                color: Theme.textPrimary
                selectionColor: Theme.editorSelection
                selectedTextColor: Theme.textPrimary
                onCursorRectangleChanged: flick.ensureVisible(Qt.rect(cursorRectangle.x, cursorRectangle.y + y,
                                                                       cursorRectangle.width, cursorRectangle.height))
                text: "\\documentclass[11pt,a4paper]{article}\n"
                    + "\\usepackage[ngerman]{babel}\n"
                    + "\\usepackage{amsmath, amssymb}\n"
                    + "\\usepackage{graphicx}\n"
                    + "\n"
                    + "\\title{Willkommen bei texio}\n"
                    + "\\author{}\n"
                    + "\n"
                    + "\\begin{document}\n"
                    + "\\maketitle\n"
                    + "\n"
                    + "\\section{Einleitung}\n"
                    + "texio ist ein moderner \\LaTeX-Editor mit Live-Vorschau.\n"
                    + "% Kommentare werden später gedimmt dargestellt.\n"
                    + "\n"
                    + "\\section{Mathematik}\n"
                    + "Die Eulersche Identität lautet $e^{i\\pi} + 1 = 0$.\n"
                    + "\\begin{equation}\n"
                    + "  \\int_{-\\infty}^{\\infty} e^{-x^2}\\,dx = \\sqrt{\\pi}\n"
                    + "\\end{equation}\n"
                    + "\n"
                    + "\\end{document}\n"
            }
        }
    }
}
