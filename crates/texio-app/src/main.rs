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

fn main() {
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
