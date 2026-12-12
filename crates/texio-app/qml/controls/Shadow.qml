import QtQuick
import texio

// Soft shadow of its parent, drawn below it. It takes the place of an outline.
// "small": thumbs and tabs, "card": surfaces on the window, "floating": menus, sheets, toasts.
// The parent must be at least twice the level's corner radius high (20, 28, 32).
BorderImage {
    id: shadow

    property string level: "card"
    // [extent, corner radius] as in scripts/make-shadows.py, then offset and strength
    readonly property var spec: ({
        small: [6, 10, 1, Theme.dark ? 0.45 : 0.20],
        card: [18, 14, 3, Theme.dark ? 0.30 : 0.10],
        floating: [32, 16, 8, Theme.dark ? 0.65 : 0.26]
    })[level]
    readonly property int edge: spec[0] + spec[1]

    z: -1
    anchors.fill: parent
    anchors.margins: -spec[0]
    anchors.topMargin: spec[2] - spec[0]
    anchors.bottomMargin: -spec[2] - spec[0]
    opacity: spec[3]
    source: "qrc:/texio/shadows/" + level + ".png"
    border { left: edge; right: edge; top: edge; bottom: edge }
}
