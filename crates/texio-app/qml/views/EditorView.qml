import QtQuick
import QtQuick.Controls.Basic
import texio
import texio.native

// One editor per open tab: plain-text TextEdit with LaTeX highlighting, a virtualized
// line-number gutter and a few editing helpers. Keeps its own undo history and cursor.
Item {
    id: root

    required property int docId
    required property var workspace
    property int fontSize: 13

    readonly property alias textEdit: editor
    readonly property real lineHeight: editor.lineCount > 0 ? editor.contentHeight / editor.lineCount : metrics.height
    readonly property int cursorLine: Math.max(1, Math.round((editor.cursorRectangle.y - editor.topPadding) / lineHeight) + 1)
    readonly property int cursorColumn: editor.cursorPosition - editor.text.lastIndexOf("\n", editor.cursorPosition - 1)
    property bool loaded: false

    signal edited()

    // ── Sync with the Rust document (debounced; flush() before saving or building) ──
    function flush() {
        if (loaded && syncTimer.running) {
            syncTimer.stop()
            workspace.setText(docId, editor.text)
        }
    }

    function reloadFromWorkspace() {
        loaded = false
        editor.text = workspace.text(docId)
        loaded = true
    }

    Timer {
        id: syncTimer
        interval: 120
        onTriggered: root.workspace.setText(root.docId, editor.text)
    }

    Component.onCompleted: {
        editor.text = workspace.text(docId)
        editor.cursorPosition = 0
        loaded = true
    }

    // ── Navigation ─────────────────────────────────────────────────────────────
    function lineStart(pos) {
        return editor.positionAt(0, editor.positionToRectangle(pos).y + 1)
    }

    function lineEnd(pos) {
        const r = editor.positionToRectangle(pos)
        return editor.positionAt(editor.width + 100000, r.y + 1)
    }

    function positionOfLine(line) {
        const y = editor.topPadding + (Math.max(1, line) - 1) * lineHeight + lineHeight / 2
        return editor.positionAt(0, y)
    }

    function goToLine(line, column) {
        const start = positionOfLine(line)
        editor.cursorPosition = Math.min(start + Math.max(0, (column || 1) - 1), lineEnd(start))
        const y = editor.cursorRectangle.y
        if (y < flick.contentY || y > flick.contentY + flick.height - lineHeight)
            flick.contentY = Math.max(0, Math.min(y - flick.height / 3, flick.contentHeight - flick.height))
        editor.forceActiveFocus()
    }

    function focusEditor() {
        editor.forceActiveFocus()
    }

    // ── Find & replace ─────────────────────────────────────────────────────────
    function _norm(s, caseSensitive) {
        return caseSensitive ? s : s.toLowerCase()
    }

    function findNext(term, caseSensitive, backwards) {
        if (!term)
            return false
        const hay = _norm(editor.text, caseSensitive)
        const needle = _norm(term, caseSensitive)
        let idx
        if (!backwards) {
            idx = hay.indexOf(needle, editor.selectionEnd)
            if (idx < 0)
                idx = hay.indexOf(needle)
        } else {
            idx = editor.selectionStart > 0 ? hay.lastIndexOf(needle, editor.selectionStart - 1) : -1
            if (idx < 0)
                idx = hay.lastIndexOf(needle)
        }
        if (idx < 0)
            return false
        editor.select(idx, idx + term.length)
        const y = editor.positionToRectangle(idx).y
        if (y < flick.contentY || y > flick.contentY + flick.height - lineHeight)
            flick.contentY = Math.max(0, Math.min(y - flick.height / 3, flick.contentHeight - flick.height))
        return true
    }

    function countMatches(term, caseSensitive) {
        if (!term)
            return 0
        const hay = _norm(editor.text, caseSensitive)
        const needle = _norm(term, caseSensitive)
        let n = 0
        let i = hay.indexOf(needle)
        while (i >= 0) {
            n++
            i = hay.indexOf(needle, i + needle.length)
        }
        return n
    }

    function replaceCurrent(term, replacement, caseSensitive) {
        if (_norm(editor.selectedText, caseSensitive) === _norm(term, caseSensitive) && term.length > 0) {
            const start = editor.selectionStart
            editor.remove(start, editor.selectionEnd)
            editor.insert(start, replacement)
            editor.cursorPosition = start + replacement.length
        }
        return findNext(term, caseSensitive, false)
    }

    function replaceAll(term, replacement, caseSensitive) {
        if (!term)
            return 0
        const hay = _norm(editor.text, caseSensitive)
        const needle = _norm(term, caseSensitive)
        const hits = []
        let i = hay.indexOf(needle)
        while (i >= 0) {
            hits.push(i)
            i = hay.indexOf(needle, i + needle.length)
        }
        for (let k = hits.length - 1; k >= 0; k--) {
            editor.remove(hits[k], hits[k] + term.length)
            editor.insert(hits[k], replacement)
        }
        return hits.length
    }

    // ── Editing helpers ────────────────────────────────────────────────────────
    function newline() {
        if (editor.selectedText.length > 0)
            editor.remove(editor.selectionStart, editor.selectionEnd)
        const pos = editor.cursorPosition
        const before = editor.getText(lineStart(pos), pos)
        const indent = before.match(/^[ \t]*/)[0]
        const env = before.match(/\\begin\{([^}]+)\}(\[[^\]]*\])?(\{[^}]*\})*\s*$/)
        if (env) {
            const after = editor.getText(pos, Math.min(editor.length, pos + 400))
            const closing = "\\end{" + env[1] + "}"
            const alreadyClosed = after.replace(/^\s*/, "").startsWith(closing)
            if (!alreadyClosed) {
                editor.insert(pos, "\n" + indent + "  \n" + indent + closing)
                editor.cursorPosition = pos + 1 + indent.length + 2
                return
            }
            editor.insert(pos, "\n" + indent + "  ")
            return
        }
        editor.insert(pos, "\n" + indent)
    }

    // Applies fn(lines) to the lines touched by the selection (or the cursor line).
    function _editLines(fn) {
        const start = lineStart(editor.selectionStart)
        const end = lineEnd(editor.selectionEnd > editor.selectionStart ? editor.selectionEnd - 1 : editor.selectionEnd)
        const block = editor.getText(start, end)
        const result = fn(block.split("\n")).join("\n")
        if (result === block)
            return
        editor.remove(start, end)
        editor.insert(start, result)
        editor.select(start, start + result.length)
    }

    function indent(forward) {
        if (forward && editor.selectedText.length === 0) {
            editor.insert(editor.cursorPosition, "  ")
            return
        }
        _editLines(lines => lines.map(l => forward ? (l.length ? "  " + l : l) : l.replace(/^( {1,2}|\t)/, "")))
    }

    function toggleComment() {
        const hadSelection = editor.selectedText.length > 0
        const cursor = editor.cursorPosition
        let delta = 0
        _editLines(lines => {
            const content = lines.filter(l => l.trim().length > 0)
            const commented = content.length > 0 && content.every(l => /^\s*%/.test(l))
            return lines.map(l => {
                if (!l.trim().length)
                    return l
                if (commented) {
                    const out = l.replace(/^(\s*)% ?/, "$1")
                    delta = out.length - l.length
                    return out
                }
                const ind = l.match(/^\s*/)[0]
                delta = 2
                return ind + "% " + l.slice(ind.length)
            })
        })
        if (!hadSelection)
            editor.cursorPosition = Math.max(0, cursor + delta)
    }

    FontMetrics {
        id: metrics
        font: editor.font
    }

    // ── Gutter ─────────────────────────────────────────────────────────────────
    ListView {
        id: gutter
        anchors.left: parent.left
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: Math.max(44, digits.implicitWidth + 2 * Theme.space3)
        model: editor.lineCount
        interactive: false
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        contentY: flick.contentY - editor.topPadding
        delegate: Text {
            required property int index
            width: gutter.width - Theme.space2
            height: root.lineHeight
            horizontalAlignment: Text.AlignRight
            verticalAlignment: Text.AlignVCenter
            text: index + 1
            font.family: Theme.fontMono
            font.pixelSize: root.fontSize - 1
            color: index + 1 === root.cursorLine ? Theme.textSecondary : Theme.editorGutterText
        }
    }
    Text {
        id: digits
        visible: false
        text: String(editor.lineCount) + "0"
        font.family: Theme.fontMono
        font.pixelSize: root.fontSize - 1
    }

    // ── Text ───────────────────────────────────────────────────────────────────
    Flickable {
        id: flick
        anchors.left: gutter.right
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        clip: true
        contentWidth: Math.max(width, editor.implicitWidth)
        contentHeight: Math.max(height, editor.implicitHeight)
        boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }
        ScrollBar.horizontal: ScrollBar { policy: ScrollBar.AsNeeded }

        function ensureVisible(r) {
            if (contentY >= r.y)
                contentY = r.y
            else if (contentY + height <= r.y + r.height)
                contentY = r.y + r.height - height
            if (contentX >= r.x)
                contentX = Math.max(0, r.x - 40)
            else if (contentX + width <= r.x + r.width)
                contentX = r.x + r.width - width + 40
        }

        Rectangle {
            x: 0
            y: editor.cursorRectangle.y
            width: flick.contentWidth
            height: root.lineHeight
            color: Theme.editorCurrentLine
            visible: editor.activeFocus && editor.selectedText.length === 0
        }

        TextEdit {
            id: editor
            width: Math.max(implicitWidth, flick.width)
            topPadding: Theme.space2
            bottomPadding: Math.max(Theme.space8, flick.height / 2)
            leftPadding: Theme.space2
            rightPadding: Theme.space6
            selectByMouse: true
            persistentSelection: true
            wrapMode: TextEdit.NoWrap
            textFormat: TextEdit.PlainText
            tabStopDistance: metrics.averageCharacterWidth * 2
            font.family: Theme.fontMono
            font.pixelSize: root.fontSize
            color: Theme.textPrimary
            selectionColor: Theme.editorSelection
            selectedTextColor: Theme.textPrimary

            onCursorRectangleChanged: flick.ensureVisible(cursorRectangle)
            onTextChanged: {
                if (root.loaded) {
                    syncTimer.restart()
                    root.edited()
                }
            }

            Keys.onPressed: event => {
                const ctrl = event.modifiers & Qt.ControlModifier
                if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
                        && !(event.modifiers & (Qt.ShiftModifier | Qt.ControlModifier))) {
                    root.newline()
                    event.accepted = true
                } else if (event.key === Qt.Key_Tab && !ctrl) {
                    root.indent(true)
                    event.accepted = true
                } else if (event.key === Qt.Key_Backtab && !ctrl) {
                    root.indent(false)
                    event.accepted = true
                } else if (ctrl && (event.key === Qt.Key_Slash || event.key === Qt.Key_NumberSign)) {
                    root.toggleComment()
                    event.accepted = true
                } else if (event.text === "{" && !ctrl) {
                    const sel = editor.selectedText
                    const start = editor.selectionStart
                    if (sel.length > 0)
                        editor.remove(start, editor.selectionEnd)
                    editor.insert(start, "{" + sel + "}")
                    if (sel.length > 0)
                        editor.select(start + 1, start + 1 + sel.length)
                    else
                        editor.cursorPosition = start + 1
                    event.accepted = true
                } else if (event.text === "}" && !ctrl && editor.selectedText.length === 0
                           && editor.getText(editor.cursorPosition, editor.cursorPosition + 1) === "}") {
                    editor.cursorPosition += 1
                    event.accepted = true
                }
            }

            LatexHighlighter {
                document: editor.textDocument
                colors: ({
                    comment: Theme.syntaxComment,
                    command: Theme.syntaxCommand,
                    keyword: Theme.syntaxKeyword,
                    environment: Theme.syntaxEnvironment,
                    math: Theme.syntaxMath,
                    brace: Theme.syntaxBrace,
                    verbatim: Theme.textSecondary,
                    heading: Theme.textPrimary
                })
            }
        }
    }
}
