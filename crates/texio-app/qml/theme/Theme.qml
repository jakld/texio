pragma Singleton
import QtQuick

// texio design tokens.
// Spacing and type scale follow the macOS Human Interface Guidelines.
// Materials are SOLID ONLY: no translucency, no blur, no glass.
// Nothing is outlined: buttons and fields are filled pills, panes are rounded cards, and
// layers are told apart by tone and a soft shadow (Shadow.qml) instead of lines.
QtObject {
    id: theme

    // ── Appearance ────────────────────────────────────────────────────────────
    // "system" | "light" | "dark"; set from AppController at startup.
    property string scheme: "system"
    property bool reduceMotion: false
    readonly property bool dark: scheme === "dark"
        || (scheme === "system" && Qt.styleHints.colorScheme === Qt.ColorScheme.Dark)

    // ── Spacing (4 pt grid) ───────────────────────────────────────────────────
    readonly property int space1: 4
    readonly property int space2: 8
    readonly property int space3: 12
    readonly property int space4: 16
    readonly property int space5: 20
    readonly property int space6: 24
    readonly property int space8: 32

    // ── Radii ─────────────────────────────────────────────────────────────────
    // Buttons, fields, tabs and list rows are pills: their radius is half their height.
    readonly property int radiusSmall: 5
    readonly property int radiusItem: 9      // entries of a menu
    readonly property int radiusCard: 14     // menus, groups, panes of the window
    readonly property int radiusSheet: 22    // dialogs

    // ── Sizes ─────────────────────────────────────────────────────────────────
    readonly property int controlSmall: 22
    readonly property int controlRegular: 30
    readonly property int controlLarge: 34
    readonly property int toolbarHeight: 52
    readonly property int paneHeaderHeight: 40   // tabs, preview controls
    readonly property int paneGap: 12            // between the panes of the window
    readonly property int statusBarHeight: 28
    readonly property int sidebarRowHeight: 30
    readonly property int iconSize: 16
    readonly property int iconSizeLarge: 18

    // ── Typography ────────────────────────────────────────────────────────────
    readonly property string fontUi: "Inter"
    readonly property string fontMono: "JetBrains Mono"

    readonly property int sizeLargeTitle: 26
    readonly property int sizeTitle1: 22
    readonly property int sizeTitle2: 17
    readonly property int sizeTitle3: 15
    readonly property int sizeHeadline: 13
    readonly property int sizeBody: 13
    readonly property int sizeCallout: 12
    readonly property int sizeSubheadline: 11
    readonly property int sizeFootnote: 10
    readonly property int sizeCaption: 10

    // ── Motion ────────────────────────────────────────────────────────────────
    readonly property int durationFast: reduceMotion ? 0 : 120
    readonly property int durationNormal: reduceMotion ? 0 : 180
    readonly property int easing: Easing.OutCubic

    // ── Colors ────────────────────────────────────────────────────────────────
    // Accent comes from the logo (#0D9488). Dark mode uses a lighter step for contrast.
    readonly property color accent: dark ? "#2DB5A7" : "#0D9488"
    readonly property color accentHover: dark ? "#45C2B5" : "#0B8277"
    readonly property color accentPressed: dark ? "#239A8E" : "#096F66"
    readonly property color textOnAccent: "#FFFFFF"
    readonly property color accentSubtle: dark ? "#163C39" : "#DDF1EE"   // selection fill, solid

    // Surfaces, from back to front.
    readonly property color windowBackground: dark ? "#121214" : "#F3F3F5"
    readonly property color contentBackground: dark ? "#1C1C1F" : "#FFFFFF"  // cards
    readonly property color elevatedBackground: dark ? "#2A2A2E" : "#FFFFFF" // popovers, menus

    // Tonal fill of buttons, fields and switch tracks; visible on the window and on cards.
    readonly property color controlBackground: dark ? "#2B2B2F" : "#E7E7EB"
    readonly property color controlHover: dark ? "#35353A" : "#DEDEE4"
    readonly property color controlPressed: dark ? "#404046" : "#D3D3DA"
    // The selected one of several: segment thumb, current tab.
    readonly property color thumbBackground: dark ? "#45454B" : "#FFFFFF"
    // Hover and press of controls without a fill of their own (icon buttons, list rows).
    readonly property color fillHover: dark ? "#28282C" : "#E9E9ED"
    readonly property color fillPressed: dark ? "#34343A" : "#DCDCE2"

    readonly property color focusRing: accent

    readonly property color textPrimary: dark ? "#F2F2F4" : "#1D1D1F"
    readonly property color textSecondary: dark ? "#A4A4AB" : "#6B6B72"
    readonly property color textTertiary: dark ? "#6E6E76" : "#A0A0A8"
    readonly property color textOnSelection: textPrimary

    readonly property color error: dark ? "#FF6369" : "#D93036"
    readonly property color warning: dark ? "#FFB224" : "#C2780A"
    readonly property color success: dark ? "#3DD68C" : "#1F8A4C"

    // Since the last commit: names of files and bars next to lines.
    readonly property color gitNew: dark ? "#57C98A" : "#1A7F45"
    readonly property color gitChanged: dark ? "#78AEFF" : "#2762C4"
    readonly property color gitDeleted: dark ? "#E5707A" : "#CC4650"

    // Colour of a file name by its git state (see Workspace.gitState).
    function gitColor(state, unchanged) {
        return state === "new" ? gitNew : state === "changed" ? gitChanged
             : state === "deleted" ? textTertiary : unchanged
    }

    // Editor
    readonly property color editorCurrentLine: dark ? "#26262A" : "#F4F4F6"
    readonly property color editorGutterText: textTertiary
    readonly property color editorSelection: dark ? "#1F4D48" : "#C8E9E4"

    // Syntax (tuned to the accent; used by the highlighter in M1)
    readonly property color syntaxCommand: dark ? "#5CC8BC" : "#0B7F74"
    readonly property color syntaxEnvironment: dark ? "#B79CFF" : "#6E4BD8"
    readonly property color syntaxMath: dark ? "#FFB86B" : "#B25E00"
    readonly property color syntaxComment: dark ? "#6E6E76" : "#8E8E96"
    readonly property color syntaxBrace: dark ? "#A4A4AB" : "#6B6B72"
    readonly property color syntaxKeyword: dark ? "#FF7AB6" : "#C0306E"

    // ── Fonts ─────────────────────────────────────────────────────────────────
    // Loading every bundled file registers all weights under their family names.
    readonly property list<FontLoader> fonts: [
        FontLoader { source: "qrc:/texio/fonts/Inter-Regular.otf" },
        FontLoader { source: "qrc:/texio/fonts/Inter-Medium.otf" },
        FontLoader { source: "qrc:/texio/fonts/Inter-SemiBold.otf" },
        FontLoader { source: "qrc:/texio/fonts/Inter-Bold.otf" },
        FontLoader { source: "qrc:/texio/fonts/JetBrainsMono-Regular.ttf" },
        FontLoader { source: "qrc:/texio/fonts/JetBrainsMono-Medium.ttf" },
        FontLoader { source: "qrc:/texio/fonts/JetBrainsMono-Bold.ttf" }
    ]

    function icon(name) {
        return "qrc:/texio/icons/" + name + ".svg"
    }
}
