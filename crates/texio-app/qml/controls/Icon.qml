import QtQuick
import QtQuick.Controls.impl
import texio

// Monochrome stroke icon from assets/icons, tinted with `color`.
IconImage {
    property string glyph: ""
    property int size: Theme.iconSize

    source: glyph.length > 0 ? Theme.icon(glyph) : ""
    sourceSize: Qt.size(size, size)
    width: size
    height: size
    color: Theme.textSecondary
}
