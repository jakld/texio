import QtQuick
import QtQuick.Layouts
import texio

// Numeric value with − / + buttons, macOS stepper style.
RowLayout {
    id: root

    property int value: 0
    property int from: 0
    property int to: 100
    property int stepSize: 1
    property string suffix: ""

    signal modified(int value)

    function set(v) {
        const clamped = Math.max(from, Math.min(to, v))
        if (clamped !== value) {
            value = clamped
            modified(clamped)
        }
    }

    spacing: Theme.space1

    IconButton {
        iconName: "minus"
        size: Theme.controlSmall + 2
        enabled: root.value > root.from
        toolTipText: qsTr("Decrease")
        onClicked: root.set(root.value - root.stepSize)
    }
    UiText {
        Layout.minimumWidth: 64
        horizontalAlignment: Text.AlignHCenter
        text: root.value + (root.suffix.length > 0 ? " " + root.suffix : "")
        font.features: { "tnum": 1 }
    }
    IconButton {
        iconName: "plus"
        size: Theme.controlSmall + 2
        enabled: root.value < root.to
        toolTipText: qsTr("Increase")
        onClicked: root.set(root.value + root.stepSize)
    }
}
