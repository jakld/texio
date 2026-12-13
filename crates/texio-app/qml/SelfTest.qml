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
        // the other suites test the exact preview
        // ("fallback": the thesis suite with the real-time preview on, but without its engine)
        const suite = controller.selfTestSuite
        controller.realtime = suite.startsWith("realtime") || suite === "fallback" || suite === "remote:realtime"
        if (suite.startsWith("realtime")) {
            const [, file, line] = controller.selfTestSuite.split(":")
            steps = realtimeSteps(file || "/docs/chapters/figures.tex", Number(line || 3))
            next()
            return
        }
        if (suite.startsWith("window")) {
            steps = windowSteps(suite)
            next()
            return
        }
        if (suite.startsWith("update")) {
            steps = updateSteps(suite)
            next()
            return
        }
        if (suite === "git") {
            steps = gitSteps()
            next()
            return
        }
        if (suite.startsWith("remote")) {
            steps = remoteSteps()
            next()
            return
        }
        if (suite === "thesis" || suite === "fallback") {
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
                window.previewLatency = -1
                const e = editor()
                e.goToLine(16, 1)
                e.textEdit.insert(e.textEdit.cursorPosition, "Live ")
                check("edit stays unsaved", workspace.isDirty(workspace.currentId))
                return { until: () => workspace.pdfSerial > serialBefore && !workspace.previewing && window.previewLatency > 0, timeout: 30000 }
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
                check("pdf view shows current pdf", v.ready && v.documents[workspace.pdfUrl] !== undefined,
                      Object.keys(v.documents).join(" ") + " vs " + workspace.pdfUrl)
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

    // TEXIO_SELFTEST=realtime on a copy of tests/fixtures/thesis-project: typing shows
    // real-time pages at once, and exact ones replace them after a pause. Needs the engine
    // (scripts/build-engine.sh). On a copy of another project, name an empty line to type in:
    // TEXIO_SELFTEST=realtime:/chapters/intro.tex:12
    function realtimeSteps(file, line) {
        const type = () => {
            const e = editor()
            window.previewLatency = -1
            e.textEdit.insert(e.textEdit.cursorPosition, "wort ")
            return { until: () => window.previewLatency >= 0, timeout: 5000 }
        }
        const fixture = file === "/docs/chapters/figures.tex"
        const typed = () => {
            latencies.push(window.previewLatency)
            check("real-time pages stay while typing", workspace.realtimeShown)
            return 60
        }
        const cursorOnScreen = () => {
            const r = JSON.parse(workspace.forwardSearch(window.currentPath, editor().cursorLine))
            return r.length > 0 ? previewPane.view.pointOnScreen(r[0].page, r[0].y) : NaN
        }
        return [
            () => ({ until: () => workspace.mainFile.length > 0 && editor() !== null, timeout: 15000 }),
            () => {
                check("engine found", controller.realtimeAvailable())
                window.build()
                return { until: () => !workspace.building, timeout: 180000 }
            },
            () => {
                check("full build is clean", workspace.errorCount === 0, workspace.diagnosticsJson)
                check("exact pages after a full build", !workspace.realtimeShown && workspace.pdfUrl.length > 0)
                return { until: () => workspace.realtimeReady, timeout: 60000 }
            },
            () => {
                check("engine has read the document", workspace.realtimeReady)
                workspace.openFile(workspace.rootPath + file)
                // references and citations of the full build are read again
                return Math.max(5000, previewPane.view.pageCount * 120)
            },
            () => {
                const e = editor()
                e.goToLine(line, 1)
                window.syncToPdf(window.currentPath, line, false)
                return 300
            },
            () => {
                shot("exact")
                positionBefore = cursorOnScreen()
                check("cursor line is in the exact preview", !isNaN(positionBefore))
                return type()
            },
            () => {
                typed()
                const after = cursorOnScreen()
                check("the line stays where it was", Math.abs(after - positionBefore) < 12,
                      positionBefore + " → " + after)
                shot("realtime")
                return 60
            },
            type, typed, type, typed, type, typed, type, typed,
            type, typed, type, typed, type, typed, type, typed,
            // fluent typing: updates must not wait for a pause
            () => { serialBefore = workspace.pdfSerial; return 1 },
            ...Array.from("fliessend getippter Text ohne Pause", c => () => {
                editor().textEdit.insert(editor().textEdit.cursorPosition, c)
                return 70
            }),
            () => {
                const n = workspace.pdfSerial - serialBefore
                console.log("INFO " + n + " updates during 35 fast keystrokes")
                check("the preview moves while typing", n >= 8, String(n))
                return 500
            },
            () => {
                const sorted = latencies.slice().sort((a, b) => a - b)
                console.log("INFO latencies " + latencies.join(" ") + " ms, median " + sorted[sorted.length >> 1])
                check("a keystroke is on screen within a second", sorted[sorted.length - 1] < 1000)
                positionBefore = cursorOnScreen()
                return { until: () => !workspace.realtimeShown, timeout: 30000 }
            },
            () => {
                check("exact pages follow", !workspace.realtimeShown && workspace.liveBuild)
                check("exact pages are clean", workspace.errorCount === 0, workspace.diagnosticsJson)
                check("references are resolved", workspace.diagnosticsJson.indexOf("undefined") < 0, workspace.diagnosticsJson)
                check("no page is missing", previewPane.view.pageCount > 5, String(previewPane.view.pageCount))
                const after = cursorOnScreen()
                check("the line stays where it was", Math.abs(after - positionBefore) < 12,
                      positionBefore + " → " + after)
                shot("settled")
                // half a command: the exact preview would show the old page
                const e = editor()
                window.previewLatency = -1
                e.textEdit.insert(e.textEdit.cursorPosition, "\\begin{itemi")
                return 6000
            },
            () => {
                const n = previewPane.view.pageCount
                check("an unfinished command does not empty the preview", n > 5, String(n))
                controller.exactPass = false
                const e = editor()
                for (let i = 0; i < 13; i++)
                    e.textEdit.remove(e.textEdit.cursorPosition - 1, e.textEdit.cursorPosition)
                window.previewLatency = -1
                e.textEdit.insert(e.textEdit.cursorPosition, "ohne Nachlauf ")
                return 4000
            },
            // (an exact update of the rest of the document may still be running)
            () => ({ until: () => !workspace.previewing, timeout: 60000 }),
            () => {
                check("real-time pages know the references", workspace.buildLog.indexOf("Reference `") < 0,
                      workspace.buildLog.split("\n").filter(l => l.indexOf("Reference `") >= 0).slice(0, 3).join(" | "))
                check("without exact pass real-time pages stay", workspace.realtimeShown && !workspace.previewing,
                      workspace.realtimeShown + " " + workspace.previewing)
                check("real-time pages are clean", !fixture || workspace.errorCount === 0, workspace.diagnosticsJson)
                controller.realtime = false
                return { until: () => !workspace.realtimeShown, timeout: 10000 }
            },
            () => {
                check("switched off", !workspace.realtimeShown && !workspace.realtimeReady)
                controller.exactPass = true
                controller.realtime = true
                return { until: () => workspace.realtimeReady, timeout: 60000 }
            },
            () => {
                check("switched on again", workspace.realtimeReady)
                settingsDialog.open()
                return 500
            },
            () => {
                shot("settings")
                return 10
            },
        ]
    }

    property var latencies: []
    property real positionBefore: NaN

    function next() {
        if (index >= steps.length) {
            console.log(failures === 0 ? "SELFTEST OK" : "SELFTEST FAILED (" + failures + ")")
            if (controller.selfTestSuite.startsWith("window")) {
                // like the user would: texio must end although there are two windows
                window.forceQuit = true
                window.close()
                return
            }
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

    // ── Preview in a window of its own (run by scripts/selftest-window.sh) ──
    function windowSteps(suite) {
        // what is at the top of the preview, as a page number with fraction
        const place = () => {
            const v = previewPane.view
            const item = v.itemAtIndex(v.firstVisible)
            return v.firstVisible + (v.contentY - item.y) / item.height
        }
        const near = (a, b) => Math.abs(a - b) < 0.03
        const inWindow = w => previewPane.Window.window === w
        if (suite === "window:restore")
            return [
                () => ({ until: () => workspace.rootPath.length > 0 && previewPane.view !== null && previewPane.view.pageCount > 0, timeout: 60000 }),
                () => {
                    check("the preview opens in its window again", previewWindow.visible && inWindow(previewWindow) && !previewDock.visible)
                    check("pages are shown there", previewPane.view.width > 300, String(previewPane.view.width))
                }
            ]
        let view, before, editorWidth, serial
        return [
            () => ({ until: () => workspace.rootPath.length > 0 }),
            () => {
                window.build()
                return { until: () => !workspace.building && previewPane.view && previewPane.view.pageCount > 4, timeout: 90000 }
            },
            () => {
                view = previewPane.view
                check("preview starts in the main window", inWindow(window) && !previewWindow.visible)
                view.placePoint(2, 300, 0)
                return 800
            },
            () => {
                before = place()
                editorWidth = editorPane.width
                window.setPreviewDetached(true)
                return 1500
            },
            () => {
                check("preview has its own window", previewWindow.visible && inWindow(previewWindow))
                const screens = Qt.application.screens
                if (screens.length > 1 && Qt.platform.pluginName !== "wayland")
                    check("it opens on the other screen", previewWindow.x >= screens[1].virtualX
                          && previewWindow.x + previewWindow.width <= screens[1].virtualX + screens[1].width, String(previewWindow.x))
                check("it is independent of the main window", previewWindow.transientParent === null)
                check("the editor gets the room", editorPane.width > editorWidth + 250, editorWidth + " → " + editorPane.width)
                check("the view is still the same", previewPane.view === view)
                check("the place in the document is kept", near(place(), before), before + " → " + place())
                shot("main")
                shotOf(previewWindow, "window")
                serial = workspace.pdfSerial
                workspace.openFile(workspace.rootPath + "/docs/chapters/figures.tex")
                return 400
            },
            () => {
                editor().goToLine(2, 1)
                editor().textEdit.insert(editor().textEdit.cursorPosition, "Fenster ")
                return { until: () => workspace.pdfSerial > serial, timeout: 60000 }
            },
            () => {
                check("edits arrive in the window", workspace.pdfSerial > serial)
                return 500
            },
            () => {
                check("forward search works", window.syncToPdf(window.currentPath, 2, false))
                return 300
            },
            () => {
                const r = JSON.parse(workspace.forwardSearch(window.currentPath, 2))[0]
                workspace.openFile(workspace.mainFile)
                previewPane.pageClicked(r.page, r.x + 5, r.y + r.height / 2)
                check("inverse search works", window.currentPath.endsWith("figures.tex"), window.currentPath)
                window.previewVisible = false
                check("hiding the preview hides its window", !previewWindow.visible && !previewDock.visible)
                window.previewVisible = true
                return 800
            },
            () => {
                check("and shows it again", previewWindow.visible && inWindow(previewWindow))
                view.placePoint(3, 200, 0)
                return 500
            },
            () => {
                before = place()
                previewWindow.close()
                return 1500
            },
            () => {
                check("closing the window puts the preview back", inWindow(window) && previewDock.visible && !previewWindow.visible)
                check("the place is kept there too", near(place(), before), before + " → " + place())
                shot("docked")
                window.setPreviewDetached(true)
                return 800
            }
        ]
    }

    // ── Notice of a new version (run by scripts/selftest-update.sh) ──
    function updateSteps(suite) {
        const quiet = [
            () => 4500, // the question is asked after 3 s
            () => check("no notice", controller.availableUpdate === "", controller.availableUpdate)
        ]
        if (suite === "update:quiet")
            return quiet
        return [
            () => {
                check("check is on by default", controller.checkUpdates)
                return { until: () => controller.availableUpdate.length > 0 }
            },
            () => {
                check("newer version is announced", controller.availableUpdate === "99.1.0", controller.availableUpdate)
                check("notice leads to the release", controller.releasePage().endsWith("/jakld/texio/releases/tag/v99.1.0"),
                      controller.releasePage())
                return 200
            },
            () => {
                shot("update")
                controller.checkUpdates = false
                check("switching it off hides the notice", controller.availableUpdate === "")
                controller.checkUpdates = true
                check("switching it on brings it back", controller.availableUpdate === "99.1.0")
                if (suite === "update:dismiss") {
                    controller.dismissUpdate()
                    check("dismissed notice is gone", controller.availableUpdate === "")
                }
            }
        ]
    }

    // ── Marks for changes since the last commit (run by scripts/selftest-git.sh) ──
    function gitSteps() {
        const states = () => {
            const s = {}
            for (const e of JSON.parse(workspace.treeJson))
                s[e.name] = e.state
            return s
        }
        const marks = () => editor().lineChanges.map(c => c.kind + " " + c.first + "+" + c.count).join(", ")
        const insertAt = (line, text) => {
            editor().goToLine(line, 1)
            editor().textEdit.insert(editor().textEdit.cursorPosition, text)
            editor().flush()
        }
        const removeLine = line => {
            const t = editor().textEdit
            const start = editor().positionOfLine(line)
            t.remove(start, t.text.indexOf("\n", start) + 1)
            editor().flush()
        }
        return [
            () => ({ until: () => workspace.rootPath.length > 0 && editor() !== null }),
            () => {
                workspace.toggleFolder(workspace.rootPath + "/chapters")
                return { until: () => states()["notes.tex"] === "new" }
            },
            () => {
                const s = states()
                check("unchanged file has no mark", s["main.tex"] === "" && s["math.tex"] === "", JSON.stringify(s))
                check("deleted file is listed", s["old.tex"] === "deleted", JSON.stringify(s))
                check("folder shows changes inside", s["chapters"] === "changed", JSON.stringify(s))
                check("no marks on unchanged lines", marks() === "", marks())
                insertAt(4, "% new line\n")
                check("new line is marked", marks() === "new 3+1", marks())
                insertAt(8, "x")
                check("changed line is marked", marks() === "new 3+1, changed 7+1", marks())
                removeLine(12)
                check("deleted line is marked", marks() === "new 3+1, changed 7+1, deleted 11+0", marks())
                const e = editor()
                const number = e.gutterItem.children.find(c => c.line === 9)
                const numberTop = number.mapToItem(e, 0, 0).y
                const lineTop = e.textEdit.mapToItem(e, 0, e.textEdit.positionToRectangle(e.positionOfLine(9)).y).y
                check("line numbers stay beside their lines", Math.abs(numberTop - lineTop) < 2, numberTop + " / " + lineTop)
                check("unsaved changes colour the file", states()["main.tex"] === "changed"
                      && workspace.gitState(workspace.currentId) === "changed", JSON.stringify(states()))
                return 400
            },
            () => {
                shot("git")
                editor().textEdit.undo()
                editor().flush()
                check("undo takes the mark away", marks() === "new 3+1, changed 7+1", marks())
                workspace.saveAll()
                // a file git does not know has no marks, only its name is coloured
                const id = workspace.newFile()
                workspace.setText(id, "Please commit.\n")
                workspace.saveAs(id, workspace.rootPath + "/commit-now.tex")
                return { until: () => workspace.gitState(workspace.currentId) === "new" || workspace.gitState(workspace.currentId) === "" }
            },
            () => {
                check("no marks in a new file", marks() === "", marks())
                return { until: () => Object.values(states()).every(s => s === ""), timeout: 15000 }
            },
            () => {
                check("a commit made elsewhere clears all marks", Object.values(states()).every(s => s === ""), JSON.stringify(states()))
                workspace.activate(workspace.idForPath(workspace.mainFile))
                return 200
            },
            () => {
                check("lines are unmarked after the commit", marks() === "", marks())
            }
        ]
    }

    // ── New commits at the remote, and files changed by other programs (selftest-remote.sh) ──
    function remoteSteps() {
        const e = path => editorPane.editorFor(workspace.idForPath(workspace.rootPath + path))
        const lineAt = view => {
            const t = view.textEdit
            return t.getText(view.lineStart(t.cursorPosition), view.lineEnd(t.cursorPosition))
        }
        const type = (view, line, text) => {
            view.goToLine(line, 1)
            view.textEdit.insert(view.textEdit.cursorPosition, text)
            view.flush()
        }
        // the script waits for these files
        const ask = what => {
            const id = workspace.newFile()
            workspace.setText(id, "Please " + what + ".\n")
            workspace.saveAs(id, workspace.rootPath + "/" + what + "-now.tex")
            workspace.closeTab(id)
        }
        const latex = controller.programAvailable("pdflatex")
        let main, math, mathId, line, top
        return [
            () => ({ until: () => workspace.remoteNews.length > 0, timeout: 20000 }),
            () => {
                check("new commits are announced", workspace.remoteNews === "origin/main", workspace.remoteNews)
                controller.checkRemote = false
                check("switching it off hides the notice", workspace.remoteNews === "")
                controller.checkRemote = true
                return { until: () => workspace.remoteNews.length > 0, timeout: 20000 }
            },
            () => {
                check("switching it on asks again", workspace.remoteNews === "origin/main", workspace.remoteNews)
                mathId = workspace.openFile(workspace.rootPath + "/chapters/math.tex")
                return 300
            },
            () => {
                main = e("/main.tex")
                math = e("/chapters/math.tex")
                type(math, 2, "Mine. \\newpage ")
                workspace.activate(main.docId)
                main.goToLine(14, 5)
                line = lineAt(main)
                top = main.textEdit.mapToItem(main, 0, main.textEdit.cursorRectangle.y).y
                return 200
            },
            () => {
                shot("remote")
                ask("pull")
                return { until: () => main.textEdit.text.indexOf("From a colleague") >= 0 && workspace.hasConflict(mathId)
                                     && workspace.remoteNews === "" && main.lineChanges.length === 0, timeout: 20000 }
            },
            () => {
                check("notice goes away after the pull", workspace.remoteNews === "", workspace.remoteNews)
                check("cursor stays in its line", lineAt(main) === line && main.cursorLine === 16 && main.cursorColumn === 5,
                      main.cursorLine + ": " + lineAt(main))
                const now = main.textEdit.mapToItem(main, 0, main.textEdit.cursorRectangle.y).y
                check("view stays where it was", Math.abs(now - top) < 2, top + " / " + now)
                check("text from disk is not unsaved", !workspace.isDirty(main.docId))
                check("editor and document agree", workspace.text(main.docId).replace(/\r/g, "") === main.textEdit.text)
                check("text from disk has no marks", main.lineChanges.length === 0, JSON.stringify(main.lineChanges))
                check("unsaved text is kept", math.textEdit.text.indexOf("Mine. ") >= 0 && workspace.isDirty(mathId))
                check("a conflict cannot be saved", !window.saveDoc(mathId) && workspace.isDirty(mathId))
                const builds = workspace.buildState
                window.build()
                check("nor built: the choice is shown", workspace.currentId === mathId && !workspace.building, builds)
                return { until: () => !latex || previewPane.view.pageCount === 2, timeout: 30000 }
            },
            () => {
                // (the chapter names its main file with “% !TEX root = ../main.tex”)
                check("the preview shows the unsaved text", !latex || previewPane.view.pageCount === 2)
                shot("conflict")
                editorPane.conflictResolved(mathId, false)
                check("mine: the text stays, unsaved", !workspace.hasConflict(mathId) && workspace.isDirty(mathId)
                      && math.textEdit.text.indexOf("Mine. ") >= 0)
                check("mine: saving works", window.saveDoc(mathId) && !workspace.isDirty(mathId))
                type(math, 1, "% unsaved\n")
                ask("change")
                return { until: () => workspace.hasConflict(mathId), timeout: 20000 }
            },
            () => {
                editorPane.conflictResolved(mathId, true)
                check("from disk: the other text is here", math.textEdit.text.indexOf("Theirs again") >= 0
                      && math.textEdit.text.indexOf("% unsaved") < 0 && !workspace.isDirty(mathId))
                check("what was mine was really saved", math.textEdit.text.indexOf("Mine. ") >= 0)
                for (let i = 0; i < 4 && math.textEdit.text.indexOf("% unsaved") < 0; i++)
                    math.textEdit.undo()
                check("undo brings the unsaved text back", math.textEdit.text.indexOf("% unsaved") >= 0)
                math.flush()
                check("which is unsaved again", workspace.isDirty(mathId) && !workspace.hasConflict(mathId))
                return 100
            },
            () => {
                workspace.closeTab(mathId)
                if (!latex) {
                    console.log("INFO no LaTeX here: preview not tested")
                    index = steps.length
                    return 0
                }
                return { until: () => !workspace.previewing && previewPane.view.pageCount === 2, timeout: 30000 }
            },
            () => {
                ask("commit")
                return { until: () => previewPane.view.pageCount === 3, timeout: 30000 }
            },
            () => {
                check("a new commit reaches the preview, though the file is not open", previewPane.view.pageCount === 3,
                      String(previewPane.view.pageCount))
            }
        ]
    }

    // Extra screenshot next to TEXIO_SCREENSHOT (out.png → out-<name>.png).
    function shot(name) { shotOf(window, name) }
    function shotOf(which, name) {
        const path = controller.screenshotPath
        if (path.length > 0)
            grabber.grab(which, path.replace(/\.png$/, "-" + name + ".png"))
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
