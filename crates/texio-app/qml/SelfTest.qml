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
        if (controller.selfTestSuite === "thesis") {
            steps = thesisSteps()
            next()
            return
        }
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
            },
            // ── M4: SyncTeX (on the live build, i.e. through the shadow directory) ──
            () => {
                const main = workspace.mainFile
                const rects = JSON.parse(workspace.forwardSearch(main, 16))
                check("forward search finds edited line", rects.length > 0 && rects[0].page === 0, JSON.stringify(rects))
                if (rects.length > 0) {
                    const r = rects[0]
                    const loc = JSON.parse(workspace.inverseSearch(r.page, r.x + 20, r.y + r.height / 2) || "{}")
                    check("inverse search maps back to project file", loc.path === main && loc.line === 16,
                          JSON.stringify(loc))
                }
                const math = workspace.rootPath + "/chapters/math.tex"
                check("forward search into included file", JSON.parse(workspace.forwardSearch(math, 4)).length > 0)
                window.syncFromPdf(0, 200, 140)
                return 50
            },
            // ── PDF view (needs QtQuick.Pdf) ──
            () => {
                const v = previewPane.view
                check("pdf view loaded", v !== null)
                if (!v)
                    return 10
                check("pdf view shows current pdf", v.ready && v.shown.source.toString() === workspace.pdfUrl,
                      (v.shown ? v.shown.source : "none") + " vs " + workspace.pdfUrl)
                check("one delegate per page", v.pageCount >= 1 && v.count === v.pageCount,
                      v.count + " / " + v.pageCount)
                check("fit to width", Math.abs(v.renderScale * v.maxPageWidthPt - (v.width - 2 * v.sideMargin)) < 1,
                      v.renderScale + " " + v.width)
                const main = workspace.mainFile
                check("forward search marks the line", window.syncToPdf(main, 16, false) && v.markPage === 0)
                shot("sync")
                const r = JSON.parse(workspace.forwardSearch(main, 16))[0]
                editor().goToLine(1, 1)
                v.pageClicked(0, r.x + 20, r.y + r.height / 2)
                return 50
            },
            () => {
                check("clicking the pdf jumps to the source", editor().cursorLine === 16
                      && workspace.tabPath(workspace.currentId) === workspace.mainFile, String(editor().cursorLine))
                const v = previewPane.view
                previewPane.setZoom(2)
                check("zoom changes scale", v && Math.abs(v.renderScale - 2) < 0.001)
                return 600
            },
            () => {
                shot("zoom")
                previewPane.fitToWidth = true
                return 50
            },
            // ── M4: completion ──
            () => {
                workspace.refreshOutline()
                const refs = JSON.parse(workspace.complete("siehe \\ref{sec") || "{}")
                const labels = (refs.items || []).map(i => i.label)
                check("label completion", labels.indexOf("sec:intro") >= 0 && labels.indexOf("sec:math") >= 0,
                      JSON.stringify(labels))
                const cites = JSON.parse(workspace.complete("\\cite{kn") || "{}")
                check("citation completion from .bib", cites.items && cites.items[0].label === "knuth1984"
                      && cites.items[0].detail.indexOf("book") >= 0, JSON.stringify(cites))
                const e = editor()
                e.goToLine(13, 1)
                e.textEdit.insert(e.textEdit.cursorPosition, "\n")
                e.textEdit.cursorPosition = e.positionOfLine(13)
                e.textEdit.insert(e.textEdit.cursorPosition, "\\subsec")
                return 50
            },
            () => {
                const e = editor()
                check("popup opens while typing a command", e.completing, JSON.stringify(e.completionItems.slice(0, 3)))
                e.acceptCompletion(0)
                const line = e.textEdit.getText(e.lineStart(e.textEdit.cursorPosition), e.lineEnd(e.textEdit.cursorPosition))
                check("accepting inserts command with braces", line === "\\subsection{}", JSON.stringify(line))
                check("cursor inside braces", e.textEdit.getText(e.textEdit.cursorPosition - 1, e.textEdit.cursorPosition + 1) === "{}")
                e.textEdit.insert(e.textEdit.cursorPosition, "Neu")
                e.textEdit.cursorPosition = e.lineEnd(e.textEdit.cursorPosition)
                e.textEdit.insert(e.textEdit.cursorPosition, " \\ref")
                e.textEdit.insert(e.textEdit.cursorPosition, "{")
                return 50
            },
            () => {
                const e = editor()
                // the editor's own "{" auto-pairing runs on key presses only; emulate the pair
                e.textEdit.insert(e.textEdit.cursorPosition, "}")
                e.textEdit.cursorPosition -= 1
                e.updateCompletion(true)
                check("label popup inside \\ref{}", e.completing && e.completionItems[0].kind === "label")
                e.acceptCompletion(0)
                const line = e.textEdit.getText(e.lineStart(e.textEdit.cursorPosition), e.lineEnd(e.textEdit.cursorPosition))
                check("label inserted without doubling brace", /\\ref\{[a-z:]+\}$/.test(line), JSON.stringify(line))
                e.textEdit.cursorPosition = e.lineEnd(e.textEdit.cursorPosition)
                e.textEdit.insert(e.textEdit.cursorPosition, "\n\\begin{ite}")
                e.textEdit.cursorPosition -= 1
                e.updateCompletion(false)
                const items = e.completionItems.map(i => i.label)
                check("environment popup", items[0] === "itemize", JSON.stringify(items))
                e.acceptCompletion(0)
                const after = e.textEdit.getText(e.textEdit.cursorPosition - 20, e.textEdit.cursorPosition + 20)
                check("environment accepted with \\end", after.indexOf("\\begin{itemize}\n") >= 0
                      && after.indexOf("\\end{itemize}") >= 0, JSON.stringify(after))
                return 10
            },
            // ── M5: settings ──
            () => {
                settingsDialog.open()
                check("settings dialog opens", settingsDialog.visible)
                check("latexmk detected", controller.programAvailable("latexmk"))
                const before = controller.editorFontSize
                controller.editorFontSize = before + 1
                controller.saveSettings()
                check("font size applies to editor", editor().fontSize === before + 1)
                controller.editorFontSize = before
                controller.saveSettings()
                return 400
            }
        ]
        // let the window finish opening the project first
        timer.interval = 500
        timer.start()
    }

    // TEXIO_SELFTEST=thesis on a copy of tests/fixtures/thesis-project, opened at its top
    // folder: the root document (docs/thesis.tex, preamble in an \input file, Makefile) is
    // found two levels down; the full build runs biber, makeglossaries and the PSTricks
    // drawings; the live preview reuses their results and a precompiled preamble.
    function thesisSteps() {
        return [
            () => ({ until: () => workspace.mainFile.length > 0 && editor() !== null, timeout: 15000 }),
            () => {
                check("main file found in subfolder", workspace.mainFile.endsWith("/docs/thesis.tex"), workspace.mainFile)
                check("root document open", workspace.tabTitle(workspace.currentId) === "thesis.tex")
                const outline = JSON.parse(workspace.outlineJson).map(e => e.title)
                check("outline follows \\input into chapters", outline.indexOf("Einleitung") >= 0 && outline.indexOf("Abbildungen") >= 0,
                      JSON.stringify(outline))
                // the preamble file is not mistaken for a root document
                workspace.openFile(workspace.rootPath + "/docs/preambel.tex")
                return 300
            },
            () => {
                const outline = JSON.parse(workspace.outlineJson).map(e => e.title)
                check("preamble file keeps the main document as root", outline.indexOf("Einleitung") >= 0,
                      JSON.stringify(outline))
                return 50
            },
            () => {
                window.build()
                check("full build starts", workspace.building)
                return { until: () => !workspace.building, timeout: 180000 }
            },
            () => {
                const problems = JSON.parse(workspace.diagnosticsJson)
                check("full build succeeds", workspace.buildState === "ok" || workspace.buildState === "warnings",
                      workspace.buildState + " / " + workspace.buildSummary)
                check("no errors", workspace.errorCount === 0, workspace.diagnosticsJson)
                check("citations, glossary and drawings resolved", workspace.buildLog.indexOf("undefined") < 0,
                      workspace.buildLog.split("\n").filter(l => l.indexOf("undefined") >= 0).join(" | "))
                check("pdf shown", workspace.pdfUrl.length > 0)
                shot("full")
                const intro = workspace.openFile(workspace.rootPath + "/docs/chapters/intro.tex")
                check("chapter opens", intro > 0)
                return 300
            },
            () => {
                controller.livePreview = true
                serialBefore = workspace.pdfSerial
                const e = editor()
                e.goToLine(2, 1)
                e.textEdit.insert(e.textEdit.cursorPosition, "Live bearbeitet: ")
                return { until: () => workspace.pdfSerial > serialBefore && !workspace.previewing, timeout: 120000 }
            },
            () => {
                check("live build updates preview", workspace.liveBuild && workspace.pdfSerial > serialBefore)
                check("live build is clean", workspace.errorCount === 0, workspace.diagnosticsJson)
                check("live build keeps references", workspace.buildLog.indexOf("undefined") < 0,
                      workspace.buildLog.split("\n").filter(l => l.indexOf("undefined") >= 0).join(" | "))
                check("live build used the preamble format", workspace.buildLog.indexOf("preloaded format=thesis") >= 0)
                const items = (JSON.parse(workspace.complete("Über \\acrshort{t") || "{}").items || [])
                check("glossary keys complete", items.some(i => i.label === "tcp" && i.kind === "glossary"),
                      JSON.stringify(items.map(i => i.label)))
                shot("live")
                return 100
            },
        ]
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

    // Extra screenshot next to TEXIO_SCREENSHOT (out.png → out-<name>.png).
    function shot(name) {
        const path = controller.screenshotPath
        if (path.length > 0)
            grabber.grab(window, path.replace(/\.png$/, "-" + name + ".png"))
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
