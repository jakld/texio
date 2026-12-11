import QtQuick
import QtQuick.Controls.Basic
import QtQuick.Templates as T
import texio

// Popup menu in texio style: elevated solid surface, rounded corners, compact rows.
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
        contentItem: UiText {
            leftPadding: Theme.space2
            text: item.text
            color: !item.enabled ? Theme.textTertiary : item.highlighted ? Theme.textOnAccent : Theme.textPrimary
        }
        background: Rectangle {
            radius: Theme.radiusControl - 1
            color: item.highlighted && item.enabled ? Theme.accent : "transparent"
        }
    }
}
