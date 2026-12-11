import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
import texio

// Popup menu in texio style: elevated solid surface, rounded corners, compact rows.
// Add entries as Actions (they use the delegate below); checkable actions show a checkmark.
Menu {
    id: menu

    padding: Theme.space1 + 1
    implicitWidth: 220

    background: Rectangle {
        implicitWidth: 220
        radius: Theme.radiusCard
        color: Theme.elevatedBackground
        border.width: Theme.hairline
        border.color: Theme.controlBorder
    }

    delegate: T.MenuItem {
        id: item
        implicitWidth: menu.availableWidth
        implicitHeight: Theme.controlSmall + 2
        hoverEnabled: true
        readonly property color foreground: !item.enabled ? Theme.textTertiary
            : item.highlighted ? Theme.textOnAccent : Theme.textPrimary
        contentItem: Item {
            Icon {
                id: checkMark
                x: Theme.space1 + 2
                anchors.verticalCenter: parent.verticalCenter
                visible: item.checkable
                opacity: item.checked ? 1 : 0
                glyph: "check"
                size: 14
                color: item.foreground
            }
            UiText {
                anchors.verticalCenter: parent.verticalCenter
                x: item.checkable ? checkMark.x + checkMark.width + Theme.space1 + 2 : Theme.space2
                width: parent.width - x - Theme.space2
                text: item.text
                elide: Text.ElideRight
                color: item.foreground
            }
        }
        background: Rectangle {
            radius: Theme.radiusControl - 1
            color: item.highlighted && item.enabled ? Theme.accent : "transparent"
        }
    }
}
