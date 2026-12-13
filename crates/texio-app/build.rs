use std::path::{Path, PathBuf};

use cxx_qt_build::{CxxQtBuilder, QResource, QResources, QmlFile, QmlModule};
use qt_build_utils::QResourceFile;

const QML_FILES: &[&str] = &[
    "qml/Main.qml",
    "qml/SelfTest.qml",
    "qml/controls/UiText.qml",
    "qml/controls/FocusRing.qml",
    "qml/controls/Shadow.qml",
    "qml/controls/ScrollFade.qml",
    "qml/controls/Icon.qml",
    "qml/controls/IconButton.qml",
    "qml/controls/PushButton.qml",
    "qml/controls/NoticePill.qml",
    "qml/controls/SegmentedControl.qml",
    "qml/controls/ToggleSwitch.qml",
    "qml/controls/SearchField.qml",
    "qml/controls/SidebarItem.qml",
    "qml/controls/EmptyState.qml",
    "qml/controls/Toast.qml",
    "qml/controls/Stepper.qml",
    "qml/controls/TextToggle.qml",
    "qml/controls/ContextMenu.qml",
    "qml/views/Toolbar.qml",
    "qml/views/Sidebar.qml",
    "qml/views/EditorPane.qml",
    "qml/views/EditorView.qml",
    "qml/views/ConflictBar.qml",
    "qml/views/FindBar.qml",
    "qml/views/PreviewPane.qml",
    "qml/views/PdfView.qml",
    "qml/views/SettingsDialog.qml",
    "qml/views/BottomPanel.qml",
    "qml/views/StatusBar.qml",
];

/// Bundles every file below `<repo>/assets/<dir>` as `qrc:/texio/<dir>/<name>`.
fn asset_resource(assets: &Path, dir: &str, extensions: &[&str]) -> QResource {
    let mut files: Vec<PathBuf> = std::fs::read_dir(assets.join(dir))
        .unwrap_or_else(|e| panic!("cannot read assets/{dir}: {e}"))
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| extensions.contains(&e))
        })
        .collect();
    files.sort();
    println!("cargo::rerun-if-changed={}", assets.join(dir).display());

    QResource::new()
        .prefix("/texio")
        .files(files.into_iter().map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            QResourceFile::new(&path).alias(format!("{dir}/{name}"))
        }))
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets = manifest
        .join("../../assets")
        .canonicalize()
        .expect("assets directory");

    let module = QmlModule::new("texio")
        .qml_file(QmlFile::from("qml/theme/Theme.qml").singleton(true))
        .qml_files(QML_FILES.iter().copied());

    CxxQtBuilder::new_qml_module(module)
        .qt_module("Gui")
        .qt_module("Quick")
        .qt_module("QuickControls2")
        .files([
            "src/controller.rs",
            "src/workspace.rs",
            "src/highlight_bridge.rs",
        ])
        .cpp_files([
            "cpp/latex_highlighter.h",
            "cpp/latex_highlighter.cpp",
            "cpp/window_grabber.h",
            "cpp/window_grabber.cpp",
        ])
        .qrc_resources(
            QResources::new()
                .resource(asset_resource(&assets, "icons", &["svg"]))
                .resource(asset_resource(&assets, "fonts", &["otf", "ttf"]))
                .resource(asset_resource(&assets, "logo", &["svg", "png"]))
                .resource(asset_resource(&assets, "shadows", &["png"])),
        )
        .build();
}
