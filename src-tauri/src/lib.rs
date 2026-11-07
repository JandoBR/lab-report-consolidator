mod api;
mod project;

use api::AppState;

#[cfg(target_os = "linux")]
fn ensure_gschemas() {
    use std::env;
    use std::path::Path;

    // GTK/GLib need a GSettings schema directory. On NixOS the environment does
    // not always expose them, so we carry a compiled copy inside the binary and
    // materialize it into a temporary directory.
    static GSCHEMAS: &[u8] = include_bytes!("../resources/schemas/gschemas.compiled");

    let is_valid = |dir: &Path| dir.join("gschemas.compiled").is_file();

    if let Some(dir) = env::var_os("GSETTINGS_SCHEMA_DIR") {
        if is_valid(Path::new(&dir)) {
            return;
        }
    }

    let target = env::temp_dir().join("consucaribe-gschemas");
    if std::fs::create_dir_all(&target).is_ok() {
        let file = target.join("gschemas.compiled");
        if file.is_file() || std::fs::write(&file, GSCHEMAS).is_ok() {
            env::set_var("GSETTINGS_SCHEMA_DIR", &target);
        }
    }
}

#[cfg(target_os = "linux")]
fn apply_linux_graphics_workarounds() {
    use std::env;

    // WebKitGTK (GTK3) calculates its zoom as gdk_screen_get_resolution() / 96.
    // On Wayland GDK may return -1 (unknown DPI), which produces
    // devicePixelRatio = -1/96 and collapses the interface. If XWayland is
    // available, we prefer the X11 backend unless the user sets it.
    //
    // Note: forcing X11 is not the cause of the `EGL_BAD_PARAMETER`; that failure
    // came from a mismatch between the flake's `nixpkgs` and the system one
    // (Mesa/WebKit). Keep the flake up to date together with the system.
    if env::var_os("GDK_BACKEND").is_none()
        && env::var_os("WAYLAND_DISPLAY").is_some()
        && env::var_os("DISPLAY").is_some()
    {
        env::set_var("GDK_BACKEND", "x11");
    }

    // Prevents blank windows caused by the DMA-BUF renderer on some drivers.
    if env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "linux")]
    {
        ensure_gschemas();
        apply_linux_graphics_workarounds();
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            api::settings_defaults,
            api::profiles,
            api::norms,
            api::cancel_extract,
            api::apply_settings,
            api::set_visibility,
            api::get_group,
            api::get_table,
            api::export_all,
            api::open_source,
            api::open_exported,
            api::expand_paths,
            api::reveal_exported,
            api::load_app_settings,
            api::save_app_settings,
            api::list_projects,
            api::create_project,
            api::delete_project,
            api::open_project,
            api::add_sources,
            api::remove_source,
            api::remove_sources,
            api::set_manual,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the application");
}
