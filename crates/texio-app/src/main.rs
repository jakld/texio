// A window only, no console beside it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod build_ops;
mod controller;
mod disk_ops;
mod git_ops;
mod highlight_bridge;
mod realtime;
mod realtime_ops;
mod sync_ops;
mod update_ops;
mod workspace;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QQuickStyle, QString, QUrl};

/// File dialogs are those of the desktop (Files in GNOME, Dolphin's in KDE): asks Qt to get them
/// through the desktop portal, which it does not do by itself everywhere. Without a portal, or
/// without Qt's plugin for it, everything is as before.
#[cfg(target_os = "linux")]
fn use_desktop_dialogs() {
    const THEME: &str = "QT_QPA_PLATFORMTHEME";
    // somebody's own choice counts
    if std::env::var_os(THEME).is_none_or(|v| v.is_empty()) {
        // SAFETY: called first in `main`, there are no other threads yet.
        unsafe { std::env::set_var(THEME, "xdgdesktopportal") };
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    use_desktop_dialogs();

    // Our controls are built on the unstyled "Basic" style; it must be set before QML loads.
    QQuickStyle::set_style(&QString::from("Basic"));

    let mut app = QGuiApplication::new();
    if let Some(mut app) = app.as_mut() {
        app.as_mut().set_application_name(&QString::from("texio"));
        app.as_mut()
            .set_application_version(&QString::from(env!("CARGO_PKG_VERSION")));
        app.as_mut().set_organization_name(&QString::from("texio"));
    }
    // Lets Wayland compositors pick up the icon from the installed .desktop file.
    QGuiApplication::set_desktop_file_name(&QString::from("io.github.jakld.texio"));

    highlight_bridge::ffi::register_types();

    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        // Without this the process would keep running with no window if the QML fails to load.
        engine
            .as_mut()
            .on_object_creation_failed(|_, url| {
                eprintln!("texio: failed to load {url}");
                std::process::exit(1);
            })
            .release();
        engine
            .as_mut()
            .load(&QUrl::from("qrc:/qt/qml/texio/qml/Main.qml"));
    }

    if let Some(app) = app.as_mut() {
        let code = app.exec();
        // Takes the window down first: its render thread may still be drawing, and crashes when
        // the process goes away under it.
        drop(engine);
        std::process::exit(code);
    }
}
