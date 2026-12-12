import QtQuick
import texio

// Lets scrolling content run out softly at an edge instead of cutting it off with a line.
// Anchor it to the top edge, or to the bottom one with `atBottom`.
Rectangle {
    property color surface: Theme.windowBackground
    property bool atBottom: false
    readonly property color clear: Qt.rgba(surface.r, surface.g, surface.b, 0)

    height: Theme.space3
    gradient: Gradient {
        GradientStop { position: 0; color: atBottom ? clear : surface }
        GradientStop { position: 1; color: atBottom ? surface : clear }
    }
}
