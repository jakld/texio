import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Pdf
import texio

// Continuous PDF view (QtQuick.Pdf). Two documents are double-buffered: a new PDF loads
// into the hidden one and replaces the visible one only once it is ready, and the page
// images keep their old pixels until the new rendering is done, so updates never flash.
// Loaded through a Loader by PreviewPane, so a missing QtQuick.Pdf module only disables
// the preview instead of the whole window.
ListView {
    id: view

    property url source
    property real zoom: 1.0
    property bool fitToWidth: true
    readonly property int pageCount: shown ? shown.pageCount : 0
    readonly property bool ready: shown !== null
    readonly property real pageGap: Theme.space4
    readonly property real sideMargin: Theme.space6
    readonly property real maxPageWidthPt: shown && shown.maxPageWidth > 0 ? shown.maxPageWidth : 595
    readonly property real renderScale: fitToWidth
        ? Math.max(0.1, (width - 2 * sideMargin) / maxPageWidthPt)
        : zoom
    property PdfDocument shown: null
    property PdfDocument loading: null
    property int currentPage: indexAt(contentX + width / 2, contentY + height / 3)

    // Clicked a point on a page (in PDF points from the page's top-left).
    signal pageClicked(int page, real x, real y)
    signal loadFailed(string reason)

    // Highlighted rectangle after a forward search (PDF points), fades out.
    property int markPage: -1
    property rect markRect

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

    function syncPageModel(count) {
        while (pageModel.count > count)
            pageModel.remove(pageModel.count - 1)
        while (pageModel.count < count)
            pageModel.append({})
    }

    function load(url) {
        if (url.toString().length === 0) {
            shown = null
            syncPageModel(0)
            return
        }
        loading = (shown === docA) ? docB : docA
        loading.source = url
    }

    function adopt(doc) {
        if (doc !== loading)
            return
        if (doc.status === PdfDocument.Ready) {
            shown = doc
            loading = null
            syncPageModel(doc.pageCount)
        } else if (doc.status === PdfDocument.Error) {
            loading = null
            loadFailed(doc.error)
        }
    }

    onSourceChanged: load(source)
    Component.onCompleted: load(source)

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

    PdfDocument {
        id: docA
        onStatusChanged: view.adopt(docA)
    }
    PdfDocument {
        id: docB
        onStatusChanged: view.adopt(docB)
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
        readonly property size pointSize: view.shown ? view.shown.pagePointSize(index) : Qt.size(595, 842)

        width: view.contentWidth
        height: pointSize.height * view.renderScale

        // Paper stays white in dark mode, like the PDF itself.
        Rectangle {
            id: paper
            x: Math.max(view.sideMargin, (view.width - width) / 2)
            width: slot.pointSize.width * view.renderScale
            height: slot.height
            color: "#FFFFFF"
            border.width: Theme.hairline
            border.color: Theme.separator

            PdfPageImage {
                anchors.fill: parent
                anchors.margins: Theme.hairline
                document: view.shown
                currentFrame: slot.index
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
