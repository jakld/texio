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
    readonly property alias gutterItem: gutter
    readonly property real lineHeight: editor.lineCount > 0 ? editor.contentHeight / editor.lineCount : metrics.height
    readonly property int cursorLine: Math.max(1, Math.round((editor.cursorRectangle.y - editor.topPadding) / lineHeight) + 1)
    readonly property int cursorColumn: editor.cursorPosition - editor.text.lastIndexOf("\n", editor.cursorPosition - 1)
    property bool loaded: false

    signal edited()
    // Another program wrote the file, and its text was taken over.
    signal replaced()
    // Ctrl+click: show this source line in the PDF.
    signal syncRequested(int line)

    // ── Completion ─────────────────────────────────────────────────────────────
    property var completionItems: []
    property int completionStart: -1
    property int completionIndex: 0
    readonly property bool completing: completionItems.length > 0

    function closeCompletion() {
        completionItems = []
        completionStart = -1
    }

    // Asks the workspace what fits the text before the cursor; `manual` also opens the list
    // for an empty prefix (Ctrl+Space).
    function updateCompletion(manual) {
        if (!editor.activeFocus || editor.selectedText.length > 0) {
            closeCompletion()
            return
        }
        const pos = editor.cursorPosition
        const start = lineStart(pos)
        const before = editor.getText(start, pos)
        const json = workspace.complete(before)
        if (json.length === 0) {
            closeCompletion()
            return
        }
        const result = JSON.parse(json)
        // Plain "\" opens the command list only on request or after a letter.
        if (!manual && !completing && before.endsWith("\\")) {
            closeCompletion()
            return
        }
        completionStart = start + result.start
        completionItems = result.items
        completionIndex = 0
    }

    function lineOfPosition(pos) {
        return editor.getText(0, pos).split("\n").length
    }

    function acceptCompletion(index) {
        const item = completionItems[index]
        if (!item)
            return
        const start = completionStart
        const isBegin = item.kind === "environment"
            && editor.getText(Math.max(0, start - 7), start) === "\\begin{"
        let end = editor.cursorPosition
        // The closing brace from auto-pairing is already there.
        if (item.insert.endsWith("}") && editor.getText(end, end + 1) === "}")
            end += 1
        closeCompletion()
        editor.remove(start, end)
        editor.insert(start, item.insert)
        editor.cursorPosition = start + item.insert.length - item.cursor_back
        if ((item.kind === "label" || item.kind === "citation" || item.kind === "glossary") && editor.getText(editor.cursorPosition, editor.cursorPosition + 1) === "}")
            editor.cursorPosition += 1
        if (isBegin)
            root.newline()
    }

    // ── Sync with the Rust document (debounced; flush() before saving or building) ──
    function flush() {
        if (loaded && syncTimer.running) {
            syncTimer.stop()
            sync()
        }
    }

    function sync() {
        workspace.setText(docId, editor.text)
        updateLineChanges()
    }

    // ── Changes since the last commit ──────────────────────────────────────────
    // [{ first, count, kind }]; `first` counts from 0, "deleted" lines were above it
    property var lineChanges: []

    function updateLineChanges() {
        lineChanges = JSON.parse(workspace.lineChanges(docId))
    }

    Connections {
        target: root.workspace
        function onGitRevisionChanged() { root.updateLineChanges() }
    }

    // ── Changes by other programs ──────────────────────────────────────────────
    // Takes the text of the workspace over. Cursor and view stay with the line they were at,
    // and undo brings the old text back.
    function takeText() {
        const patch = JSON.parse(workspace.patchFor(docId, editor.text, editor.cursorPosition))
        const height = editor.cursorRectangle.y - flick.contentY
        closeCompletion()
        syncTimer.stop()
        loaded = false
        if (patch.end > patch.start)
            editor.remove(patch.start, patch.end)
        if (patch.insert.length > 0)
            editor.insert(patch.start, patch.insert)
        editor.cursorPosition = patch.cursor
        loaded = true
        flick.contentY = Math.max(0, Math.min(editor.cursorRectangle.y - height, flick.contentHeight - flick.height))
        updateLineChanges()
        replaced()
    }

    Connections {
        target: root.workspace
        function onTextReplaced(id) {
            if (id === root.docId)
                root.takeText()
        }
    }

    Timer {
        id: syncTimer
        interval: root.workspace.realtimeReady ? 25 : 120
        onTriggered: root.sync()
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
    // Only the numbers on screen. Not a ListView: it moves its content on its own when lines
    // come and go, and the numbers would no longer sit beside their lines.
    Item {
        id: gutter
        anchors.left: parent.left
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: Math.max(44, digits.implicitWidth + 2 * Theme.space3)
        clip: true
        readonly property int firstLine: Math.max(0, Math.floor((flick.contentY - editor.topPadding) / root.lineHeight))

        Repeater {
            model: Math.ceil(gutter.height / root.lineHeight) + 1
            delegate: Text {
                required property int index
                readonly property int line: gutter.firstLine + index + 1
                y: editor.topPadding + (line - 1) * root.lineHeight - flick.contentY
                width: gutter.width - Theme.space2
                height: root.lineHeight
                visible: line <= editor.lineCount
                horizontalAlignment: Text.AlignRight
                verticalAlignment: Text.AlignVCenter
                text: line
                font.family: Theme.fontMono
                font.pixelSize: root.fontSize - 1
                color: line === root.cursorLine ? Theme.textSecondary : Theme.editorGutterText
            }
        }
    }
    Text {
        id: digits
        visible: false
        text: String(editor.lineCount) + "0"
        font.family: Theme.fontMono
        font.pixelSize: root.fontSize - 1
    }

    // A bar beside new and changed lines, a short dash where lines were deleted.
    Item {
        id: changeBars
        z: 1 // the dash reaches into the highlighted current line
        anchors.left: gutter.right
        anchors.leftMargin: -Theme.space1
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: Theme.space2
        clip: true

        Repeater {
            model: root.lineChanges
            delegate: Rectangle {
                required property var modelData
                readonly property bool gap: modelData.kind === "deleted"
                readonly property real lineTop: editor.topPadding + modelData.first * root.lineHeight - flick.contentY
                y: gap ? Math.max(0, lineTop - height / 2) : lineTop + 1
                width: gap ? parent.width : 3
                height: gap ? 3 : modelData.count * root.lineHeight - 2
                radius: 1.5
                visible: y < changeBars.height && y + height > 0
                color: gap ? Theme.gitDeleted : modelData.kind === "new" ? Theme.gitNew : Theme.gitChanged
            }
        }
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
            y: editor.cursorRectangle.y
            width: flick.contentWidth
            radius: Theme.radiusSmall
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
            onCursorPositionChanged: {
                if (root.completing && (cursorPosition < root.completionStart
                        || getText(root.completionStart, cursorPosition).indexOf("\n") >= 0))
                    root.closeCompletion()
            }
            onActiveFocusChanged: if (!activeFocus) root.closeCompletion()
            onTextChanged: {
                if (root.loaded) {
                    syncTimer.restart()
                    root.edited()
                    if (activeFocus)
                        Qt.callLater(root.updateCompletion, false)
                }
            }

            TapHandler {
                acceptedModifiers: Qt.ControlModifier
                onTapped: eventPoint => {
                    const pos = editor.positionAt(eventPoint.position.x, eventPoint.position.y)
                    root.syncRequested(root.lineOfPosition(pos))
                }
            }

            Keys.onPressed: event => {
                const ctrl = event.modifiers & Qt.ControlModifier
                if (root.completing) {
                    const n = root.completionItems.length
                    if (event.key === Qt.Key_Down) {
                        root.completionIndex = (root.completionIndex + 1) % n
                        event.accepted = true
                        return
                    } else if (event.key === Qt.Key_Up) {
                        root.completionIndex = (root.completionIndex + n - 1) % n
                        event.accepted = true
                        return
                    } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Tab) {
                        root.acceptCompletion(root.completionIndex)
                        event.accepted = true
                        return
                    } else if (event.key === Qt.Key_Escape) {
                        root.closeCompletion()
                        event.accepted = true
                        return
                    }
                }
                if (ctrl && event.key === Qt.Key_Space) {
                    root.updateCompletion(true)
                    event.accepted = true
                } else if ((event.key === Qt.Key_Return || event.key === Qt.Key_Enter)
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

    // ── Completion popup (solid surface, no translucency) ──────────────────────
    Rectangle {
        id: completionPopup
        visible: root.completing
        z: 10
        readonly property real anchorX: gutter.width + editor.cursorRectangle.x - flick.contentX
        readonly property real below: editor.cursorRectangle.y - flick.contentY + root.lineHeight + 4
        width: 340
        height: Math.min(completionList.contentHeight, 8 * 28) + 2 * (Theme.space1 + 2)
        x: Math.max(0, Math.min(anchorX - Theme.space6, root.width - width - Theme.space2))
        y: below + height < root.height ? below : Math.max(0, below - root.lineHeight - height - 8)
        radius: Theme.radiusCard
        color: Theme.elevatedBackground

        Shadow { level: "floating" }

        ListView {
            id: completionList
            anchors.fill: parent
            anchors.margins: Theme.space1 + 2
            clip: true
            model: root.completionItems
            currentIndex: root.completionIndex
            boundsBehavior: Flickable.StopAtBounds
            highlightMoveDuration: 0
            ScrollBar.vertical: ScrollBar {}

            delegate: Rectangle {
                id: entry
                required property var modelData
                required property int index
                readonly property bool current: index === root.completionIndex
                width: completionList.width
                height: 28
                radius: Theme.radiusItem
                color: current ? Theme.accent : (entryHover.hovered ? Theme.controlHover : "transparent")

                HoverHandler { id: entryHover }
                TapHandler { onTapped: root.acceptCompletion(entry.index) }

                Row {
                    anchors.fill: parent
                    anchors.leftMargin: Theme.space2
                    anchors.rightMargin: Theme.space2
                    spacing: Theme.space2

                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: 18
                        height: 18
                        radius: Theme.radiusSmall
                        color: entry.current ? Qt.rgba(1, 1, 1, 0.2) : Theme.fillPressed
                        UiText {
                            anchors.centerIn: parent
                            text: ({ command: "\\", environment: "E", label: "L", citation: "B", glossary: "G" })[entry.modelData.kind]
                            font.pixelSize: 10
                            font.weight: Font.Bold
                            color: entry.current ? Theme.textOnAccent : Theme.accent
                        }
                    }
                    UiText {
                        anchors.verticalCenter: parent.verticalCenter
                        width: Math.min(implicitWidth, parent.width * 0.55)
                        text: entry.modelData.label
                        elide: Text.ElideRight
                        font.family: Theme.fontMono
                        font.pixelSize: Theme.sizeCallout
                        color: entry.current ? Theme.textOnAccent : Theme.textPrimary
                    }
                    UiText {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width - x
                        text: entry.modelData.detail
                        elide: Text.ElideRight
                        font.pixelSize: Theme.sizeSubheadline
                        color: entry.current ? Theme.textOnAccent : Theme.textSecondary
                    }
                }
            }
        }
    }
}
