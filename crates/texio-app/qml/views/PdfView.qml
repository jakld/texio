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

    // JSON list of {src, first, count}; count -1 stands for all pages of the file.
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

    // Highlighted rectangle after a forward search (PDF points), fades out.
    property int markPage: -1
    property rect markRect

    // Open documents by URL, and the page list waiting for its documents.
    property var documents: ({})
    property var pending: null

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

    function mark(page, x, y, w, h) {
        markPage = page
        markRect = Qt.rect(x, y, w, h)
        markFade.restart()
    }

    function load() {
        pending = JSON.parse(pages)
        for (const run of pending) {
            if (!documents[run.src])
                documents[run.src] = documentComponent.createObject(view, { source: run.src })
        }
        adopt()
    }

    function adopt() {
        if (!pending)
            return
        for (const run of pending) {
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
        show(next)
        for (const src of Object.keys(documents)) {
            if (!used.has(src)) {
                documents[src].destroy()
                delete documents[src]
            }
        }
        updated()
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
    topMargin: Theme.space6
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
            border.width: Theme.hairline
            border.color: Theme.separator

            PdfPageImage {
                anchors.fill: parent
                anchors.margins: Theme.hairline
                document: view.documents[slot.src] || null
                currentFrame: slot.frame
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
