import QtQuick
import texio

// Centered placeholder for panels without content.
Column {
    id: root

    property string iconName: ""
    property string title: ""
    property string message: ""
    property color iconColor: Theme.textTertiary

    spacing: Theme.space2
    width: Math.min(parent ? parent.width - 2 * Theme.space6 : 320, 320)

    Icon {
        anchors.horizontalCenter: parent.horizontalCenter
        visible: root.iconName.length > 0
        glyph: root.iconName
        size: 28
        color: root.iconColor
    }
    UiText {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        text: root.title
        font.pixelSize: Theme.sizeTitle3
        font.weight: Font.DemiBold
        color: Theme.textSecondary
    }
    UiText {
        width: parent.width
        visible: root.message.length > 0
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        elide: Text.ElideNone
        text: root.message
        font.pixelSize: Theme.sizeCallout
        color: Theme.textTertiary
    }
}
