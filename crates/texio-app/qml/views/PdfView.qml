import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Pdf
import texio

// Continuous PDF view (QtQuick.Pdf). Pages can come from different files: the live preview
// replaces only the files of the pages that changed. New files load in the background and
// the page list switches over once all of them are ready, and the page images keep their old
// pixels until the new rendering is done, so updates never flash.
// Loaded through a Loader by PreviewPane, so a missing QtQuick.Pdf module only disables
// the preview instead of the whole window.
ListView {
    id: view

    // JSON list of {src, first, count, w, h}; count -1 stands for all pages of the file. If
    // the page size (w, h) is given, the file is only opened when the page comes into view,
    // and an empty src is a page that is not rendered yet.
    property string pages: "[]"
    property real zoom: 1.0
    property bool fitToWidth: true
    readonly property int pageCount: pageModel.count
    readonly property bool ready: pageModel.count > 0
    readonly property real pageGap: Theme.space4
    readonly property real sideMargin: Theme.space6
    property real maxPageWidthPt: 595
    readonly property real renderScale: fitToWidth
        ? Math.max(0.1, (width - 2 * sideMargin) / maxPageWidthPt)
        : zoom
    property int currentPage: indexAt(contentX + width / 2, contentY + height / 3)

    // Clicked a point on a page (in PDF points from the page's top-left).
    signal pageClicked(int page, real x, real y)
    signal loadFailed(string reason)
    // The pages of the last `pages` value are on screen.
    signal updated()

    // A point on a page {page, y} to watch, and where it was on screen (pixels from the top,
    // NaN if it was not visible) just before the last update.
    property var anchor: null
    property real anchorY: NaN
    // Returns where the anchor is in the new pages (or null). If its page number has changed,
    // the pages move along with it, so no slot shows its old picture on a different page.
    property var locateAnchor: null

    // Pictures being drawn; `drawn` follows `updated` once there are none.
    property int drawing: 0
    property bool drawnDue: false
    signal drawn()

    function checkDrawn() {
        if (drawing === 0 && drawnDue) {
            drawnDue = false
            drawn()
        }
    }

    // Pages on screen.
    readonly property int firstVisible: Math.max(0, indexAt(contentX + width / 2, contentY + pageGap))
    readonly property int lastVisible: {
        const i = indexAt(contentX + width / 2, contentY + height - pageGap)
        return i < 0 ? Math.max(firstVisible, pageCount - 1) : i
    }

    // Highlighted rectangle after a forward search (PDF points), fades out.
    property int markPage: -1
    property rect markRect

    // Open documents by URL, and the page list waiting for its documents.
    property var documents: ({})
    property var pending: null
    // URLs of documents no page uses, oldest first. Some are kept open, as the preview goes
    // back and forth between real-time and exact pages. (On Windows an open file cannot be
    // deleted.)
    property var spare: []
    readonly property int maxSpare: Qt.platform.os === "windows" ? 0 : 40

    function scrollToPoint(page, yPt) {
        if (page < 0 || page >= pageModel.count)
            return
        positionViewAtIndex(page, ListView.Beginning)
        contentY = Math.max(originY, contentY + yPt * renderScale - height / 3)
        returnToBounds()
    }

    // Scrolls only when (page, yPt) is outside the visible area.
    function revealPoint(page, yPt) {
        const item = itemAtIndex(page)
        if (item) {
            const y = item.y + yPt * renderScale
            if (y >= contentY + 24 && y <= contentY + height - 24)
                return
        }
        scrollToPoint(page, yPt)
    }

    // Scrolls so that the point is `offset` pixels below the top of the view.
    function placePoint(page, yPt, offset) {
        if (page < 0 || page >= pageModel.count)
            return
        positionViewAtIndex(page, ListView.Beginning)
        contentY = Math.max(originY - topMargin, contentY + yPt * renderScale - offset)
        returnToBounds()
    }

    // Keeps what is at the top of the view there while the view gets another size. The new size
    // may come in several steps.
    property var held: null
    function holdPlace() {
        const item = itemAtIndex(firstVisible)
        held = item ? { page: firstVisible, y: (contentY - item.y) / renderScale } : null
        holdTimer.restart()
    }
    function restorePlace() {
        if (held) {
            forceLayout()
            placePoint(held.page, held.y, 0)
        }
    }
    onWidthChanged: if (held) Qt.callLater(restorePlace)
    onHeightChanged: if (held) Qt.callLater(restorePlace)
    Timer {
        id: holdTimer
        interval: 700
        onTriggered: {
            view.restorePlace()
            view.held = null
        }
    }

    function pointOnScreen(page, yPt) {
        const item = itemAtIndex(page)
        const y = item ? item.y + yPt * renderScale - contentY : NaN
        return y >= 0 && y <= height ? y : NaN
    }

    function mark(page, x, y, w, h) {
        markPage = page
        markRect = Qt.rect(x, y, w, h)
        markFade.restart()
    }

    function load() {
        pending = JSON.parse(pages)
        pending.forEach((run, i) => {
            // pages of known size that are out of sight can wait
            run.needed = run.src.length > 0 && (!(run.w > 0) || (i >= firstVisible - 1 && i <= lastVisible + 1))
            if (run.needed)
                openDocument(run.src)
        })
        adopt()
    }

    function openDocument(src) {
        if (src.length === 0)
            return null
        if (!documents[src])
            documents[src] = documentComponent.createObject(view, { source: src })
        return documents[src]
    }

    function adopt() {
        if (!pending)
            return
        for (const run of pending) {
            if (!run.needed)
                continue
            const doc = documents[run.src]
            if (doc.status === PdfDocument.Error) {
                pending = null
                loadFailed(doc.error)
                return
            }
            if (doc.status !== PdfDocument.Ready)
                return
        }
        const next = []
        let widest = 0
        for (const run of pending) {
            if (run.w > 0) {
                widest = Math.max(widest, run.w)
                next.push({ src: run.src, frame: run.first, w: run.w, h: run.h })
                continue
            }
            const doc = documents[run.src]
            const count = run.count < 0 ? doc.pageCount : run.count
            for (let i = run.first; i < run.first + count; i++) {
                const size = doc.pagePointSize(i)
                widest = Math.max(widest, size.width)
                next.push({ src: run.src, frame: i, w: size.width, h: size.height })
            }
        }
        const used = new Set(pending.map(run => run.src))
        pending = null
        if (widest > 0)
            maxPageWidthPt = widest
        anchorY = anchor ? pointOnScreen(anchor.page, anchor.y) : NaN
        const moved = !isNaN(anchorY) && locateAnchor ? locateAnchor() : null
        if (moved) {
            const shift = moved.page - anchor.page
            if (shift > 0) {
                for (let i = 0; i < shift; i++)
                    pageModel.insert(0, next[i])
            } else if (shift < 0) {
                pageModel.remove(0, -shift)
            }
        }
        show(next)
        if (moved)
            placePoint(moved.page, moved.y, anchorY)
        spare = spare.filter(src => documents[src] && !used.has(src))
        for (const src of Object.keys(documents)) {
            if (!used.has(src) && spare.indexOf(src) < 0)
                spare.push(src)
        }
        while (spare.length > maxSpare) {
            const src = spare.shift()
            documents[src].destroy()
            delete documents[src]
        }
        drawnDue = true
        updated()
        Qt.callLater(checkDrawn)
    }

    // Changes the model only where pages differ, so the rest of the view stays untouched.
    function show(next) {
        const same = (a, b) => a.src === b.src && a.frame === b.frame
        const old = pageModel.count
        let head = 0
        while (head < old && head < next.length && same(pageModel.get(head), next[head]))
            head++
        let tail = 0
        while (tail < old - head && tail < next.length - head
               && same(pageModel.get(old - 1 - tail), next[next.length - 1 - tail]))
            tail++
        const replaced = old - head - tail
        const added = next.length - head - tail
        for (let i = 0; i < Math.min(replaced, added); i++)
            pageModel.set(head + i, next[head + i])
        if (replaced > added)
            pageModel.remove(head + added, replaced - added)
        for (let i = replaced; i < added; i++)
            pageModel.insert(head + i, next[head + i])
    }

    onPagesChanged: load()
    Component.onCompleted: load()

    NumberAnimation {
        id: markFade
        property real value: 1
        target: markFade
        property: "value"
        from: 1
        to: 0
        duration: Theme.reduceMotion ? 1 : 1800
        easing.type: Easing.InQuad
    }

    Component {
        id: documentComponent
        PdfDocument {
            onStatusChanged: status => {
                if (status === PdfDocument.Ready || status === PdfDocument.Error)
                    Qt.callLater(view.adopt)
            }
        }
    }

    clip: true
    spacing: pageGap
    topMargin: Theme.space3
    bottomMargin: Theme.space6
    cacheBuffer: Math.max(0, height)
    boundsBehavior: Flickable.StopAtBounds
    contentWidth: Math.max(width, maxPageWidthPt * renderScale + 2 * sideMargin)
    flickableDirection: Flickable.AutoFlickIfNeeded
    ScrollBar.vertical: ScrollBar {}
    ScrollBar.horizontal: ScrollBar {}

    model: ListModel { id: pageModel }

    delegate: Item {
        id: slot
        required property int index
        required property string src
        required property int frame
        required property real w
        required property real h

        width: view.contentWidth
        height: h * view.renderScale

        // Paper stays white in dark mode, like the PDF itself.
        Rectangle {
            id: paper
            x: Math.max(view.sideMargin, (view.width - width) / 2)
            width: slot.w * view.renderScale
            height: slot.height
            color: "#FFFFFF"

            Shadow {}

            PdfPageImage {
                anchors.fill: parent
                document: view.openDocument(slot.src)
                currentFrame: slot.frame
                property bool busy: false
                function setBusy(on) {
                    if (on !== busy) {
                        busy = on
                        view.drawing += on ? 1 : -1
                        if (!on)
                            Qt.callLater(view.checkDrawn)
                    }
                }
                onStatusChanged: setBusy(status === Image.Loading)
                Component.onCompleted: setBusy(status === Image.Loading)
                Component.onDestruction: setBusy(false)
                asynchronous: true
                cache: false
                retainWhileLoading: true
                fillMode: Image.Stretch
                sourceSize.width: Math.round(paper.width * Screen.devicePixelRatio)
                sourceSize.height: Math.round(paper.height * Screen.devicePixelRatio)
            }

            Rectangle {
                visible: view.markPage === slot.index && opacity > 0
                x: view.markRect.x * view.renderScale - 2
                y: view.markRect.y * view.renderScale - 2
                width: view.markRect.width * view.renderScale + 4
                height: view.markRect.height * view.renderScale + 4
                radius: 3
                color: "transparent"
                border.width: 2
                border.color: Theme.accent
                opacity: markFade.running ? markFade.value : 0
            }

            MouseArea {
                anchors.fill: parent
                acceptedButtons: Qt.LeftButton
                onDoubleClicked: mouse => view.pageClicked(slot.index, mouse.x / view.renderScale,
                                                          mouse.y / view.renderScale)
                onClicked: mouse => {
                    if (mouse.modifiers & Qt.ControlModifier)
                        view.pageClicked(slot.index, mouse.x / view.renderScale, mouse.y / view.renderScale)
                }
            }
        }
    }
}
