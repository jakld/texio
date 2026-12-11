import QtQuick
import texio

// 1 px separator between surfaces.
Rectangle {
    property bool vertical: false
    implicitWidth: vertical ? Theme.hairline : 1
    implicitHeight: vertical ? 1 : Theme.hairline
    color: Theme.separator
}
