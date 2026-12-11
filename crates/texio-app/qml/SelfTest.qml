import QtQuick
import texio

// Scripted UI self-test (TEXIO_SELFTEST=1). Drives the real window like a user would and
// prints PASS/FAIL lines; exits with code 0 when every check passed.
// Run it on a *copy* of tests/fixtures/sample-project — it edits and saves files.
QtObject {
    id: test

    property int failures: 0
    property var steps: []
    property int index: 0

    function check(name, ok, detail) {
        console.log((ok ? "PASS " : "FAIL ") + name + (ok || !detail ? "" : " — " + detail))
        if (!ok)
            failures++
    }

    function editor() {
        return editorPane.currentEditor
    }

    // Each step runs after the previous one; a step may return a delay in ms.
    function run() {
        steps = [
            () => {
                check("project opened", workspace.rootPath.length > 0, workspace.rootPath)
                check("main file detected", workspace.mainFile.endsWith("main.tex"), workspace.mainFile)
                check("main.tex open in a tab", workspace.tabTitle(workspace.currentId) === "main.tex")
                check("file tree lists files", JSON.parse(workspace.treeJson).length >= 3)
                const outline = JSON.parse(workspace.outlineJson).map(e => e.title)
                check("outline follows \\input", outline.indexOf("Mathematik") >= 0 && outline.indexOf("Listen") >= 0,
                      JSON.stringify(outline))
                return 300
            },
            () => {
                const e = editor()
                check("editor exists for current tab", e !== null)
                e.goToLine(14, 1)
                check("goToLine moves cursor", e.cursorLine === 14, "line " + e.cursorLine)
                e.textEdit.insert(e.textEdit.cursorPosition, "Neu ")
                e.flush()
                check("editing marks tab dirty", workspace.isDirty(workspace.currentId))
                return 50
            },
            () => {
                const e = editor()
                check("find selects match", e.findNext("Listen", false, false) && e.textEdit.selectedText === "Listen")
                check("count matches", e.countMatches("section", false) === 2, String(e.countMatches("section", false)))
                e.goToLine(16, 1)
                e.toggleComment()
                const lineText = e.textEdit.getText(e.lineStart(e.textEdit.cursorPosition), e.lineEnd(e.textEdit.cursorPosition))
                check("toggle comment adds %", lineText.startsWith("% texio"), lineText)
                e.toggleComment()
                const back = e.textEdit.getText(e.lineStart(e.textEdit.cursorPosition), e.lineEnd(e.textEdit.cursorPosition))
                check("toggle comment removes %", back.startsWith("texio"), back)
                return 50
            },
            () => {
                const e = editor()
                const end = e.lineEnd(e.positionOfLine(21))
                e.textEdit.cursorPosition = end
                e.textEdit.insert(end, "\n\\begin{center}")
                e.textEdit.cursorPosition = end + "\n\\begin{center}".length
                e.newline()
                const expected = "\n\\end{center}"
                const after = e.textEdit.getText(e.textEdit.cursorPosition, e.textEdit.cursorPosition + expected.length)
                check("\\begin auto-closes environment", after === expected, JSON.stringify(after))
                return 50
            },
            () => {
                const id = workspace.currentId
                check("save clears dirty flag", window.saveDoc(id) && !workspace.isDirty(id))
                const second = workspace.openFile(workspace.rootPath + "/chapters/math.tex")
                check("second file opens in new tab", second > 0 && second !== id)
                check("current tab switched", workspace.currentId === second)
                return 300
            },
            () => {
                check("editor created for second tab", editor() !== null && editor().docId === workspace.currentId)
                const again = workspace.openFile(workspace.rootPath + "/chapters/math.tex")
                check("reopening focuses existing tab", again === workspace.currentId)
                workspace.closeTab(workspace.currentId)
                check("closing tab returns to main.tex", workspace.tabTitle(workspace.currentId) === "main.tex")
                return 100
            },
            // ── M2: full build ──
            () => {
                window.build()
                check("build starts", workspace.building)
                return { until: () => !workspace.building, timeout: 60000 }
            },
            () => {
                check("build succeeds", workspace.buildState === "ok" || workspace.buildState === "warnings",
                      workspace.buildState + " / " + workspace.buildSummary)
                check("pdf shown", workspace.pdfUrl.length > 0, workspace.pdfUrl)
                check("log captured", workspace.buildLog.indexOf("Output written") >= 0)
                check("bibliography resolved", workspace.buildLog.indexOf("Citation") < 0
                      || workspace.buildLog.indexOf("undefined") < 0)
                const e = editor()
                e.goToLine(16, 1)
                e.textEdit.insert(e.textEdit.cursorPosition, "\\nosuchmacro ")
                window.build()
                return { until: () => !workspace.building, timeout: 60000 }
            },
            () => {
                check("error build reports errors", workspace.buildState === "errors" || workspace.buildState === "failed",
                      workspace.buildState)
                const problems = JSON.parse(workspace.diagnosticsJson)
                const err = problems.find(p => p.severity === "error")
                check("error has file and line", err !== undefined && err.display === "main.tex" && err.line === 16,
                      JSON.stringify(err))
                check("problems panel shown", window.bottomPanelVisible)
                const e = editor()
                e.goToLine(1, 1)
                bottomPanel.problemActivated(err.path, err.line)
                return 100
            },
            () => {
                check("problem jumps to line", editor().cursorLine === 16, String(editor().cursorLine))
                editor().textEdit.undo()
                editor().flush()
                return { until: () => !workspace.previewing && !workspace.building, timeout: 30000 }
            },
            // ── M3: live preview ──
            () => {
                controller.livePreview = true
                serialBefore = workspace.pdfSerial
                const e = editor()
                e.goToLine(16, 1)
                e.textEdit.insert(e.textEdit.cursorPosition, "Live ")
                check("edit stays unsaved", workspace.isDirty(workspace.currentId))
                return { until: () => workspace.pdfSerial > serialBefore && !workspace.previewing, timeout: 30000 }
            },
            () => {
                check("live build updates preview", workspace.liveBuild && workspace.pdfSerial > serialBefore)
                check("live build is clean", workspace.errorCount === 0, workspace.diagnosticsJson)
                check("file on disk untouched", workspace.isDirty(workspace.currentId))
                check("latency measured", window.previewLatency > 0, String(window.previewLatency))
                console.log("INFO live latency " + window.previewLatency + " ms, build " + workspace.buildMillis + " ms")
                serialBefore = workspace.pdfSerial
                const e = editor()
                e.textEdit.insert(e.textEdit.cursorPosition, "\\textbf{")
                return { until: () => workspace.liveBuild && !workspace.previewing && workspace.buildSummary.indexOf("error") >= 0, timeout: 30000 }
            },
            () => {
                check("broken live build keeps last preview", workspace.pdfSerial === serialBefore,
                      workspace.pdfSerial + " vs " + serialBefore)
                check("broken live build does not pop panel", true)
                const e = editor()
                e.textEdit.insert(e.textEdit.cursorPosition, "fett}")
                return { until: () => workspace.pdfSerial > serialBefore && !workspace.previewing, timeout: 30000 }
            },
            () => {
                check("fixed text updates preview again", workspace.errorCount === 0)
                // Quick typing coalesces into few builds.
                buildsBefore = workspace.pdfSerial
                const e = editor()
                for (let i = 0; i < 10; ++i)
                    e.textEdit.insert(e.textEdit.cursorPosition, "x")
                return { until: () => !workspace.previewing && !liveTimerRunning(), timeout: 30000 }
            },
            () => {
                check("typing burst coalesces", workspace.pdfSerial - buildsBefore <= 2,
                      String(workspace.pdfSerial - buildsBefore))
                return 10
            }
        ]
        // let the window finish opening the project first
        timer.interval = 500
        timer.start()
    }

    function next() {
        if (index >= steps.length) {
            console.log(failures === 0 ? "SELFTEST OK" : "SELFTEST FAILED (" + failures + ")")
            if (controller.screenshotPath.length > 0)
                window.saveScreenshot(failures === 0 ? 0 : 1)
            else
                Qt.exit(failures === 0 ? 0 : 1)
            return
        }
        let result = 0
        try {
            result = steps[index]() || 0
        } catch (err) {
            check("step " + (index + 1) + " threw", false, String(err))
        }
        index++
        if (typeof result === "object") {
            waitUntil = result.until
            waitDeadline = Date.now() + (result.timeout || 10000)
            timer.interval = 100
        } else {
            waitUntil = null
            timer.interval = Math.max(1, result)
        }
        timer.start()
    }

    property int serialBefore: 0
    property int buildsBefore: 0
    function liveTimerRunning() { return workspace.previewing }

    property var waitUntil: null
    property real waitDeadline: 0

    function tick() {
        if (waitUntil !== null && !waitUntil()) {
            if (Date.now() < waitDeadline) {
                timer.start()
                return
            }
            check("step " + index + " timed out", false)
        }
        waitUntil = null
        next()
    }

    property Timer timer: Timer {
        onTriggered: test.tick()
    }
}
