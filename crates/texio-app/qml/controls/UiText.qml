import QtQuick
import texio

// Text with the UI font and primary color. Plain `Text` does not inherit the window font.
Text {
    font.family: Theme.fontUi
    font.pixelSize: Theme.sizeBody
    color: Theme.textPrimary
    elide: Text.ElideRight
    verticalAlignment: Text.AlignVCenter
}
